//! Translate literal filters into Outlook Web's Advanced Query Syntax.
//! Raw AQS remains a separate input, subject to the same final size limit.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchArgs {
    #[serde(default = "default_limit")]
    limit: u8,
    query: Option<String>,
    from: Option<String>,
    subject: Option<String>,
    received: Option<String>,
    received_until: Option<String>,
}

fn date(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    if bytes.len() != 10
        || !bytes.iter().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                *b == b'-'
            } else {
                b.is_ascii_digit()
            }
        })
    {
        return None;
    }
    let year: u16 = raw[..4].parse().ok()?;
    let month: u8 = raw[5..7].parse().ok()?;
    let day: u8 = raw[8..].parse().ok()?;
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    (year >= 1000 && (1..=days).contains(&day)).then(|| format!("{month:02}/{day:02}/{year}"))
}

pub(super) fn parse(args: Value) -> Option<Request> {
    let SearchArgs {
        limit,
        query,
        from,
        subject,
        received,
        received_until,
    } = serde_json::from_value(args).ok()?;
    let mut terms = Vec::new();
    for (field, value) in [("from", from), ("subject", subject)] {
        if let Some(value) = value {
            if !safe_query(&value) || value.contains(['"', '\\']) {
                return None;
            }
            terms.push(format!(r#"{field}:"{}""#, value.trim()));
        }
    }
    match (received, received_until) {
        (Some(start), Some(end)) if start <= end => {
            terms.push(format!("received:{}..{}", date(&start)?, date(&end)?))
        }
        (Some(day), None) => terms.push(format!("received:{}", date(&day)?)),
        (None, None) => {}
        _ => return None,
    }
    let query = match query {
        Some(q) if terms.is_empty() => q,
        None => terms.join(" AND "),
        _ => return None,
    };
    ((1..=10).contains(&limit) && safe_query(&query)).then_some(Request::Search { limit, query })
}

#[test]
fn literal_filters_are_bounded_and_dates_are_unambiguous() {
    use serde_json::json;
    assert_eq!(
        parse(
            json!({"from":"A B", "subject":"Q1", "received":"2024-02-29", "received_until":"2024-03-02"})
        ),
        Some(Request::Search {
            limit: 10,
            query: r#"from:"A B" AND subject:"Q1" AND received:02/29/2024..03/02/2024"#.into()
        })
    );
    assert_eq!(
        parse(json!({"received":"2000-02-29"})),
        Some(Request::Search {
            limit: 10,
            query: "received:02/29/2000".into()
        })
    );
    for args in [
        json!({"received":"1900-02-29"}),
        json!({"received":"2025-04-31"}),
        json!({"received":"2026-02-1"}),
        json!({"received":"2026-00-01"}),
        json!({"received_until":"2025-01-01"}),
        json!({"from":"  "}),
        json!({"received":"2026-01-02","received_until":"2026-01-01"}),
        json!({"query":"x","subject":"x"}),
        json!({"from":"a\" OR x"}),
        json!({"subject":"x\\"}),
        json!({"subject":"x".repeat(200)}),
    ] {
        assert!(parse(args).is_none());
    }
}
