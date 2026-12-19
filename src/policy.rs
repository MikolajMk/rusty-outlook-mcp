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
    }

    pub fn ceiling(self) -> Access {
        match self {
            Self::Status => Access::Status,
            Self::Headers => Access::Headers,
            Self::Demo | Self::Ask | Self::Menu | Self::Http => Access::Read,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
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

pub fn valid_id(id: &str) -> bool {
    let Some((batch, index)) = id.split_once('-') else {
        return false;
    };
    batch.len() == 32
        && batch
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        && index.len() == 1
        && index.as_bytes()[0].is_ascii_digit()
}

impl Request {
    pub fn access(&self) -> Access {
        match self {
            Self::List { .. } | Self::Search { .. } => Access::Headers,
            Self::Read { .. } => Access::Read,
            _ => Access::Status,
        }
    }

    pub fn parse(name: &str, args: Value) -> Option<Self> {
        let empty = args.as_object()?.is_empty();
        match name {
            "outlook_open" if empty => Some(Self::Open),
            "outlook_close" if empty => Some(Self::Close),
            "outlook_status" if empty => Some(Self::Status),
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
