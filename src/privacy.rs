//! Reduce accidental disclosures before preview, truncation and serialization.
//! This is a conservative filter for common formats, never an authorization check.
mod links;
use regex::Regex;
use std::sync::LazyLock;

pub fn invisible(c: char) -> bool {
    c.is_control()
        || matches!(c,
        '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' |
        '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' |
        '\u{e0000}'..='\u{e007f}')
}

static SENSITIVE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)",
        r"(?P<link>(?:https?://|ftp://|www\.|mailto:|data:|file://|javascript:|tel:)[^\s‹›]+)",
        r"|\b(?:bearer|basic)\s+[a-z0-9._~+/-]+=*",
        r"|\b(?:password|passwd|pwd|hasło|haslo|api[ _-]?key|(?:access|refresh|id|auth|session|private)?[ _-]?token|(?:client[ _-]?)?secret|authorization)\s*[:=]\s*(?:(?:bearer|basic)\s+)?\S+",
        r"|\b(?:otp|pin|kod|code|passcode|login|verification|one[ -]time password)\b[^\n\d/]{0,40}\d(?:[ -]?\d){3,9}\b",
        r"|(?P<opaque>[a-z0-9_-]{32,})",
        r"|(?P<number>\b\d{6,8}\b)",
        r"|-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*",
    )).expect("constant redaction patterns")
});

pub struct PlainText {
    pub value: String,
    pub redacted: bool,
    pub truncated: bool,
}

pub fn normalize(raw: &str, multiline: bool) -> String {
    raw.chars()
        .filter_map(|c| match c {
            '\n' if multiline => Some('\n'),
            '\n' | '\r' | '\t' => Some(' '),
            c if invisible(c) => None,
            // Keep mail out of HTML tags and Markdown image/link syntax in text renderers.
            '<' => Some('‹'),
            '>' => Some('›'),
            '[' => Some('［'),
            ']' => Some('］'),
            _ => Some(c),
        })
        .collect()
}

// Selected by the worker from the live owner grant, never from MCP input.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Disclosure {
    Strict,
    Full,
}

static WORK_ID: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)(?:\b(?:ticket|pipeline|build|release|run|task|issue|bug|deployment|job|pr|pull request|",
        r"work[ -]?item|incident|request|case|document|order|invoice|project|reference|",
        r"zgłoszeni[ae]|zadani[ae]|identyfikator|numer|id)(?:[ _-]?(?:id|number|no\.?))?",
        r"[ \t]*[:=#-]?[ \t]*|\b[a-z][a-z0-9]{1,14}-|#)$"
    )).expect("fixed work identifier pattern")
});
static LOGIN_PREFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:code|kod|pin|otp|password|passcode|secret|token|key|login|verification|mfa|2fa|one.time|hasło|logowani[ae])\b[\s:=#-]*$")
        .expect("fixed login prefix pattern")
});
static LOGIN_SUFFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s+(?:(?:is|to)\s+)?(?:(?:your|twój|the)\s+)?(?:verification|security|login|passcode|kod|code|pin|otp|password|hasło)\b")
        .expect("fixed login suffix pattern")
});

fn is_uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

fn work_identifier(text: &str, m: regex::Match<'_>) -> bool {
    let before = &text[..m.start()];
    let after = &text[m.end()..];
    if LOGIN_PREFIX.is_match(before) || LOGIN_SUFFIX.is_match(after) {
        return false;
    }
    is_uuid(m.as_str())
        || (m.as_str().bytes().all(|c| c.is_ascii_digit()) && WORK_ID.is_match(before))
}

pub fn clean(raw: &str, limit: usize, multiline: bool) -> PlainText {
    Disclosure::Strict.clean(raw, limit, multiline, false)
}

