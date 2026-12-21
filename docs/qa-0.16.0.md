# Outlook MCP 0.16.0 verification

## Scope

All mailbox tests in this report use synthetic messages. The routed Chrome fixture intercepts document loads with networking and DNS disabled. It exercises the production HTTPS origin checks, Web Crypto fingerprints and full document changes. The separate offline demo runs on a blank page. Neither fixture proves that a particular Outlook tenant exposes the same controls or interprets every search phrase the same way.

## Reproduction

Run `scripts/check 2` on macOS with Chrome installed. The suite includes formatting, Clippy, building and verifying the ad hoc signed menu app, synthetic menu states, Rust tests, Chrome scenarios and HTTP and stdio client tests. Run `cargo audit --deny warnings` with the local Cargo home configured for the dependency audit.

- [Search parsing](../src/policy/search.rs) checks real calendar dates, leap years, single days, inclusive ranges, quoting, mixing filters with raw queries and final query length. The demo has fixed dates for reproducible searches.
- [Browsing](../src/browser/tests/browsing.rs) verifies a virtualized search with 50 distinct items, eight mounted rows and asynchronous replacement on scroll. Consecutive pages must join in order without duplicates. Five automatic pages can return an earlier reference, scroll back and rebind it to a fresh ID. A changed header, missing boundary, conflicting key, changed query, busy view, expired cursor or replay must fail safely.
- [Reference resolution](../src/browser/tests/browsing.rs) checks a real document change from the fixture Inbox to Sent and back. The wrong view is refused. Rebinding after returning leaves the reading pane unopened. A changed raw subject that produces the same masked text still fails. A grouped sender search requires picking an individual reply.
- [Index tests](../src/browser/browse.rs) exercise eviction after 200 entries, expiration after 15 minutes, paging and removal of read IDs. Cancellation during a multi-page operation leaves the index empty.
- [Folder tests](../src/browser/tests/folders.rs) cover two branches with identically named children, delayed expansion, built-in expansion without a custom navigation handle, stale or substituted controls, duplicate buttons, filtered paths and unintended view changes.
- [Shared HTTP tests](../src/mcp/http/tests.rs) verify that Headers denies the new operations. Two clients share a single index and cursor under Full Access. A rapid downgrade and regrant invalidates both and rejects prior references.

## Local results

Both full passes completed with 141 Rust and Chrome tests and seven stdio tests each. The synthetic menu checks passed. The RustSec audit scanned 104 dependencies without findings.

## Additional offline checks

An independent MCP SDK client ran 57 calls against the signed demo for the new features. It exercised invalid arguments, multi-page results, masked local filtering, a grouped read through a fresh reference, closing the session and verifying the empty index after reopening. Existing SDK scenarios added 394 calls against the signed demo and 41 against a modified synthetic fixture. The concurrency checks returned `busy` on saturation without misrouting any result.

A separate comparison of 170 synthetic DOM cases matched the preceding release. A navigation sequence verified 56 transitions, including rejection of replaced folder handles. These checks cover known layouts. Outlook may still omit or virtualize rows, render unknown expansion controls or change the search field during a request. None of the coverage labels establishes mailbox-wide completeness.
