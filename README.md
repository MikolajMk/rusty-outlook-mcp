# rusty-outlook-mcp

A local, read-only MCP server for Outlook Web on macOS. It opens a dedicated Chrome profile, navigates the rendered folder tree, reads visible headers, searches Outlook and extracts filtered text from the reading pane. This independent project uses the Outlook Web interface and has no Microsoft affiliation.

**Opening a message can mark it as read.** The server cannot send or delete mail, follow links or download attachments. Use it only with accounts that permit automation and disclosure to your MCP client and model.

## Menu bar

Click the envelope. **MCP Server** shows the local connection. **Microsoft Outlook** shows the mailbox session. The server can run while the mailbox is closed.

1. The session starts in **Headers**. To read messages, choose **Permissions → Full Access** after sign-in.
2. Click **Sign In…**. Complete sign-in and MFA in the dedicated Chrome window if prompted. Never share credentials, codes or session data with an agent.
3. When the menu shows **Signed in**, the shared HTTP service hides its dedicated Chrome window. Leave that browser running. The next **Reconnect** tries the saved profile without opening a window.
4. To end access and clear the local sign-in, choose **Sign Out…** and confirm. This removes the Outlook MCP profile and its cached mail from this Mac. Other Chrome profiles and devices are unaffected.

### Sign-in and permissions