impl Disclosure {
    pub fn clean(self, raw: &str, limit: usize, multiline: bool, incomplete: bool) -> PlainText {
        let normalized = normalize(raw, multiline);
        let mut value = String::new();
        let mut redacted = false;
        let mut truncated = false;
        let mut last = 0;
        for captures in SENSITIVE.captures_iter(&normalized) {
            let matched = captures.get(0).expect("whole match");
            value.push_str(&normalized[last..matched.start()]);
            last = matched.end();
            let mut suffix = "";
            if captures.name("link").is_some() {
                let link = matched.as_str();
                let url = link.trim_end_matches([')', '.', ',', '!', '?']);
                suffix = &link[url.len()..];
                if self == Self::Full
                    && (!incomplete || last < normalized.len())
                    && links::shareable(url)
                {
                    // A partial address could lead to a different resource.
                    if value.chars().count() + url.chars().count() > limit {
                        value.push('…');
                        truncated = true;
                        break;
                    }
                    value.push_str(link);
                    continue;
                }
            } else if self == Self::Full
                && (captures.name("number").is_some() || captures.name("opaque").is_some())
                && work_identifier(&normalized, matched)
            {
                value.push_str(matched.as_str());
                continue;
            }
            value.push_str("[redacted]");
            value.push_str(suffix);
            redacted = true;
        }
        if !truncated {
            value.push_str(&normalized[last..]);
        }
        let mut chars = value.chars();
        PlainText {
            value: chars.by_ref().take(limit).collect(),
            redacted,
            truncated: truncated || chars.next().is_some(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn removes_common_secrets_and_formatting_before_applying_the_cap() {
        for sample in [
            "Kod do logowania 12 34 56",
            "PIN: 1498",
            "882244 is your code",
            "Bearer abc.def-ghi",
            "hasło=secret",
            "api_key: something",
            "ht\u{200b}tps://example.invalid/?access=abc",
            "-----BEGIN PRIVATE KEY-----\nkeydata",
        ] {
            let safe = clean(sample, 500, true);
            assert!(safe.redacted && safe.value.contains("[redacted]"));
            assert!(!safe.value.contains("keydata"));
        }
        let tiny = clean("123456", 2, true);
        assert_eq!(tiny.value, "[r");
        assert!(tiny.truncated);
        let clean = clean(
            "🚲ł\u{202e}\n![img](https://example.invalid) <a>",
            500,
            false,
        );
        assert_eq!(clean.value, "🚲ł !［img］([redacted]) ‹a›");
    }
    #[test]
    fn neutral_formatting_changes_are_not_secret_removal() {
        let subject = clean("[EXT]\tRe: [Project] <PR #9>", 100, false);
        assert_eq!(subject.value, "［EXT］ Re: ［Project］ ‹PR #9›");
        assert!(!subject.redacted && !subject.truncated);
        assert!(clean("[EXT] Code 123456", 100, false).redacted);
    }

    #[test]
    fn everyday_text_is_preserved_and_counted_by_scalar() {
        let clean = clean("Żuraw 🍏\n16:00 w sali 123", 8, true);
        assert_eq!(clean.value, "Żuraw 🍏\n");
        assert!(clean.truncated && !clean.redacted);
    }
}

#[test]
fn full_disclosure_keeps_business_ids_and_urls_while_masking_secrets_in_the_same_text() {
    let source = "Ticket #123456 and CDP-7654321. Pipeline ID 12345678, OTP 334455. BuildId=934567. Zgłoszenie 876543. https://dev.azure.com/org/proj/_build/results?buildId=12345678&view=results. Secret: samplepassword";
    let safe = Disclosure::Full.clean(source, 1000, true, false);
    for allowed in [
        "#123456",
        "CDP-7654321",
        "Pipeline ID 12345678",
        "BuildId=934567",
        "Zgłoszenie 876543",
        "https://dev.azure.com/org/proj/_build/results?buildId=12345678&view=results.",
    ] {
        assert!(safe.value.contains(allowed), "{allowed} in {}", safe.value);
    }
    assert!(
        safe.redacted && !safe.value.contains("334455") && !safe.value.contains("samplepassword")
    );
    assert!(!clean(source, 1000, true).value.contains("123456"));
    for input in [
        "Project 123456",
        "PR #8765432",
        "runId=12345678",
        "ABC-778899",
        "ID 12345678-60da-4a81-ac65-9c2de36f4a8d",
    ] {
        let safe = Disclosure::Full.clean(input, 200, false, false);
        assert_eq!(safe.value, input);
        assert!(!safe.redacted);
    }
}

#[test]
fn full_disclosure_never_promotes_a_code_or_an_incomplete_url_to_a_work_link() {
    for s in [
        "Code #123456",
        "MFA-123456",
        "123456 is your code",
        "ticket 123456 is your OTP",
        "PIN: 123456",
        "Kod do logowania 12 34 56",
        "Authorization: Bearer abc.xyz",
        "Token=abcdefgh",
        "Password: abcdefgh",
        "https://example.test/a?token=short",
        "Code in https://example.test/123456?sig=short",
        "https://example.test/#access%5ftoken=short",
        "https://user:short@example.test/",
        "javascript:alert(123456)",
        "data:text/plain,short",
        "file:///short",
        "https://example.test/token/short",
        "-----BEGIN PRIVATE KEY-----\nabcdefgh",
    ] {
        let safe = Disclosure::Full.clean(s, 4096, true, false);
        assert!(safe.redacted, "{s}");
        for hidden in [
            "123456",
            "12 34 56",
            "short",
            "abc.xyz",
            "abcdefgh",
            "example.test",
        ] {
            assert!(
                !safe.value.contains(hidden),
                "{s} rendered as {}",
                safe.value
            );
        }
    }
    let link = "https://dev.azure.com/example/project/_build/results?buildId=1234567";
    let clipped = Disclosure::Full.clean(link, 40, true, false);
    assert!(clipped.truncated && !clipped.value.contains("https"));
    let incomplete = Disclosure::Full.clean(link, 100, true, true);
    assert!(incomplete.redacted && !incomplete.value.contains("https"));
    let exact = Disclosure::Full.clean(link, link.len(), true, false);
    assert_eq!(exact.value, link);
    assert!(!exact.redacted && !exact.truncated);
}
