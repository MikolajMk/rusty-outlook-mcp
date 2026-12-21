//! Classify absolute HTTP(S) addresses as untrusted text. Parsing never makes
//! a request, resolves a hostname or follows a redirect.
use super::invisible;
use percent_encoding::percent_decode_str;
use regex::Regex;
use std::sync::LazyLock;
use url::Url;

// Check key names in paths, queries and fragments. A URL may contain a
// credential even if its visible label looks like an ordinary pipeline ID.
static PRIVATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?ix)(?:^|[^a-z0-9])(?:",
        r"(?:access|refresh|id|auth|session|reset|private|api|security|invitation|verification)?[-_]?token|",
        r"(?:api|access|secret|private|subscription|account|client)[-_]?key|key|",
        r"client[-_]?secret|secret|pass(?:word|wd)?|pwd|hasło|haslo|",
        r"auth(?:orization|[-_]?key|[-_]?code)?|access|bearer|basic|jwt|otp|pin|code|passcode|ticket[-_]?granting|",
        r"sas[-_]?token|session[-_]?key|x[-_]?api[-_]?key|key[-_]?pair[-_]?id|",
        r"session(?:[-_]?id)?|jsessionid|sso|saml(?:request|response)|",
        r"sig(?:nature)?|sas|credential|assertion|sdata|sharedaccesssignature|",
        r"(?:password[-_]?)?reset|magic[-_]?link|verify|invitation|unsubscribe",
        r")(?:$|[^a-z0-9])"
    )).expect("fixed URL credential pattern")
});
static OPAQUE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)[a-z0-9_-]{32,}|\beyJ[a-z0-9_-]+\.[a-z0-9_-]+\.[a-z0-9_-]+")
        .expect("fixed opaque parameter pattern")
});

pub(super) fn shareable(value: &str) -> bool {
    if value.len() > 4096
        || value.contains(['\\', '"', '<', '>', '‹', '›', '［', '］'])
        || value.chars().any(|c| invisible(c) || c.is_whitespace())
    {
        return false;
    }
    let Some((_, rest)) = value.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() || authority.contains(['@', '%']) {
        return false;
    }
    let Ok(url) = Url::parse(value) else {
        return false;
    };
    if !matches!(url.scheme(), "http" | "https")
        || !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return false;
    }
    // Wrapped links can include recipient data and signed parameters. Keep
    // them private. Do not unwrap or circumvent click-time protection.
    if url.host_str().is_some_and(|host| {
        host.trim_end_matches('.')
            .ends_with(".safelinks.protection.outlook.com")
    }) {
        return false;
    }
    let mut decoded = rest[authority.len()..].to_owned();
    for _ in 0..=3 {
        if decoded.chars().any(invisible)
            || PRIVATE.is_match(&decoded)
            || decoded.contains("://")
            || decoded.contains('\\')
            || OPAQUE
                .find_iter(&decoded)
                .any(|s| !super::is_uuid(s.as_str()))
        {
            return false;
        }
        let Ok(next) = percent_decode_str(&decoded).decode_utf8() else {
            return false;
        };
        if next == decoded {
            return true;
        }
        decoded = next.into_owned();
    }
    false
}

#[test]
fn accepts_work_links_and_rejects_embedded_secrets() {
    for s in [
        "https://dev.azure.com/org/Project%20Alpha/_build/results?buildId=12345678&view=results",
        "https://dev.azure.com/org/_build?definitionId=123456",
        "https://github.com/example/repo/pull/1345678#issuecomment-1234567",
        "http://intranet:8080/ticket/ABC-123456",
        "https://example.test/28840f99-60da-4a81-ac65-9c2de36f4a8d/view",
    ] {
        assert!(shareable(s), "{s}");
    }
    for s in [
        "file:///tmp/x",
        "javascript:alert(1)",
        "https:////example.test/x",
        "https://user:pass@example.test",
        "https://example.test@other.test/",
        "https://example.test/?access_token=dummy",
        "https://example.test/?authkey=short",
        "https://example.test/?access=short",
        "https://example.test/?sasToken=short",
        "https://example.test/#id_token=dummy",
        "https://example.test/#/auth?code=short",
        "https://example.test/?api%5Fkey=hidden",
        "https://example.test/?%2573ig=short",
        "https://example.test/#token=short",
        "https://example.test/?X-Amz-Signature=short",
        "https://example.test/?sv=v&sig=short",
        "https://example.test/?url=https%3A%2F%2Fexample.test%2Fsecret",
        "https://example.test/reset/short",
        "https://example.test/private-token",
        "https://example.test/a%0d%0ab",
        "https://example.test/eyJdemo.x.y",
        "https://example.test/a/0123456789abcdef0123456789abcdef",
        "https://region.safelinks.protection.outlook.com/?url=x&data=y",
    ] {
        assert!(!shareable(s), "{s}");
    }
}
