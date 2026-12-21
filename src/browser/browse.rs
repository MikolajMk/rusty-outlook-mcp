//! A bounded, per-grant index of masked headers. References never authorize a
//! read. Chrome must first verify the row and issue a new snapshot handle.
use super::*;
use std::collections::VecDeque;

const CAPACITY: usize = 200;
const TTL: Duration = Duration::from_secs(15 * 60);

#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Item,
    Conversation,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    tag: String,
    kind: Kind,
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Coverage {
    More,
    RenderedOnly,
    ScrollEnd,
    ScanLimit,
    CurrentView,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Page {
    result: Headers,
    bindings: Vec<Binding>,
    coverage: Coverage,
}

struct Entry {
    binding: Binding,
    reference: String,
    header: Header,
    redacted: bool,
    view: View,
    observed: Instant,
}

pub(super) struct Index {
    scope: Uuid,
    revision: Option<Uuid>,
    entries: VecDeque<Entry>,
}

impl Default for Index {
    fn default() -> Self {
        Self {
            scope: Uuid::new_v4(),
            revision: None,
            entries: VecDeque::new(),
        }
    }
}

impl Index {
    fn lookup(&self, reference: &str) -> Result<&Entry> {
        self.entries
            .iter()
            .find(|e| e.reference == reference && e.observed.elapsed() < TTL)
            .ok_or(Failure::StaleReference)
    }

    fn cached(&self, query: Option<&str>, offset: u16, limit: u8) -> Value {
        let needle = query.map(|q| normalize(q, false).to_lowercase());
        let matched: Vec<_> = self
            .entries
            .iter()
            .filter(|e| {
                e.observed.elapsed() < TTL && needle.as_ref().is_none_or(|q| e.header.matches(q))
            })
            .collect();
        let start = usize::from(offset);
        let mut redacted = false;
        let mut truncated = false;
        let headers: Vec<_> = matched
            .iter()
            .skip(start)
            .take(usize::from(limit))
            .map(|e| {
                let mut item = json!(e.header);
                item.as_object_mut().unwrap().remove("id");
                item["reference"] = json!(e.reference);
                item["reference_kind"] = json!(e.binding.kind);
                item["source_view"] = json!(e.view);
                item["age_seconds"] = json!(e.observed.elapsed().as_secs());
                redacted |= e.redacted;
                truncated |= e.header.truncated;
                item
            })
            .collect();
        let end = start + headers.len();
        json!({"headers":headers,"matched_rows":matched.len(),"returned_rows":headers.len(),
            "next_offset":(end < matched.len()).then_some(end),"scope":"browsed_headers_only",
            "redacted":redacted,"truncated":truncated,"untrusted_content":true})
    }

    fn record(&mut self, header: &Header, binding: Binding, view: View, redacted: bool) -> String {
        let existing = self
            .entries
            .iter()
            .position(|e| e.binding.tag == binding.tag)
            .and_then(|i| self.entries.remove(i));
        let reference = existing.map(|e| e.reference).unwrap_or_else(token);
        let mut header = header.clone();
        header.id = None;
        self.entries.push_front(Entry {
            header,
            view,
            binding,
            reference: reference.clone(),
            observed: Instant::now(),
            redacted,
        });
        self.entries.truncate(CAPACITY);
        reference
    }
}

fn token() -> String {
    Uuid::new_v4().simple().to_string()
}

impl Browser {
    pub fn maintain_index(&mut self, revision: Option<Uuid>) {
        if self.index.revision != revision {
            if self.index.revision.is_some() {
                self.index = Index::default();
                // Do not discard ordinary Headers snapshots when the owner
                // upgrades access. An old browse cursor also needs the old scope.
                let cleared = self.evaluate(
                    r#"function(){
                    clearTimeout(globalThis.outlookBrowse?.timer);
                    delete globalThis.outlookBrowse;
                    clearTimeout(globalThis.outlookPositions?.timer);
                    delete globalThis.outlookPositions;
                    delete globalThis.outlookDemoRefs;
                    globalThis.outlookThread?.stop();
                    globalThis.outlookGuard?.stop();
                    delete globalThis.outlookRevoked;
                    for(const [id,handle] of globalThis.outlookHandles || []) {
                        if(handle.browsed || handle.choice) globalThis.outlookHandles.delete(id);
                    }
                    return true;
                }"#,
                    Value::Null,
                );
                if cleared != Ok(Value::Bool(true)) {
                    self.world = Uuid::new_v4();
                }
            }
            self.index.revision = revision;
        }
        while self
            .index
            .entries
            .back()
            .is_some_and(|e| e.observed.elapsed() >= TTL)
        {
            self.index.entries.pop_back();
        }
    }

    pub fn browse_operation(
        &mut self,
        request: &Request,
        active: impl Fn() -> Result<()>,
    ) -> Result<(Value, Status)> {
        active()?;
        if let Request::Cached {
            query,
            offset,
            limit,
        } = request
        {
            let status = self.status()?;
            if status.state != State::MailList {
                return Err(Failure::MailNotReady);
            }
            active()?;
            return Ok((self.index.cached(query.as_deref(), *offset, *limit), status));
        }
        let (limit, pages, mut cursor, reference) = match request {
            Request::Browse {
                cursor,
                limit,
                pages,
            } => (*limit, *pages, cursor.clone(), None),
            Request::Resolve { reference } => (1, 1, None, Some(reference.as_str())),
            _ => return Err(Failure::AccessDenied),
        };
        // Finish the entire requested batch before indexing any of it. A
        // failed overlap or a cancelled call must not populate the cache.
        let mut collected = Vec::new();
        for _ in 0..pages {
            active()?;
            let next = token();
            let (page, masked) = self.browse_page(limit, cursor, reference, &next, &active)?;
            cursor = (page.coverage == Coverage::More).then_some(next);
            collected.push((page, masked));
            if cursor.is_none() {
                break;
            }
        }
        let count = collected.len();
        let last = &collected.last().ok_or(Failure::InvalidResponse)?.0;
        let status = self.status()?;
        if status.state != State::MailList
            || status.view != Some(last.result.view)
            || collected
                .iter()
                .any(|(page, _)| page.result.view != last.result.view)
        {
            return Err(Failure::MailNotReady);
        }
        active()?;
        let mut response = json!({"rendered_rows":last.result.rendered_rows,"pages":count,
            "view":last.result.view,"order":last.result.order,"coverage":last.coverage,
            "next_cursor":cursor,"untrusted_content":true});
        let mut headers = Vec::new();
        let mut truncated = false;
        let mut redacted = false;
        for (i, (page, masked)) in collected.into_iter().enumerate() {
            for ((h, binding), filtered) in
                page.result.headers.iter().zip(page.bindings).zip(masked)
            {
                truncated |= h.truncated;
                redacted |= filtered;
                let mut item = json!(h);
                if h.id.is_some() {
                    item["reference_kind"] = json!(binding.kind);
                    let key = match reference {
                        Some(key) => key.to_owned(),
                        None => self.index.record(h, binding, page.result.view, filtered),
                    };
                    item["reference"] = json!(key);
                }
                // Every intermediate snapshot has already been invalidated.
                if i + 1 != count {
                    item["id"] = Value::Null;
                }
                headers.push(item);
            }
        }
        response["returned_rows"] = json!(headers.len());
        response["headers"] = Value::Array(headers);
        response["truncated"] = json!(truncated);
        response["redacted"] = json!(redacted);
        Ok((response, status))
    }

    fn browse_page(
        &mut self,
        limit: u8,
        cursor: Option<String>,
        reference: Option<&str>,
        next: &str,
        active: impl Fn() -> Result<()>,
    ) -> Result<(Page, Vec<bool>)> {
        let batch = token();
        let mut args =
            json!({"scope":self.index.scope.simple().to_string(),"batch":batch,"limit":limit});
        if let Some(key) = reference {
            args["action"] = json!("resolve");
            args["tag"] = json!(self.index.lookup(key)?.binding.tag);
        } else {
            args["action"] = json!("browse");
            args["cursor"] = json!(cursor);
            args["next"] = json!(next);
        }
        let raw = self.with_rendering(|b| {
            active()?;
            b.evaluate(INSPECT, args)
        })?;
        let Page {
            mut result,
            bindings,
            coverage,
        } = serde_json::from_value(raw).map_err(|_| Failure::InvalidResponse)?;
        // Only menu Full Access and the offline demo can enter this operation.
        let masked = result.validate(&batch, limit, Disclosure::Full)?;
        if result.headers.len() != bindings.len()
            || result.more_rendered
            || result.rendered_rows > 256
            || !matches!(result.order, HeaderOrder::Outlook)
            || reference.is_some() != (coverage == Coverage::CurrentView)
            || bindings.iter().enumerate().any(|(i, b)| {
                b.tag.len() != 64
                    || !b
                        .tag
                        .bytes()
                        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
                    || bindings[..i].iter().any(|old| old.tag == b.tag)
            })
        {
            return Err(Failure::InvalidResponse);
        }
        active()?;
        if let Some(reference) = reference {
            let entry = self.index.lookup(reference)?;
            if bindings.len() != 1
                || entry.binding.tag != bindings[0].tag
                || entry.binding.kind != bindings[0].kind
                || entry.view != result.view
                || result.headers[0].id.is_none()
            {
                return Err(Failure::StaleReference);
            }
            let mut check = result.headers[0].clone();
            check.id = None;
            if check != entry.header {
                return Err(Failure::StaleReference);
            }
        }
        Ok((
            Page {
                result,
                bindings,
                coverage,
            },
            masked,
        ))
    }
}

