# Outlook MCP 0.12.0 regression report

This report describes version 0.12.0. See the [current permissions](../README.md#sign-in-and-permissions) for newer releases.

Baseline 0.11.0 at `1f26b84`. The reproductions use fictional mail in isolated Chrome processes, including local HTTP clients sharing a worker. The routed fixture intercepts document loads while networking and DNS are disabled. The tests exercise real document replacement, the production origin checks, and policy changes. They cannot establish which DOM or search scope a particular Microsoft tenant uses.

## Root causes and fixes

| Symptom | Cause in the baseline | Verification in 0.12.0 |
| --- | --- | --- |
| Switching to Other could return the first Focused message. | A new DOM node counted as new mail even when its identifiers were unchanged. | Compare the set of mail identities separately from node stability. Delay the real results while recreating the previous rows. |
| A second query could return the first query's results. | The search box and old results heading looked correct after a list remount. | Require evidence of a list transition. Keep support for overlapping results and verified repeats. |
| A list could return previous headers while the Inbox was loading. | Listing skipped the busy check. | Withhold headers during loading and invalidate old handles. |
| Two tabs could contribute rows to the same snapshot. | The extractor walked every visible list. | Scope counts, reads and snapshots to the selected tab's associated panel when present. Reject dangling associations. |
| A stale search notice could confirm an empty Inbox. | One predicate accepted both search and folder empty states. | Distinguish the two states in English and Polish. |
| A zero-result search could fail with `tab_changed`. | The list element disappeared even though a search heading and an explicit empty notice remained. | Recognize that combination and allow a return to Inbox. |
| Two timestamps in the same second could sort incorrectly. | ISO parsing dropped fractions before sorting. | Preserve up to seven fractional digits and compare after timezone normalization, before applying the limit. |
| A remounted pane could disclose the previous message. | Node identity alone missed a replacement node containing old text. | Require matching Outlook identity when a body was already visible. Return no text without a match. |
| A selected row could disclose an unrelated pane. | Selection bypassed the checks tied to a new click. | Require binding for preselected rows as well. Never click a second time automatically. |
| Long ordinary subjects set `redacted`. | The same flag represented truncation and masking. | Report `truncated` independently on the header and its page. |
| A mailbox with routing rules could appear to be missing new mail. | The five fixed destinations excluded rule folders. | Navigate by verified, temporary handles. Test two distinct Alerts paths, direct delivery outside both Inbox tabs, 108 rendered folders, pagination, stale handles and masked paths. |
| Idle local connections could occupy request slots for the full header deadline. | The HTTP server waited equally long for a first byte and a partial header. | Release silent sockets after 750 ms. Keep the existing header deadline for active clients. |

## Permission checks

- **Headers Only** allows rendered headers and local filtering. It blocks folder discovery, navigation, server searches and message bodies.
- **Restricted** asks for each folder page, destination, search or read. Changing arguments, replaying an answer or changing policy invalidates the approval. The client remains responsible for asking the user.
- **Full Read** allows these actions until the owner changes policy, the session ends or the idle rule applies. A downgrade invalidates pending work.
- Two HTTP clients share one view. Listing mail replaces message IDs. Paging through folders replaces folder handles. Status exposes no raw folder names or message text.

## Reproduction

Run `scripts/check 2` on macOS with Chrome installed. Review the [view and pane tests](../src/browser/tests/consistency.rs), [folder tests](../src/browser/tests/folders.rs), [document navigation tests](../src/browser/tests/routed.rs) and [shared HTTP tests](../src/mcp/http/tests.rs). The optional real-window test command is in the [README](../README.md).

The fixture models the outcome of delivery rules. It does not configure Outlook rules. A hidden branch or a virtualized row may be absent from the rendered tree. The server cannot infer the latest message across an entire mailbox from a partial list.
