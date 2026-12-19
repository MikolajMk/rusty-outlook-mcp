//! Effective access is bounded by the launch mode. A tool cannot grant itself access.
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
                Request::Navigate { .. } | Request::Folders { .. } | Request::Folder { .. }
            ) || self.can_navigate())
    }

    pub fn can_navigate(self) -> bool {
        self.menu_controlled() || self == Self::Demo
    }

    pub fn menu_controlled(self) -> bool {
        matches!(self, Self::Menu | Self::Http)
    }

    pub fn parse_call(self, name: &str, mut args: Value) -> Option<(Request, Option<ChatReply>)> {
        let reply = match args.as_object_mut()?.remove("chat_reply") {
            Some(value)
                if self.menu_controlled()
                    && matches!(
                        name,
                        "outlook_read"
                            | "outlook_search"
                            | "outlook_navigate"
                            | "outlook_list_folders"
                    ) =>
            {
                let reply: ChatReply = serde_json::from_value(value).ok()?;
                if !valid_token(&reply.id) {
                    return None;
                }
                Some(reply)
            }
            Some(_) => return None,
            None => None,
        };
        let request = Request::parse(name, args)?;
        self.allows(&request).then_some((request, reply))
    }

    pub fn ceiling(self) -> Access {
        match self {
            Self::Status => Access::Status,
            Self::Headers => Access::Headers,
            Self::Demo | Self::Ask | Self::Menu | Self::Http => Access::Read,
        }
    }
}

// Only the client sees the conversation. Its decision is an assertion by
// that trusted client, never proof of a human click or a broader grant.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChatReply {
    pub id: String,
    pub decision: ChatDecision,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatDecision {
    AllowOnce,
    Deny,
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
    Navigate { target: Destination },
    Folders { offset: u16 },
    Folder { id: String },
    Open,
    Status,
    Close,
    List { limit: u8, query: Option<String> },
    Search { limit: u8, query: String },
    Read { id: String, max_chars: u16 },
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
            | Self::Folders { .. } => Access::Read,
            _ => Access::Status,
        }
    }

    pub fn parse(name: &str, args: Value) -> Option<Self> {
        let empty = args.as_object()?.is_empty();
        match name {
            "outlook_open" if empty => Some(Self::Open),
            "outlook_close" if empty => Some(Self::Close),
            "outlook_status" if empty => Some(Self::Status),
            "outlook_list_folders" => {
                let offset = if empty {
                    0
                } else {
                    if args.as_object()?.len() != 1 {
                        return None;
                    }
                    u16::try_from(args.get("offset")?.as_u64()?).ok()?
                };
                Some(Self::Folders { offset })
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
            "outlook_list_visible" | "outlook_search" => {
                if args.get("query").is_some_and(Value::is_null) {
                    return None;
                }
                let ListArgs { limit, query } = serde_json::from_value(args).ok()?;
                if !(1..=10).contains(&limit) || query.as_deref().is_some_and(|q| !safe_query(q)) {
                    return None;
                }
                if name == "outlook_search" {
                    Some(Self::Search {
                        limit,
                        query: query?,
                    })
                } else {
                    Some(Self::List { limit, query })
                }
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
                let reply = json!({"id":"b".repeat(32),"decision":"allow_once"});
                assert_eq!(
                    mode.parse_call(
                        "outlook_navigate",
                        json!({"target":target,"chat_reply":reply})
                    )
                    .is_some(),
                    mode.menu_controlled()
                );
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
    fn chat_replies_are_strict_and_only_available_on_menu_operations() {
        let reply = json!({"id":"b".repeat(32),"decision":"allow_once"});
        for mode in [Mode::Menu, Mode::Http] {
            assert!(
                mode.parse_call(
                    "outlook_search",
                    json!({"query":"fixture","chat_reply":reply})
                )
                .is_some()
            );
            for name in [
                "outlook_list_visible",
                "outlook_close",
                "outlook_open",
                "outlook_status",
            ] {
                assert!(mode.parse_call(name, json!({"chat_reply":reply})).is_none());
            }
            for bad in [
                Value::Null,
                json!(true),
                json!({"id":"short","decision":"allow_once"}),
                json!({"id":"b".repeat(32),"decision":"always"}),
                json!({"id":"b".repeat(32),"decision":"allow_once","policy":"full"}),
            ] {
                assert!(
                    mode.parse_call(
                        "outlook_search",
                        json!({"query":"fixture","chat_reply":bad})
                    )
                    .is_none()
                );
            }
        }
        for mode in [Mode::Demo, Mode::Ask, Mode::Headers, Mode::Status] {
            assert!(
                mode.parse_call(
                    "outlook_search",
                    json!({"query":"fixture","chat_reply":reply})
                )
                .is_none()
            );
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
