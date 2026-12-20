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

## Offline regression

The tests use an intercepted document in a temporary Chrome profile with networking disabled. They submit a sender search, use the result ID directly with a 5,000-character limit and change the route when opening the conversation.

- With separate message IDs on each body and headers in the enclosing articles, the reader offers three filtered headers. The test selects a reply by timestamp, changes the article order and reads only the selected text with the new ID. The row receives one click.
- When a reply has a key only inside a quote, the reader refuses with `missing_reply_key`. The client receives no text or partial choices. The old ID is invalid.
- The other conversation tests cover conflicting key aliases, duplicate keys, missing conversation linkage, missing headers, a replaced container, a shrinking group and stale handles. The MCP error test rejects unexpected fields and free-form diagnostic strings.

Run `scripts/check` on macOS with Chrome. These tests demonstrate the supported layouts. A live mailbox requires a separate owner-authorized check.