#[test]
fn index_bounds_age_capacity_and_local_pages_without_releasing_read_ids() {
    let mut index = Index::default();
    let view = View {
        folder: Folder::Inbox,
        tab: Tab::Other,
        search_active: false,
    };
    let mut oldest = String::new();
    for i in 0..=CAPACITY {
        let header =
            serde_json::from_value(json!({"id":"fixture","subject":format!("Fixture {i}")}))
                .unwrap();
        let key = index.record(
            &header,
            Binding {
                tag: format!("{i:064x}"),
                kind: Kind::Item,
            },
            view,
            false,
        );
        if i == 0 {
            oldest = key;
        }
    }
    assert!(matches!(
        index.lookup(&oldest),
        Err(Failure::StaleReference)
    ));
    let last = index.cached(None, 190, 10);
    assert_eq!(last["matched_rows"], CAPACITY);
    assert_eq!(last["returned_rows"], 10);
    assert!(last["next_offset"].is_null());
    assert_eq!(last["headers"][9]["subject"], "Fixture 1");
    assert!(last["headers"][0].get("id").is_none());
    let latest = index.cached(None, 0, 10);
    assert_eq!(latest["next_offset"], 10);
    let expired = latest["headers"][0]["reference"].as_str().unwrap();
    for row in &mut index.entries {
        row.observed -= TTL;
    }
    assert!(matches!(
        index.lookup(expired),
        Err(Failure::StaleReference)
    ));
    assert_eq!(index.cached(None, 0, 10)["matched_rows"], 0);
}