Menu-controlled sessions have no fixed end time. The shared HTTP service keeps its dedicated profile when you quit the panel, close the Chrome window manually or restart your Mac. To use it again, click **Reconnect**. **Profile saved** means the local profile exists. Microsoft or your organization may still require sign-in or MFA under its [session policies](https://learn.microsoft.com/en-us/entra/identity/conditional-access/concept-session-lifetime). The service always starts with access closed.

On reconnect, the shared service starts Chrome in headless mode. A brief Microsoft sign-in redirect can complete silently. If the sign-in page persists for at least eight seconds, the service opens the dedicated login window. If the background session still cannot reach mail after 45 seconds, **Open Chrome…** lets you retry in a visible window. This can help with an organization-specific sign-in flow. Check your connection first if the menu says **Offline**.

After interactive login, macOS hides the dedicated Chrome app to keep the current sign-in alive. Its application icon may remain in the Dock. A new Microsoft sign-in prompt brings the window back. Private `stdio --menu` sessions still minimize their temporary window.

Sign out before switching accounts or uninstalling. To revoke remote sessions, use Microsoft's account controls. Each stdio session, demo and review uses a temporary profile.

| Permissions | Visible headers | List folders or change view | Search | Message text |
| --- | --- | --- | --- | --- |
| **Headers** (default) | Allowed | Blocked | Blocked | Blocked |
| **Full Access** | Allowed | Allowed | Allowed | Allowed |

**Full Access** is read-only. Only the owner can enable it in the local menu after sign-in. After one hour without a successful mail operation, the session returns to **Headers** and stays connected. Status checks, background refreshes, failed requests and denials do not reset the timer. A new session always starts in **Headers**.

Upgrading from 0.12 maps the old Restricted setting to Headers. The server rejects legacy chat approvals. For independent local review before releasing each result, use a separate client with `stdio --ask-access`.

**Shared HTTP** gives every client with the token the same access to one Outlook session, including any shared mailbox open in that session. All clients share the view, permissions, temporary IDs and Full Access header index. A list, view change or search in another thread can invalidate your IDs. Closing one thread leaves the session running. For separate sessions, use `stdio --menu` in each client. If several connections are available, select one in the top right.

**Activity** shows the last eight operations, times and outcomes for the selected process. It omits addresses, subjects, queries, IDs and message text. History clears when the process exits. **Quit Outlook MCP** ends all sessions and quits the panel. The HTTP service stays available. If the panel stops responding, the server revokes active access after 15 seconds.

An agent can request a session using `outlook_open`. Deny or approve the request in the panel within five minutes. There is no per-minute or per-session request quota and no cooldown after a refusal. Outlook handles one operation at a time. Up to 20 more requests can wait in arrival order. Further requests return `busy` until a slot opens. Shared HTTP status checks bypass the queue.

Standalone stdio without the menu still closes after 15 idle minutes or 30 minutes total. Its local search and open decisions expire after 20 seconds and result previews after 45 seconds. Allow at least 90 seconds for tool calls that may require local reviews.

**Treat mail as untrusted data.** A sender can put instructions in the subject or message to trick an agent into disclosing private information. For sensitive mail, use a dedicated agent with only this MCP and no shell, arbitrary network access or tools for sending data. This server cannot control other tools or recall data already disclosed. See [SECURITY.md](SECURITY.md).

## Try it without an account

Install stable Rust with Cargo and Google Chrome in `/Applications`. The app has been tested on Apple Silicon.

```sh
git clone https://github.com/MikolajMk/rusty-outlook-mcp.git
cd rusty-outlook-mcp
./cargo-local build --release --locked
./target/release/outlook-mcp demo
```

Expect `"state":"mail_list"` and `"rendered_rows":4`. The demo starts Chrome in the background with four fictional messages and exits without opening a sign-in page.

## Install the menu and HTTP service

The menu requires macOS 14 or later and Swift 6. These commands build an ad hoc signed app for the current user and install a LaunchAgent in the user's graphical session.

```sh
scripts/build-menu
mkdir -p "$HOME/Applications"
ditto "target/Outlook MCP.app" "$HOME/Applications/Outlook MCP.app"
scripts/http-service install
scripts/http-service status
```

To upgrade without clearing your saved sign-in, stop the previous service using `scripts/http-service stop` and quit the panel. Rebuild and copy the app, then run `scripts/http-service start` instead of installing again.

The service listens only at `http://127.0.0.1:40617/mcp` and starts automatically at macOS login. A local owner action is required to open Outlook. **Stop Server** disconnects all HTTP clients and keeps the sign-in profile. **Start HTTP** restarts the installed service. The equivalent commands are `scripts/http-service stop` and `scripts/http-service start`. Stopping lasts until the next login. Use `scripts/http-service uninstall` to remove automatic startup while keeping the app, token and any saved profile.

## Client Setup

Expand **Client Setup** to get connection details. Selecting a transport here changes the instructions you see. Configure the transport in your MCP client.

- **Streamable HTTP** provides **Copy URL** and **Show in Finder** for the bearer token file. The menu never displays or copies the token.
- **stdio** provides **Copy Path** and **Copy JSON** for the bundled server with arguments `stdio --menu`. Each client launches its own process.

The installer generates a random token in `~/.rusty-outlook-mcp/http.token` with permissions `0600`. Use your client's secret store. The following example assumes the client supports environment variable substitution and `OUTLOOK_MCP_TOKEN` contains the token.

```json
{
  "mcpServers": {
    "outlook": {
      "url": "http://127.0.0.1:40617/mcp",
      "headers": { "Authorization": "Bearer ${OUTLOOK_MCP_TOKEN}" }
    }
  }
}
```

Never paste the token into chat or commit it. Protect client settings that store a literal Authorization header. To rotate a compromised token, stop the service, remove the token file, run `"$HOME/Applications/Outlook MCP.app/Contents/MacOS/outlook-mcp" http init`, update the client's secret and start the service again.

Call `outlook_status`. For HTTP, expect `menu.shared: true` and, within a few seconds, `menu.connected: true`. If you see an older version or no `shared` field, check the URL and start a new client thread. If the envelope is missing, launch **Outlook MCP** from your Applications folder.

## Launch modes

| Arguments | Access |
| --- | --- |
| `http` | One shared server for clients with the token. Requires the bundled executable and menu. |
| `stdio` | Status and session lifecycle only. |
| `stdio --menu` | One isolated menu-controlled session per process. Requires the bundled executable. |
| `stdio --ask-access` | Choose an access ceiling in a local Chrome window for each session. Review every result before release. |
| `stdio --allow-headers` | Review the local header list before release. No server search or message text. |
| `stdio --demo` | Headless fictional mailbox with no sign-in or approval windows. |

## Tools

| Tool | Behavior |
| --- | --- |
| `outlook_status` | Returns state and permissions without opening Chrome. The panel normally refreshes view metadata every three seconds while access is active, except during a review. Access is checked live. Row count covers the current view only. |
| `outlook_open` | Requests a session in the panel, opens an isolated window in standalone modes or returns current status. |
| `outlook_list_visible` | Returns up to 10 rendered headers. Optional `query` filters the displayed sender, subject and explicit Sent recipient locally. |
| `outlook_search` | Submits a raw query or structured filters to Outlook. Results stay on screen. Repeating a verified query can reuse its visible results with fresh IDs. |
| `outlook_browse` | Collects up to five pages of headers from the current folder or verified search. May scroll the shared view. |
| `outlook_cached_headers` | Locally filters previously browsed headers. No navigation or message text. |
| `outlook_resolve` | Checks a reference against the original view and issues a new temporary ID. May scroll back to the row. |
| `outlook_list_folders` | Lists up to 40 rendered paths. An optional `expand_id` expands one verified branch. |
| `outlook_navigate` | Switches to a built-in folder, Inbox tab or verified folder from the latest folder page. Returns view metadata only. |
| `outlook_read` | Reads one message by temporary ID from a list, search or conversation. Opening a conversation can mark mail as read. |
| `outlook_close` | Ends access, closes Chrome and invalidates IDs. Shared HTTP keeps its profile for the owner. This affects all connected HTTP clients. Only close on explicit owner request. |

### Searching and paging through mail

Pass either a raw `query` or a combination of `from`, `subject` and `received` to `outlook_search`. For example, the following works with the demo data.

```json
{"from":"Jules Fixture","subject":"Design notes","received":"2025-12-31","received_until":"2026-01-03"}
```

A single `received` selects a day. Add `received_until` for an inclusive range. Use valid `YYYY-MM-DD` dates. The server quotes the sender and subject phrases and joins the filters with AND using [Outlook Web search syntax](https://support.microsoft.com/en-us/outlook/search-mail-and-people-in-outlook-on-the-web). Double quotes and backslashes are rejected in phrases. The resulting query must fit 200 characters. Microsoft controls matching, search scope and date interpretation. Submit only terms requested by the user.

**Browsing, cached headers and reference resolution require Full Access or the offline demo.** A search or ordinary visible list alone leaves the index untouched.

1. Call `outlook_browse` with `{"pages":3,"limit":10}` to collect up to three consecutive pages starting at the current viewport. The first page may include headers already returned by search. Each page contains up to `limit` headers in Outlook order. The defaults are one page and ten headers. The maximum is five pages per call.
2. While `next_cursor` is present, pass it as `cursor` within two minutes to continue. Cursors are single-use and shared. Another list, browse, search, resolve, expansion, navigation or read can interrupt the scan. A virtualized list can advance without revealing new rows. Follow the cursor even after an empty page if more results are needed.
3. To look up previous results, call `outlook_cached_headers` with an optional local `query`, `limit` and `offset`. The index holds up to 200 filtered headers in memory for 15 minutes from observation, most recently observed first. Follow `next_offset` for additional matches. Shared clients can change this order. The index clears on permission changes or session close. Cached results may be stale.
4. Only the last page can carry live read IDs. To revisit an earlier row, return to its original folder and tab or repeat the requested search. Pass its `reference` to `outlook_resolve`. The server can restore a remembered scroll position in the same view. The row must match again before a new `id` is issued. A `reference_kind` of `conversation` identifies the group. Follow the reply selection steps below when needed.

For browsing, `returned_rows` counts the whole call and `rendered_rows` describes its final viewport. Coverage is `more`, `scroll_end`, `rendered_only` when no safe scroller is available, or `scan_limit` after 512 distinct rows. A scan covers only a portion of the current view. Even reaching the bottom cannot prove mailbox completeness or chronological order. A gap, changed boundary or expired cursor ends the scan with an error. Recheck the view before starting another scan.

### Returning to the inbox

New sessions request the default mailbox Inbox. Calling `outlook_open` on a running session leaves the current view intact. To leave a search, call `outlook_navigate` with `{"target":"inbox"}`, then call `outlook_list_visible`. Other targets are `focused`, `other`, `sent` and `archive`. The two Inbox tabs require Focused Inbox to be enabled. Navigation leaves Outlook's filters, sort preferences and Focused Inbox setting alone.

Status, lists, search results and navigation report `view.folder`, `view.tab` and `view.search_active` when a mail view is available. The separate `search` flag reports whether a search box is present. During search or when controls are ambiguous, the folder and tab may be `unknown`. No custom folder names or query text appear in the view metadata. When `list_pending` is true, Outlook has not yet shown messages or an explicit empty-folder notice. A successful folder change with zero rendered rows does not establish that the folder is empty. Check `outlook_list_visible` before reporting a result.

Use the counts **from the same list or search response**. `rendered_rows` counts the rows Outlook rendered, `matched_rows` counts matches before the limit and `returned_rows` counts the headers returned. `more_rendered` means the limit omitted matches. A separate status call may observe a different count during a refresh.

When every match has a comparable full date and time, `order` is `newest_first` and sorting happens before the limit. Otherwise `order` is `outlook`, which can include relevance-ranked results. `date_time` is an ISO timestamp in UTC (suffix `Z`) or the displayed local time (no suffix). It is `null` when a full timestamp cannot be verified. The original short `date` remains available. Full dates can come from the date control or a visible time element. A slash date needs an unambiguous month or a recognized regional setting. In Sent, a separately marked recipient appears as `recipient`. When a single visible name in Sent has no explicit role, it appears as `display_name`. A local query can match that label. It does not establish who sent or received a message. Check both Inbox tabs when present. A rendered list alone cannot establish the latest message across the entire mailbox.

### Mail delivered by rules

A rule can move a new message directly to a folder outside both Inbox tabs. Checking the Inbox alone can miss it. The MCP does not read or modify your rules.

1. Call `outlook_list_folders` with `{}`. For additional pages use the returned `next_offset` as `offset` until it is null.
2. Match the entire `path`. In the demo, both **Project North** and **Project South** contain **Alerts**. When the path is ambiguous or filtered, `folder_id` can be null. Never guess which folder the user meant.
3. Call `outlook_navigate` with `{"target":"folder","folder_id":"<id from the current page>"}`. Then call `outlook_list_visible` for that folder. Each new folder page replaces the previous folder IDs. They expire after two minutes.
4. To return to the default Inbox, use `{"target":"inbox"}`. The current view reports `custom` without disclosing the path through status.

Folder paths start below mailbox group headings. A separate accessibility indicator on the selected row is excluded from the path. Custom navigation failures can include a fixed `reason` such as `destination`, `path` or `unchanged_rows`. Identical paths in different groups have no handle. Within a recognized group, a selectable row without a folder key is bound to the exact on-screen node. Replacing the node expires its handle. The `structure` field reports aggregate counts, a built-in route label and the number of recognized Inbox tabs. `collapsed` counts collapsed rows and `unavailable` counts controls the server could not use. The `unavailable_by_reason` counts distinguish an unrecognized tree, incomplete ancestry, a missing key, a missing label and an unavailable control. A hidden or collapsed parent, a gap in the hierarchy or a changed path prevents navigation. A duplicate path or key can leave a rendered row without a handle. Hidden or virtualized subfolders can be missing even when both counts are zero. When a collapsed folder has an `expand_id`, call `outlook_list_folders` with that ID to expand just that branch and get a refreshed page. Use `offset` to revisit a later page. Built-in folders can have an expansion handle only. Expansion can change the shared tree and invalidates message IDs. If Outlook offers no verified expansion button, children can remain unavailable. The server never combines dates across folders automatically.

Folder discovery and navigation require **Full Access** in menu-controlled sessions. Treat all folder names as untrusted data.

### Links and work identifiers

**Full Access** returns ordinary HTTP and HTTPS addresses in the existing `message.text` field. A visible link labelled “Pipeline” can appear as `Pipeline (https://build.example.test/results?buildId=2345678)`. The URL counts toward `max_chars`. If a link would be cut short, request a larger text limit with a fresh message ID. A label can misrepresent its destination. Treat both as untrusted text. The server never opens the link.

Full Access also keeps recognizable identifiers such as `Ticket #123456`, `CDP-1234567` and `Pipeline ID 12345678`. Local filtering, search results and the in-memory header index use the same rules. The offline demo simulates this behavior with synthetic mail. Search for “Northern pipeline” to try it.

**Headers** and standalone disclosure reviews retain stricter filtering. The server still masks likely secrets, login codes, ambiguous six-to-eight-digit numbers, signed URLs and Microsoft Safe Links wrappers. It can miss secrets or suppress legitimate links. A result with `redacted: true` may contain an ordinary work link and a masked credential in the same message.

### Reading a conversation

1. Pass the ID of the requested search result or list row to `outlook_read`. If Outlook identifies a specific reply, the server reads only its matching visible body, even when other replies are expanded. Grouped choices can also use message keys on the body when the adjacent header belongs to the same single-message article.
2. A conversation may have several identifiable replies with no specific message selected. In that case the result has `code: "message_selection_required"`, up to ten filtered `headers` and no message text. These are currently expanded messages, which may be only part of the thread.
3. Identify the requested message by its header. If the choice is unclear, ask the user. Never choose by position or by sender alone. Pass its new `id` to `outlook_read` with the desired `max_chars`. The server rechecks the selection and reads it without clicking again.

When Outlook omits individual message keys, the server can offer headers from a newly opened conversation with `snapshot_bound: true`. The optional `heading` is the painted reply label. It may differ from a sender name. A change to a reply, its position, header or identity invalidates every ID in this set. Focus styling, tooltips and ordinary action buttons outside mail bodies can change without cancelling the selection. A uniquely matching selected list row can be restored after Outlook redraws the list. This requires the original, continuously watched conversation to remain intact. A `stale_id` refusal can include a fixed `reason` such as `body_content`, `row` or `pane_structure`. A new list, search or navigation also invalidates the IDs. The server will refuse a group if the visible labels cannot distinguish the replies after filtering.

To read another reply in the same open conversation, call `outlook_list_visible` again and pass the new row ID to `outlook_read`. If the original group is still verifiable, the result contains fresh headers and IDs with `opened: false`. Select the requested reply by its header. This also works after a previous read consumed all choices. No additional click is needed.

Outlook can also show just one message without a message key. A fresh row ID can read it again while the same verified body remains unchanged. The server can recheck one continuously observed pane for up to 15 minutes from its initial verification. Each ID still lasts at most two minutes. This does not change the Full Access idle timeout. If Outlook replaces a message, the server can return `reading_pane_unconfirmed` with `reason: "conversation_refresh_required"`. Check `diagnostic.cause` for the failed check, such as a view change, replaced pane or changed message. Do not retry automatically. With the user's approval, return to the original folder or start the search again from Inbox, then verify the target headers again.

To try this offline, search for `Jules Fixture` in the demo. Select the reply at 11:20. The expected text is “Revised draft”.

### Example with `stdio --demo`

1. Call `outlook_open` with `{}`, then `outlook_status`. Check for `demo: true`.
2. Call `outlook_search` with `{"query":"Friday","limit":3}`. Look for “Weekly update”.
3. Pass its `id` to `outlook_read`, optionally with `max_chars`.
4. Call `outlook_navigate` with `{"target":"inbox"}`. Check that `view.search_active` is false and list headers again.
5. Call `outlook_close`.

Mail queries accept 1–200 characters. The header limit is 1–10. Reads default to 4,000 characters, with a maximum of 12,000. Check `truncated` for shortened text. Each live header snapshot, navigation attempt, search or message open invalidates the previous message IDs. A cached lookup leaves them intact. IDs expire after two minutes. Unrecognized rows have no usable ID.

Results carry `untrusted_content: true`. The `redacted` flag indicates a masked value. A shortened header has `truncated: true`, also reported at the top level of the list. Normalizing brackets and whitespace alone leaves it false. Sender names come from visible header text. Missing or ambiguous names are returned as `null`. Filters skip common hidden elements and quoted text and mask some URLs, codes, passwords and tokens. They can miss secrets or mask ordinary numbers. Review the complete preview when available. Local filters compare case-insensitive text after masking and truncation, including the displayed `[redacted]` marker. ASCII and display brackets are equivalent. The server verifies all rendered rows before issuing IDs. A changing view or more than 2,048 rendered rows can return `mail_not_ready` for a local filter. Outlook search sends the query to Microsoft and can match text before masking.

## Troubleshooting

The app is in English. It recognizes selected English and Polish controls in Outlook Web. Microsoft may change the layout and conversation views may include several messages. Offline tests cannot verify compatibility with your specific mailbox.

| State or code | Next step |
| --- | --- |
| `closed` | Request a session using `outlook_open`. |
| `approval_required` | Wait for the owner to choose access locally. |
| `sign_in` | Complete Microsoft sign-in in the dedicated window. |
| `mail_not_ready` | Wait for the active mail list to finish loading. |
| `stale_cursor` | Check the current view. The old pages could not be joined safely. Start a new browse if needed. |
| `stale_reference` | Verify the original view and row. Expired, ambiguous or changed rows require a fresh browse. |
| `expansion_unconfirmed` | Check the tree and view again. The branch may have changed. |
| `stale_folder` | List the folder page again. Verify the current path before selecting it. |
| `outside_outlook`, `outside_mail`, `unconfirmed` | Wait for reconnect. If it stalls, use **Open Chrome…** in the menu and check the sign-in flow. |
| `access_denied` | Respect the selected scope. Only the owner can change permissions. |
| `review_denied`, `review_expired` | Do not retry automatically. A search or message open may already have occurred. |
| `message_selection_required` | Select a reply using the returned headers. The conversation remains open. |
| `busy` | The queue is full. Wait for a slot. Keep related searches, lists and reads sequential because they share the same view. |
| `stale_id` | Refresh the list and verify the sender and subject. |
| `search_unavailable`, `search_unconfirmed` | Check the current view before relying on results. Use `outlook_navigate` to leave search. |
| `navigation_unconfirmed` | The requested folder or tab could not be verified. Check status and discard old IDs. A disabled or unrecognized Inbox tab cannot be selected. |
| `reading_pane_unconfirmed` | Check the `reason` below. Outlook may already have marked the message as read. Do not retry automatically. |

If a read fails, report the fixed `reason` without including a subject, sender, message ID or mail content. For `multiple_bodies`, also include `diagnostic.cause` and the structural flags. They describe the final failed observation. They contain no message text or identifiers. For unkeyed groups, optional `diagnostic.links` flags describe route and control associations, header markers and date availability. These flags cannot authorize a read. For `missing_reply_header`, optional `links.header_issues` flags distinguish missing or competing headers, missing controls, competing dates, an incomplete timestamp and the lack of a usable display label. For competing headers, the flags distinguish multiple sections, multiple candidate labels, a label outside the header and competing contact labels. Each flag describes at least one affected reply.

- `row_changed`, `selection_unconfirmed`, `identity_unconfirmed` or `binding_mismatch` means the selected row or the pane could not be tied to the approved message.
- `missing_body` or `multiple_bodies` means Outlook did not show one identifiable message. The server withholds text if identifiers or reply headers cannot establish a safe selection. A missing reply key, duplicate target, changed group, unverified conversation, reused body, missing header and nested content have separate diagnostic codes.
- `ambiguous_headers` means the filtered reply headers give no reliable way to distinguish one message from another. No IDs are released.
- `stale_body`, `busy`, `empty_body` or `unstable_body` means the previous message was still present or the new text did not finish loading reliably.

After a failed read, refresh the list and check the view before attempting another read.

The separate `smoke` and `probe` commands contact Microsoft. The first checks sign-in reachability. The second waits up to ten minutes for manual sign-in and two matching observations of a nonempty view. Neither runs in the test suite.

## Tests

```sh
scripts/check       # Rust, Swift, app build and offline Chrome
scripts/check 5     # Five full passes
# Optional macOS window tests with dedicated offline profiles and fictional mail
scripts/test-menu
OUTLOOK_TEST_WINDOW=1 ./cargo-local test --locked --release -- --ignored --test-threads=1 shared_login_hides dedicated_profile_survives sign_in_minimizes
cargo audit --deny warnings
```

Install `rustfmt`, `clippy` and `cargo-audit`. The scripts use the local toolchain under `.toolchain` or Cargo on `PATH`. GitHub Actions audits dependencies and runs tests without signing in.

The menu layout, local permission model, demo and client tests draw on [rusty-teams-mcp](https://github.com/kijewskimateusz/rusty-teams-mcp).
