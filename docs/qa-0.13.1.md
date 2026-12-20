# Diagnosing grouped reads in 0.13.1

## Scope

Version 0.13.0 could report the same `multiple_bodies` reason at six points in the reader. A past error with that reason alone cannot identify the failed check. The MCP transport passes the refusal through. It does not turn a successful list of choices into an error.

| Decision in the reader | New `diagnostic.cause` | Why text is withheld |
| --- | --- | --- |
| Select the active pane | `multiple_panes` | More than one reading pane is active. |
| Resolve an explicit target | `duplicate_target` | Several visible bodies claim the requested key. |
| Wait for a stable group | `group_changed` | Only one body remains from a group with no known target. |
| Validate each member before issuing choices | `missing_pane`, `missing_reply_key`, `missing_conversation_binding`, `reused_body`, `duplicate_reply_key` | A pane, a unique reply identity, the original conversation or a fresh body cannot be established. |
| Extract reply headers | `missing_reply_header` | At least one choice lacks both a verified sender and a verified subject. |
| Check the selected body | `nested_bodies`, `nested_item` | Several visible documents or another item boundary appear in the content. |

The diagnostic describes the last failed observation. Its fixed flags cover the selected row, the presence of a pane and the availability of structural markers. A key marked present may still be duplicated or conflicting. No mail text, attribute values, message IDs, HTML, addresses or query strings are included. A lack of evidence is a reason to stop. Never retry by selecting the first or last body.

## Confirmed failure path

A sender search returned a unique matching row with a conversation key and no specific item key. The active pane contained multiple labelled bodies. None had a recognized item key, message key, conversation key or enclosing article. The reader stopped at `missing_reply_key` before extracting candidate headers. This rules out transport errors and access policy as the cause of that refusal. The absence of recognized header markers does not establish that Outlook displayed no headers. Without a verified owner, the reader does not scan surrounding text for a header.

A second authorized check with 0.13.2 verified that the changed route identified the exact conversation from the selected row. Each visible body had a separate container with a header, contact and disclosure controls. No recognized per-reply keys, body links, sender fields or complete timestamps in the inspected date controls were available. Route equality identifies the conversation only. Neither observation returned text or reply choices. Both openings could have changed read state.

These versions leave the unkeyed layout unsupported. The positive test below uses a separately identifiable layout.

## Offline regression

The tests use an intercepted document in a temporary Chrome profile with networking disabled. They submit a sender search, use the result ID directly with a 5,000-character limit and change the route when opening the conversation.

- With separate message IDs on each body and headers in the enclosing articles, the reader offers three filtered headers. The test selects a reply by timestamp, changes the article order and reads only the selected text with the new ID. The row receives one click.
- When a reply has a key only inside a quote, the reader refuses with `missing_reply_key`. The client receives no text or partial choices. The old ID is invalid.
- The other conversation tests cover conflicting key aliases, duplicate keys, missing conversation linkage, missing headers, a replaced container, a shrinking group and stale handles. The MCP error test rejects unexpected fields and free-form diagnostic strings.

Run `scripts/check` on macOS with Chrome. These tests demonstrate the supported layouts. A live mailbox requires a separate owner-authorized check.

## Generalized reply selection in 0.13.3

The offline suite exercises two independent ways to confirm a newly opened thread with no individual reply keys.

- A sender search transitions to the exact conversation route. Separate interactive headings have repeated labels and distinct painted dates. The test reorders the replies before issuing IDs, selects by header and checks the text of one reply without a second click.
- A folder view has no search route. Its pane binds the thread through a conversation key. Semantic headers and Polish body labels allow selection without a URL transition.

Running the search setup against 0.13.2 reproduced `multiple_bodies` with `missing_reply_key`. The route matched and every reply had its own container, heading and controls. The same setup on 0.13.3 returned choices and the selected synthetic reply.

The negative cases cover a different route, an incomplete set of keys, missing or competing headers, hidden siblings, forged headings in mail, equal labels after redaction, nested documents, expiry, a new snapshot, changes in visibility through an external style, and transient changes to content or ownership. These are synthetic fixtures. A successful fixture run cannot establish that a specific live conversation has sufficiently distinct headers.

## Compound headers in 0.13.4

An authorized check of 0.13.3 confirmed a transition to the exact conversation and reached `missing_reply_header`. The app did not return choices or text. The structural report could establish that header elements were present. It could not establish which condition prevented the reader from obtaining a usable label.

A synthetic header containing a contact and an action button, with the time in the expandable control, reproduces that refusal on 0.13.3. On 0.13.4 the test reads only the selected reply, excluding the action caption. Separate tests check competing recipient controls, unknown date order, invalid dates, and combinations of header and date conflicts. The diagnostic flags cover the last failed observation and reject free-form data. The synthetic reproduction alone does not establish which condition occurred on a live mailbox.

## Separate headings in 0.13.5

The authorized 0.13.4 check found an exact conversation match and reported `missing_reply_header` with `competing_headers`. At least one reply had multiple headings or conflicting header boundaries. This check preceded date extraction. No reply handles or text were released. The cause does not reveal what the headings meant.

A fixture with separate headings for a contact, recipients, an action and a time reproduces that diagnostic on 0.13.4. The new reader can exclude recognized auxiliary fields and use the single remaining label. The fixture varies both heading order and reply order. Two plausible authors, an unclassified competing label or a recipient alone still prevent selection. The fixture does not establish that the real Outlook layout has these particular fields.
