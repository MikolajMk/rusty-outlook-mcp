//! Reduce accidental disclosures before preview, truncation and serialization.
//! This is a conservative filter for common formats, never an authorization check.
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
        r"|\b(?:password|passwd|hasło|haslo|api[ _-]?key|(?:access|refresh)[ _-]?token|client[ _-]?secret)\s*[:=]\s*\S+",
        r"|\b(?:otp|pin|kod|code)\b[^\n\d]{0,40}\d(?:[ -]?\d){3,9}\b",
        r"|\b\d{6,8}\b",
        r"|[a-z0-9_-]{32,}",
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

pub fn clean(raw: &str, limit: usize, multiline: bool) -> PlainText {
    let normalized = normalize(raw, multiline);
    let filtered = SENSITIVE.replace_all(&normalized, |captures: &regex::Captures<'_>| {
        let link = captures.name("link").map_or("", |m| m.as_str());
        let suffix = &link[link.trim_end_matches([')', '.', ',', '!', '?']).len()..];
        format!("[redacted]{suffix}")
    });
    let mut chars = filtered.chars();
    let value = chars.by_ref().take(limit).collect();
    PlainText {
        value,
        redacted: filtered != normalized,
        truncated: chars.next().is_some(),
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
