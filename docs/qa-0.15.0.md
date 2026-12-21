# Outlook MCP 0.15.0 verification

## What changed

The Teams MCP server search returns separate conversation and message identifiers. It can recheck those identifiers and search a session cache. This Outlook connector has a different boundary. It reads a verified Outlook Web view, and some conversations expose only a conversation identifier. The connector can reuse a verified search after the list redraws, but it never infers a reply identifier from a label, timestamp or row position.

The regression suite exercises these cases using synthetic mail and isolated Chrome profiles. Run `scripts/check 2` on macOS with Chrome.

| Area | Expected result |
| --- | --- |
| Mailbox groups | Four keyless group headings above thirty rows yield twenty-eight non-built-in paths. Repeated paths have no handles. Account labels and Outlook keys stay private. |
| Rule destinations | A selectable keyless leaf can be visited under a verified group. Replacing the node, renaming the parent, collapsing the group or breaking the hierarchy invalidates its handle. |
| Inbox | A separate unread count, a complete count suffix and a uniquely paired set of pressed buttons are recognized. Loading labels and conflicting controls do not confirm a tab. |
| Search | The exact same query in the verified view survives a replacement of rows with the same ordered unique keys. A fresh snapshot invalidates previous IDs. A different set needs a new, verified search. |
| Sent Items | A sole painted label with no verified address role is filterable as `display_name`. A conflicting label, tooltip or preview cannot establish a sender or recipient. |
| Conversation | Wait for late content and header changes before publishing choices. A selected row can remount while reply objects remain watched. A changed unread badge, focus styling and ordinary toolbar actions leave the intended reply available without another click. |
| Refusals | Reject duplicate keys, a different row, a lost selection, changed reply headers, a replaced body, a moved pane or a transient body edit. Return a fixed reason for a revoked choice without exposing text. |

The tests live in [folders.rs](../src/browser/tests/folders.rs), [consistency.rs](../src/browser/tests/consistency.rs) and [conversations.rs](../src/browser/tests/conversations.rs).

## Verification on a connected mailbox

Synthetic checks cannot establish the exact layout of a live mailbox. Use only a mailbox and conversation authorized by the owner. Check the installed version and permissions. Inspect the aggregate folder counts and confirm a complete, unambiguous path before visiting a rule destination. Exercise both Inbox tabs when available. Run the same authorized search twice and check that the second page has fresh IDs. Select the intended reply using its verified header. Check for bounded text and no second click. Never include queries, folder paths, mail fields or actual identifiers in a shared report.
