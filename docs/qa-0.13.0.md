# Outlook MCP 0.13.0 regression report

The baseline is 0.12.0 at `aff60b4`. These checks use fictional mail in isolated Chrome processes. They do not inspect a live mailbox, Outlook identifiers or production message content.

The same offline Chrome fixture was exercised with both versions of `src/check.js`. The baseline returned `multiple_bodies` on a sender search and `navigation_unconfirmed` during a simulated Inbox transition. The updated reader offered three headers, returned only the selected reply, and verified Inbox and Focused after the folder label appeared.

## Grouped conversations

In 0.12.0 the reader rejected every pane with several visible bodies before checking the item key. Retrying with a new list ID could reproduce the same refusal. Increasing the access level could not disambiguate a reply.

The reader now checks the selected row and the message containers within one active pane. An exact item key must resolve to one body. If the row identifies only a conversation, the server can offer headers from separately identified replies. A second read checks the chosen item, its header, the conversation and the selected row without another click. A conflicting or missing association can still return `reading_pane_unconfirmed`. Opening a conversation can change the read state even if the tool returns only headers or an error.

| Offline scenario | Expected result |
| --- | --- |
| Sender search for `Jules Fixture`, first result, `max_chars` of 5000 | Three headers and `message_selection_required`. No draft text or Outlook keys. |
| Select the reply at 11:20 after articles change order | Only “Revised draft”, with `opened: false`. Quoted content stays out. |
| A specific item appears after two other replies | Wait for that item. Never select the first or last visible reply by default. |
| Duplicate, contradictory or missing identities, changed header or replaced container | Withhold text. A group shrinking during rendering cannot select the surviving reply. |
| Thirteen expanded items | At most ten filtered choices, `more_rendered: true`, with handles that expire after two minutes. |
| Another client lists mail or the owner loses Full Access | Old IDs become stale after listing. Headers blocks body reads even with a valid ID. |

## Inbox recovery

The 0.12.0 verifier could reject an intermediate unknown folder before its stability check. It also treated a background folder-tree loader as a busy message list. These are reproducible failure paths. The original mailbox's exact transition is unverified.

Tests exercise a delayed Inbox label, English and Polish unread badges, an unrelated loading tree branch, changing tabs, search recovery, routed document changes and duplicate rule destinations. A conflicting selected folder remains unknown. Tab changes still require an unambiguous Focused and Other pair.

## Owner permissions

Menu sessions start in Headers. The previous Restricted value decodes as Headers. Only the local owner can enable read-only Full Access after sign-in. One idle hour, reauthentication or disconnect revokes that grant. HTTP tests cover two clients, rejected legacy approval arguments and a downgrade between choice and read. Standalone local reviews remain available.

Run `scripts/check 2` for the build, menu, Rust, Chrome, HTTP and stdio tests. The optional window checks are listed in the [test instructions](../README.md#tests).
