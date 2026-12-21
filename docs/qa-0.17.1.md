# Outlook MCP 0.17.1 verification

## Reproduction

A search can open a conversation with several expanded replies and no individual Outlook message identifiers. The initial click verifies the conversation. Reading a reply consumes its whole set of IDs. A later list also invalidates the previous IDs. In 0.17.0, both operations discarded the only evidence that the thread had been verified. A new read of the selected result then failed with `multiple_bodies` and `missing_reply_key`.

The two new search regression cases failed on 0.17.0 in an offline Chrome profile. One followed a successful read. In the other, a loading annotation on the message caused `stale_id` before the second attempt. The original live report did not establish the cause of the first expired ID.

## Offline checks

Run `scripts/check 2` on macOS with Chrome. The [conversation tests](../src/browser/tests/conversations.rs) use synthetic messages, temporary profiles and intercepted routes with networking disabled.

- Search for one conversation with three replies, repeated sender labels, distinct timestamps and different pipeline URLs. Reorder the replies before issuing IDs. Select two different replies by time with a filtered list between them. Each response must contain only the selected message and its own link. Only the initial open may click the row.
- Change a loading attribute. Verify that every original reply ID is unusable, then obtain fresh choices with a new row ID. Repeat an identical verified search after the list row is redrawn. Verify that no second search is submitted.
- In a normal folder, let the two-minute IDs expire. Verify that new choices are possible while the group remains intact and that rereading does not renew the 15-minute observation.
- Attempt to reuse the group after edits, transient edits, changed links, remounted bodies, changes in selection, a different folder or query, a route round trip, or a permission revision. A preselected pane without a verified open must also fail. No new reply IDs or body text may be returned on these paths.

These cases test the reader against controlled layouts. They cannot establish which changes occur in a particular live mailbox.

## Local verification

The offline MCP SDK checks made 562 calls. They included 12 cycles through the same synthetic unkeyed conversation, alternating search, listing and filtered listing. Each cycle selected one reply by its timestamp, checked its text and URL, then rejected the consumed ID. The 170 existing layout and edge cases matched 0.17.0, and 56 folder and tab transitions passed. The RustSec audit found no advisories affecting the 132 locked dependencies.

Both full passes completed with 156 unit and browser tests and seven stdio tests each. The signed app bundle and synthetic menu checks passed.
