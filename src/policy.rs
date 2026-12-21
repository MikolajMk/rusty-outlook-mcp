//! Effective access is bounded by the launch mode. A tool cannot grant itself access.
mod search;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    #[default]
    Status,
    Headers,
    Read,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Status,
    Headers,
    Ask,
    Menu,
    Http,
    Demo,
}

impl Mode {
    pub fn allows(self, request: &Request) -> bool {
        request.access() <= self.ceiling()
            && !(self == Self::Headers && matches!(request, Request::Search { .. }))
            && (!matches!(
                request,
                Request::Navigate { .. }
                    | Request::Folders { .. }
                    | Request::Folder { .. }
                    | Request::Expand { .. }
                    | Request::Browse { .. }
                    | Request::Cached { .. }
                    | Request::Resolve { .. }
            ) || self.can_navigate())
    }

    pub fn can_navigate(self) -> bool {
        self.menu_controlled() || self == Self::Demo
    }

    pub fn menu_controlled(self) -> bool {
        matches!(self, Self::Menu | Self::Http)
    }

    pub fn parse_call(self, name: &str, args: Value) -> Option<Request> {
        let request = Request::parse(name, args)?;
        self.allows(&request).then_some(request)
    }

    pub fn ceiling(self) -> Access {
        match self {
            Self::Status => Access::Status,
            Self::Headers => Access::Headers,
            Self::Demo | Self::Ask | Self::Menu | Self::Http => Access::Read,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Destination {
    Inbox,
    Focused,
    Other,
    Sent,
    Archive,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NavigateArgs {
    target: Destination,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Navigate {
        target: Destination,
    },
    Folders {
        offset: u16,
    },
    Folder {
        id: String,
    },
    Expand {
        id: String,
        offset: u16,
    },
    Browse {
        pages: u8,
        limit: u8,
        cursor: Option<String>,
    },
    Cached {
        query: Option<String>,
        offset: u16,
        limit: u8,
    },
    Resolve {
        reference: String,
    },
    Open,
    Status,
    Close,
    List {
        limit: u8,
        query: Option<String>,
    },
    Search {
        limit: u8,
        query: String,
    },
    Read {
        id: String,
        max_chars: u16,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListArgs {
    #[serde(default = "default_limit")]
    limit: u8,
    #[serde(default)]
    query: Option<String>,
}
fn default_limit() -> u8 {
    10
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadArgs {
    id: String,
    #[serde(default = "default_chars")]
    max_chars: u16,
}
fn default_chars() -> u16 {
    4000
}

fn safe_query(q: &str) -> bool {
    !q.trim().is_empty() && q.chars().count() <= 200 && !q.chars().any(crate::privacy::invisible)
}

fn valid_token(token: &str) -> bool {
    token.len() == 32
        && token
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

pub const FOLDER_PAGE: usize = 40;

fn valid_folder_id(id: &str) -> bool {
    id.split_once("-f").is_some_and(|(batch, index)| {
        valid_token(batch)
            && index
                .parse::<usize>()
                .is_ok_and(|i| i < FOLDER_PAGE && i.to_string() == index)
    })
}

pub fn valid_id(id: &str) -> bool {
    let Some((batch, index)) = id.split_once('-') else {
        return false;
    };
    valid_token(batch) && index.len() == 1 && index.as_bytes()[0].is_ascii_digit()
}

impl Request {
    pub fn access(&self) -> Access {
        match self {
            Self::List { .. } | Self::Search { .. } => Access::Headers,
            Self::Read { .. }
            | Self::Navigate { .. }
            | Self::Folder { .. }
            | Self::Expand { .. }
            | Self::Browse { .. }
            | Self::Cached { .. }
            | Self::Resolve { .. }
            | Self::Folders { .. } => Access::Read,
            _ => Access::Status,
        }
    }

    pub fn parse(name: &str, args: Value) -> Option<Self> {
        let fields = args.as_object()?;
        if fields.values().any(Value::is_null) {
            return None;
        }
        let empty = fields.is_empty();
        let offset = || u16::try_from(fields.get("offset").map_or(Some(0), Value::as_u64)?).ok();
        let limit = || {
            let n = fields.get("limit").map_or(Some(10), Value::as_u64)?;
            (1..=10).contains(&n).then_some(n as u8)
        };
        match name {
            "outlook_open" if empty => Some(Self::Open),
            "outlook_close" if empty => Some(Self::Close),
            "outlook_status" if empty => Some(Self::Status),
            "outlook_list_folders" => {
                let offset = offset()?;
                if fields
                    .keys()
                    .any(|k| !matches!(k.as_str(), "offset" | "expand_id"))
                {
                    return None;
                }
                if let Some(value) = fields.get("expand_id") {
                    let id = value.as_str()?;
                    return valid_folder_id(id).then(|| Self::Expand {
                        id: id.to_owned(),
                        offset,
                    });
                }
                Some(Self::Folders { offset })
            }
            "outlook_browse" => {
                if fields
                    .keys()
                    .any(|k| !matches!(k.as_str(), "limit" | "cursor" | "pages"))
                {
                    return None;
                }
                let cursor = match fields.get("cursor") {
                    Some(value) => Some(value.as_str().filter(|s| valid_token(s))?.to_owned()),
                    None => None,
                };
                let pages = fields.get("pages").map_or(Some(1), Value::as_u64)?;
                if !(1..=5).contains(&pages) {
                    return None;
                }
                Some(Self::Browse {
                    pages: pages as u8,
                    limit: limit()?,
                    cursor,
                })
            }
            "outlook_cached_headers" => {
                if fields
                    .keys()
                    .any(|k| !matches!(k.as_str(), "limit" | "offset" | "query"))
                {
                    return None;
                }
                let query = match fields.get("query") {
                    Some(value) => Some(value.as_str().filter(|s| safe_query(s))?.to_owned()),
                    None => None,
                };
                Some(Self::Cached {
                    limit: limit()?,
                    offset: offset()?,
                    query,
                })
            }
            "outlook_resolve" => {
                let reference = fields.get("reference")?.as_str()?;
                (fields.len() == 1 && valid_token(reference)).then(|| Self::Resolve {
                    reference: reference.to_owned(),
                })
            }
            "outlook_navigate" if args.get("target")?.as_str()? == "folder" => {
                let id = args.get("folder_id")?.as_str()?;
                (args.as_object()?.len() == 2 && valid_folder_id(id))
                    .then(|| Self::Folder { id: id.to_owned() })
            }
            "outlook_navigate" => {
                let NavigateArgs { target } = serde_json::from_value(args).ok()?;
                Some(Self::Navigate { target })
            }
            "outlook_search" => search::parse(args),
            "outlook_list_visible" => {
                let ListArgs { limit, query } = serde_json::from_value(args).ok()?;
                if !(1..=10).contains(&limit) || query.as_deref().is_some_and(|q| !safe_query(q)) {
                    return None;
                }
                Some(Self::List { limit, query })
            }
            "outlook_read" => {
                let ReadArgs { id, max_chars } = serde_json::from_value(args).ok()?;
                (valid_id(&id) && (1..=12000).contains(&max_chars))
                    .then_some(Self::Read { id, max_chars })
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn navigation_has_a_closed_set_of_targets_and_launch_modes() {
        for target in ["inbox", "focused", "other", "sent", "archive"] {
            let args = json!({"target":target});
            for mode in [
                Mode::Menu,
                Mode::Http,
                Mode::Demo,
                Mode::Ask,
                Mode::Headers,
                Mode::Status,
            ] {
                assert_eq!(
                    mode.parse_call("outlook_navigate", args.clone()).is_some(),
                    matches!(mode, Mode::Menu | Mode::Http | Mode::Demo)
                );
                let legacy = json!({
                    "target":target, "chat_reply":{"id":"b".repeat(32),"decision":"allow_once"}
                });
                assert!(mode.parse_call("outlook_navigate", legacy).is_none());
            }
        }
        for args in [
            json!({}),
            json!({"target":null}),
            json!({"target":"../mail/inbox/"}),
            json!({"target":"https://example.org/"}),
            json!({"target":"inbox", "url":"https://example.org/"}),
        ] {
            assert!(Mode::Http.parse_call("outlook_navigate", args).is_none());
        }
    }

    #[test]
    fn folder_ids_are_separate_from_message_ids_and_destinations_are_typed() {
        let id = format!("{}-f39", "d".repeat(32));
        assert!(!valid_id(&id));
        let folder = json!({"target":"folder","folder_id":id});
        for mode in [
            Mode::Demo,
            Mode::Http,
            Mode::Menu,
            Mode::Headers,
            Mode::Ask,
            Mode::Status,
        ] {
            let allowed = matches!(mode, Mode::Demo | Mode::Http | Mode::Menu);
            assert_eq!(
                mode.parse_call("outlook_list_folders", json!({"offset":40}))
                    .is_some(),
                allowed
            );
            assert_eq!(
                mode.parse_call("outlook_navigate", folder.clone())
                    .is_some(),
                allowed
            );
        }
        for args in [
            json!({"target":"folder"}),
            json!({"target":"folder","folder_id":"custom/path"}),
            json!({"target":"inbox","folder_id":id}),
            json!({"target":"folder","folder_id":id,"url":"https://invalid.example/"}),
            json!({"target":"folder","folder_id":format!("{}-f40","d".repeat(32))}),
        ] {
            assert!(Mode::Http.parse_call("outlook_navigate", args).is_none());
        }
        for args in [
            json!({"offset":-1}),
            json!({"offset":65536}),
            json!({"offset":0,"path":"x"}),
            json!({"offset":null}),
        ] {
            assert!(
                Mode::Http
                    .parse_call("outlook_list_folders", args)
                    .is_none()
            );
        }
    }

    #[test]
    fn legacy_replies_cannot_authorize_operations() {
        let reply = json!({"id":"b".repeat(32),"decision":"allow_once"});
        for mode in [
            Mode::Menu,
            Mode::Http,
            Mode::Demo,
            Mode::Ask,
            Mode::Headers,
            Mode::Status,
        ] {
            for (name, args) in [
                (
                    "outlook_search",
                    json!({"query":"fixture","chat_reply":reply}),
                ),
                ("outlook_list_folders", json!({"chat_reply":reply})),
                (
                    "outlook_read",
                    json!({"id":format!("{}-0","a".repeat(32)),"chat_reply":reply}),
                ),
                ("outlook_open", json!({"chat_reply":reply})),
            ] {
                assert!(mode.parse_call(name, args).is_none());
            }
        }
    }

    #[test]
    fn rejects_bad_args_and_excess_privilege() {
        for value in [
            json!(null),
            json!([]),
            json!({"limit":0}),
            json!({"limit":11}),
            json!({"limit":1.5}),
            json!({"query":"  "}),
            json!({"query":"a\nb"}),
            json!({"query":"a\u{200b}b"}),
            json!({"query":"a\u{202e}b"}),
            json!({"query":"a\u{e0062}b"}),
            json!({"query":null}),
            json!({"query":"z".repeat(201)}),
            json!({"url":"https://example.org"}),
            json!({"allow_read":true}),
        ] {
            assert!(Request::parse("outlook_list_visible", value).is_none());
        }
        assert!(Request::parse("outlook_search", json!({})).is_none());
        assert!(Request::parse("outlook_open", json!({"demo":true})).is_none());
        assert!(Request::parse("outlook_send", json!({})).is_none());
        let id = format!("{}-9", "a".repeat(32));
        assert!(Request::parse("outlook_read", json!({"id":id,"max_chars":12000})).is_some());
        for len in [0, 12001] {
            assert!(Request::parse("outlook_read", json!({"id":id,"max_chars":len})).is_none());
        }
        assert!(!valid_id("private-demo-key-1"));
    }
}

#[test]
fn paging_and_references_are_strict_and_require_a_menu_or_demo() {
    use serde_json::json;
    let token = "b".repeat(32);
    for (name, args) in [
        (
            "outlook_browse",
            json!({"limit":10,"pages":5,"cursor":token}),
        ),
        (
            "outlook_cached_headers",
            json!({"limit":1,"query":"a","offset":20}),
        ),
        ("outlook_resolve", json!({"reference":token})),
        (
            "outlook_list_folders",
            json!({"expand_id":format!("{token}-f0")}),
        ),
    ] {
        for mode in [
            Mode::Demo,
            Mode::Menu,
            Mode::Http,
            Mode::Ask,
            Mode::Headers,
            Mode::Status,
        ] {
            assert_eq!(
                mode.parse_call(name, args.clone()).is_some(),
                mode.can_navigate()
            );
        }
    }
    for (name, bad) in [
        ("outlook_browse", json!({"cursor":"abc"})),
        ("outlook_browse", json!({"cursor":null})),
        ("outlook_browse", json!({"pages":0})),
        ("outlook_browse", json!({"pages":6})),
        ("outlook_browse", json!({"limit":256})),
        ("outlook_browse", json!({"offset":10})),
        ("outlook_cached_headers", json!({"offset":-1})),
        ("outlook_cached_headers", json!({"limit":1.5})),
        ("outlook_cached_headers", json!({"query":"a\nb"})),
        ("outlook_cached_headers", json!({"cursor":token})),
        ("outlook_resolve", json!({"reference":token,"open":true})),
        ("outlook_resolve", json!({"reference":format!("{token}-0")})),
        ("outlook_read", json!({"id":token})),
        ("outlook_list_folders", json!({"expand_id":token})),
        ("outlook_search", json!({"query":"abc","from":null})),
    ] {
        assert!(Mode::Http.parse_call(name, bad).is_none());
    }
}
