# Outlook MCP 0.17.1 verification

## Reproduction

A search can open a conversation with several expanded replies and no individual Outlook message identifiers. The initial click verifies the conversation. Reading a reply consumes its whole set of IDs. A later list also invalidates the previous IDs. In 0.17.0, both operations discarded the only evidence that the thread had been verified. A new read of the selected result then failed with `multiple_bodies` and `missing_reply_key`.

The two new search regression cases failed on 0.17.0 in an offline Chrome profile. One followed a successful read. In the other, a loading annotation on the message caused `stale_id` before the second attempt. The original live report did not establish the cause of the first expired ID.

A separate live check returned one message on the first read and `identity_unconfirmed` on the second. The selected row lacked a matching identity in the body. The first implementation only tracked groups. An offline reproduction confirmed the same failure and a separate timing case where a single reply appeared before its siblings.

The next live check succeeded on the first read but the second required a refresh. It did not establish which mutation occurred. The reader now distinguishes causes using a closed set of diagnostic values. A single verified message can tolerate toolbar updates while the body and its ancestor chain remain intact.

## Offline checks

Run `scripts/check 2` on macOS with Chrome. The [conversation tests](../src/browser/tests/conversations.rs) use synthetic messages, temporary profiles and intercepted routes with networking disabled.

- Search for one conversation with three replies, repeated sender labels, distinct timestamps and different pipeline URLs. Reorder the replies before issuing IDs. Select two different replies by time with a filtered list between them. Each response must contain only the selected message and its own link. Only the initial open may click the row.
- Read one unkeyed message twice through fresh row IDs. Check that the second read returns the identical message and URL without a click. Reject replaced bodies, edited text, modified links, extra replies, a changed row and removal of the pane. When siblings render 180 ms after the first body, offer the complete set of headers.
- Change the toolbar and presentation attributes around a single verified reply, then read the same text and link. Make hidden text visible with CSS and expect a refusal. A smaller requested budget must still limit the response. A changed link must invalidate the observation.
- Change a loading attribute. Verify that every original reply ID is unusable, then obtain fresh choices with a new row ID. Repeat an identical verified search after the list row is redrawn. Verify that no second search is submitted.
- In a normal folder, let the two-minute IDs expire. Verify that new choices are possible while the group remains intact and that rereading does not renew the 15-minute observation.
- Attempt to reuse the group after edits, transient edits, changed links, remounted bodies, changes in selection, a different folder or query, a route round trip, or a permission revision. A preselected pane without a verified open must also fail. No new reply IDs or body text may be returned on these paths.

These cases test the reader against controlled layouts. They cannot establish which changes occur in a particular live mailbox.

## Local verification

The offline MCP SDK checks made 589 calls. They included eight repeated single-message reads and 12 cycles through the same synthetic unkeyed conversation, alternating search, listing and filtered listing. Each cycle selected one reply by its timestamp, checked its text and URL, then rejected the consumed ID. The 170 existing layout and edge cases matched 0.17.0, and 56 folder and tab transitions passed. The RustSec audit found no advisories affecting the 132 locked dependencies.

The signed app bundle and synthetic menu checks passed.

Both complete runs of the updated build passed all 161 unit and browser tests and seven stdio tests.
