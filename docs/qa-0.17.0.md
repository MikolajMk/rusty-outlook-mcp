# Outlook MCP 0.17.0 verification

## Regression

The same URL and number masking rules previously applied to both menu policies. An ordinary work link could become `[redacted]` even in Full Access. A labelled link supplied only its visible text. The new rules follow the live permission grant and keep the existing MCP request and response shape.

## Reproduction

Run `scripts/check 2` on macOS with Chrome. The suite uses synthetic mail and isolated Chrome profiles. For a manual offline check, start `stdio --demo`, open the demo and use `outlook_search` with `{"subject":"Northern pipeline"}`. Read the returned row with `outlook_read`. Expect a ticket number, a labelled pipeline URL and a redaction notice. Neither the signed URL nor the login code should appear.

- [Privacy filters](../src/privacy.rs) exercise work IDs, verification codes, credentials in mixed text, incomplete URLs and output budgets.
- [URL tests](../src/privacy/links.rs) cover Azure DevOps and GitHub URLs, user information, signed query strings, percent-encoded keys, fragment tokens, nested URLs, reset paths and Safe Links wrappers.
- [Chrome tests](../src/browser/tests/links.rs) verify labelled and visible links, hidden elements, quote boundaries, changing destinations, grouped replies, zero link activations and matching on the released header fields.
- [HTTP tests](../src/mcp/http/tests.rs) exercise the real policy switch on a temporary synthetic mailbox. Full Access returns the pipeline URL while masking the signed destination and OTP. Returning to Headers denies message reads.
- [Standalone review tests](../src/browser/tests.rs) verify that link destinations and codes remain hidden in the stricter review flow.

These checks cover the supplied synthetic layouts. They do not establish which URL, wrapper or label a particular live message contains.

## Local results

Both full passes completed with 149 unit and browser tests and seven stdio tests each. The RustSec audit scanned 132 dependencies without findings after upgrading the URL parser to 2.5.9. The offline SDK runs covered 500 calls, including a check that a client cannot request raw output. All 170 comparison cases matched the previous release, and 56 navigation transitions passed. The installed bundle passed the offline pipeline test and two HTTP clients verified the unchanged set of 11 tools.
