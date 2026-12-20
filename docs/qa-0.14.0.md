# Outlook MCP 0.14.0 verification

## Scope

All 0.14.0 checks used synthetic mail. The real 0.13.5 session remained online throughout the work. The previous live failures motivated the fixtures below. Their exact causes in a particular Outlook layout still need a live check after deployment.

Run `scripts/check 2` on macOS with Chrome for the repository regression suite. It validates the JavaScript, checks the Rust code, builds the menu app, tests the menu with synthetic states and runs the Rust, offline Chrome and stdio tests twice. The fixture in `src/browser/tests/routed.rs` exercises real document navigation with networking disabled and intercepted responses.

## Regression cases

| Area | Setup | Required outcome |
| --- | --- | --- |
| Folder hierarchy | Two branches contain rule destinations. Hide the second parent, change its key, remove a level, disable a parent or collapse a branch. | The child never borrows the preceding branch or becomes an actionable top-level folder. A change after listing invalidates the handle. A rename during navigation fails confirmation. |
| Duplicate destinations | Use equal displayed paths, duplicate keys and two different full paths ending in the same leaf. | Ambiguous entries have no handle. The two complete, distinct paths still open their own messages. |
| Inbox recognition | Use 33 custom rows and a single Inbox anchor. Vary unread, total and selected labels. Repeat with a nested Inbox and a separate badge. | The folder and tab remain verifiable. The counter and descendants never become part of the parent name. Unknown labels and conflicting routes still fail. |
| Message boundaries | Render a separate document, a pure one-document wrapper, a conflicting conversation marker, a quoted block and a paragraph after an Outlook reply separator. | Mixed content and conflicting markers withhold text. The wrapper returns only its message. The paragraph following the separator is excluded. Table cells and adjacent blocks remain distinct. |
| Conversation selection | Change the pane's focus class or append an empty header button. Independently change a reply, move it, replace it or remove a sibling. | The cosmetic cases preserve the exact selected reply. Content and structural changes reject the old selection. A complete semantic article can identify a reply without a header wrapper. |
| Local filtering | Supply a masked value, a truncated suffix, ordinary brackets and display brackets. Change a row between internal header pages. | Only displayed fields match. A match after the first page is found before the limit. A mid-filter change invalidates the operation and old IDs. |
| Header fidelity | Supply two explicit sender labels, a separately marked recipient in Sent and dates from several locales. | Competing senders yield no name. Recipient data stays separate. Only complete, unambiguous timestamps participate in chronological sorting. |

The tests are in [folders.rs](../src/browser/tests/folders.rs), [consistency.rs](../src/browser/tests/consistency.rs) and [conversations.rs](../src/browser/tests/conversations.rs).

## Release checks

Both final runs passed all 122 tests each, including 115 Rust and browser tests and seven stdio tests. Formatting, Clippy, menu tests and local signature verification passed. The signed demo passed 167 SDK checks across 394 tool calls. The modified offline demo passed all 21 checks on each of three runs.

The extended local checks also used a standard MCP SDK client, an offline demo with the changed layouts and two browser matrices covering 170 scenarios. These extra probes include deliberate refusals and are separate from the repository test count. The local filter oracle compares returned headers with the sanitized display. A literal bracket can match a visible masking marker. The hidden source value must yield no match.

## Remaining live verification

Check the installed version, Inbox recognition and the two tabs if enabled. Inspect `unavailable_by_reason` and confirm exact nested paths before visiting rule destinations. Verify a known conversation with a brief delay between header selection and reading. A refusal should contain only fixed reason codes and structural flags. Preserve the refusal if the reply cannot be identified safely.

An earlier isolated Chrome startup failure preceded the first mailbox operation. Test builds now print the I/O error kind if that startup fails. The original cause remains unconfirmed.
