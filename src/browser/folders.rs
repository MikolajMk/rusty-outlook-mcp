//! Folder names are untrusted metadata. Only a short-lived handle can select
//! a rendered tree item. Outlook's own folder identifiers never leave Chrome.
use super::*;
use crate::policy::FOLDER_PAGE;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    folder_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expand_id: Option<String>,
    path: Vec<String>,
    selected: bool,
    collapsed: bool,
}

impl Entry {
    fn filter(&mut self) -> Result<bool> {
        if self.path.is_empty() || self.path.len() > 8 {
            return Err(Failure::InvalidResponse);
        }
        let mut filtered = false;
        for segment in &mut self.path {
            if segment.chars().count() > 256 {
                return Err(Failure::InvalidResponse);
            }
            let safe = clean(segment, 120, false);
            filtered |=
                safe.redacted || safe.truncated || segment.chars().any(crate::privacy::invisible);
            *segment = safe.value;
        }
        // Never ask the owner to distinguish two destinations by a hidden
        // part of the name. A masked path is informational only.
        if filtered || self.path.iter().any(|name| name.trim().is_empty()) {
            self.folder_id = None;
            self.expand_id = None;
        }
        Ok(filtered)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Page {
    entries: Vec<Entry>,
    total: u16,
    collapsed: u16,
    unavailable: u16,
    rejected: Rejections,
    structure: TreeStructure,
}

// Only bounded counts and a fixed destination can cross this boundary.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct TreeStructure {
    visible: u16,
    keyed: u16,
    groups: u16,
    node_bound: u16,
    selected: u16,
    recognized_selected: u16,
    route: Folder,
    inbox_tabs: u8,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Rejections {
    unrecognized_tree: u16,
    incomplete_path: u16,
    missing_key: u16,
    missing_label: u16,
    unavailable_control: u16,
}

impl Browser {
    fn verify_folder(&mut self, id: &str, expand: bool) -> Result<()> {
        let raw = self.evaluate(INSPECT, json!({"action":"folder_info","id":id}))?;
        let mut entry: Entry = serde_json::from_value(raw).map_err(|_| Failure::InvalidResponse)?;
        entry.filter()?;
        let handle = if expand {
            entry.expand_id
        } else {
            entry.folder_id
        };
        if handle.as_deref() != Some(id) {
            return Err(Failure::StaleFolder);
        }
        Ok(())
    }

    fn folder_page(&mut self, offset: u16) -> Result<Value> {
        let batch = Uuid::new_v4().simple().to_string();
        let data = self.evaluate(
            INSPECT,
            json!({"action":"folders","batch":batch,"offset":offset,"limit":FOLDER_PAGE}),
        )?;
        let mut page: Page = serde_json::from_value(data).map_err(|_| Failure::InvalidResponse)?;
        if page.entries.len() != usize::from(page.total.saturating_sub(offset)).min(FOLDER_PAGE) {
            return Err(Failure::InvalidResponse);
        }
        let mut filtered = false;
        for (index, entry) in page.entries.iter_mut().enumerate() {
            if [&entry.folder_id, &entry.expand_id]
                .into_iter()
                .flatten()
                .any(|id| id != &format!("{batch}-f{index}"))
                || entry.expand_id.is_some() && !entry.collapsed
            {
                return Err(Failure::InvalidResponse);
            }
            filtered |= entry.filter()?;
        }
        let end = usize::from(offset) + page.entries.len();
        let next = (end < usize::from(page.total)).then_some(end);
        Ok(
            json!({"folders":page.entries,"rendered_folders":page.total,"collapsed":page.collapsed,
            "unavailable":page.unavailable,"unavailable_by_reason":page.rejected,"structure":page.structure,
            "next_offset":next,"scope":"rendered_tree_only",
            "filtered":filtered,"untrusted_content":true}),
        )
    }

    pub fn folder_operation(
        &mut self,
        request: &Request,
        active: impl Fn() -> Result<()>,
    ) -> Result<(Value, Status)> {
        self.with_rendering(|b| {
            active()?;
            match request {
                Request::Folders { offset } | Request::Expand { offset, .. } => {
                    if let Request::Expand { id, .. } = request {
                        b.verify_folder(id, true)?;
                        active()?;
                        if b.evaluate(INSPECT, json!({"action":"expand_folder","id":id}))? != true {
                            return Err(Failure::ExpansionUnconfirmed);
                        }
                        active()?;
                    }
                    let page = b.folder_page(*offset)?;
                    let status = b.status()?;
                    if status.state != State::MailList {
                        return Err(Failure::TabChanged);
                    }
                    Ok((page, status))
                }
                Request::Folder { id } => {
                    // Check the filtered path, then check the
                    // same node, path and private key again at click time.
                    b.verify_folder(id, false)?;
                    active()?;
                    let raw = b.evaluate(INSPECT, json!({"action":"open_folder", "id":id}))?;
                    let status: Status =
                        serde_json::from_value(raw).map_err(|_| Failure::InvalidResponse)?;
                    if status.state != State::MailList
                        || !status
                            .view
                            .is_some_and(|v| !v.search_active && v.folder == Folder::Custom)
                    {
                        return Err(Failure::NavigationUnconfirmed);
                    }
                    Ok((json!(status), status))
                }
                _ => Err(Failure::AccessDenied),
            }
        })
    }
}
