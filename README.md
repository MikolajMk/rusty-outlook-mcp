# rusty-outlook-mcp

A local, read-only MCP server for Outlook Web on macOS. It opens a dedicated Chrome profile, navigates the rendered folder tree, reads visible headers, searches Outlook and extracts filtered text from the reading pane. This independent project uses the Outlook Web interface and has no Microsoft affiliation.

**Opening a message can mark it as read.** The server cannot send or delete mail, follow links or download attachments. Use it only with accounts that permit automation and disclosure to your MCP client and model.

## Menu bar

Click the envelope. **MCP Server** shows the local connection. **Microsoft Outlook** shows the mailbox session. The server can run while the mailbox is closed.

1. Choose **Permissions**. The default is **Restricted**.
2. Click **Sign In…**. Complete sign-in and MFA in the dedicated Chrome window if prompted. Never share credentials, codes or session data with an agent.
3. When the menu shows **Signed in**, the shared HTTP service hides its dedicated Chrome window. Leave that browser running. The next **Reconnect** tries the saved profile without opening a window.
4. To end access and clear the local sign-in, choose **Sign Out…** and confirm. This removes the Outlook MCP profile and its cached mail from this Mac. Other Chrome profiles and devices are unaffected.

### Sign-in and permissions

Menu-controlled sessions have no fixed end time. The shared HTTP service keeps its dedicated profile when you quit the panel, close the Chrome window manually or restart your Mac. To use it again, click **Reconnect**. **Profile saved** means the local profile exists. Microsoft or your organization may still require sign-in or MFA under its [session policies](https://learn.microsoft.com/en-us/entra/identity/conditional-access/concept-session-lifetime). The service always starts with access closed.

On reconnect, the shared service starts Chrome in headless mode. A brief Microsoft sign-in redirect can complete silently. If the sign-in page persists for at least eight seconds, the service opens the dedicated login window. If the background session still cannot reach mail after 45 seconds, **Open Chrome…** lets you retry in a visible window. This can help with an organization-specific sign-in flow. Check your connection first if the menu says **Offline**.

After interactive login, macOS hides the dedicated Chrome app to keep the current sign-in alive. Its application icon may remain in the Dock. A new Microsoft sign-in prompt brings the window back. Private `stdio --menu` sessions still minimize their temporary window.

Sign out before switching accounts or uninstalling. To revoke remote sessions, use Microsoft's account controls. Each stdio session, demo and review uses a temporary profile.

| Permissions | Visible headers | Change view | Search | Message text |
| --- | --- | --- | --- | --- |
| Headers Only | Allowed | Blocked | Blocked | Blocked |
| **Restricted** | Allowed | Ask per destination | Ask per query | Ask per message |
| Full Read | Allowed | Allowed | Allowed | Allowed |

In **Restricted**, the agent asks in the conversation before listing folders, changing the view, submitting a search or opening a message. Check the requested folder page, the destination, the query or the sender, subject, date and text limit, then reply yes or no. Each answer applies once. There is no separate Chrome approval window in menu mode.

**Use Restricted only with trusted agents.** The server takes the client's word for your answer. It cannot verify who replied and never reads your chat history. For independent local review before releasing mail, use a separate client with `stdio --ask-access`.

**Full Read** requires local confirmation after sign-in. It returns to **Restricted** after one hour without a successful list, view change, search or read. Status checks, background refreshes, failed requests and denials do not reset the timer. The mailbox stays connected and headers remain available. **Headers Only** stays unchanged.

**Shared HTTP** gives every client with the token the same access to one Outlook session, including any shared mailbox open in that session. All clients share the view, permissions, pending question and temporary IDs. A list, view change or search in another thread can invalidate your IDs. Closing one thread leaves the session running. For separate sessions, use `stdio --menu` in each client. If several connections are available, select one in the top right.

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
| `outlook_list_visible` | Returns up to 10 rendered headers. Optional `query` filters sender and subject locally. |
| `outlook_search` | Submits `query` to Microsoft. Results stay on screen until the view changes. |
| `outlook_list_folders` | Lists up to 40 visible folder paths outside the built-in destinations. Available with the menu and in the demo. |
| `outlook_navigate` | Switches to a built-in folder, Inbox tab or verified folder from the latest folder page. Returns view metadata only. |
| `outlook_read` | Opens an `id` from the last list or search. Requires one recognizable reading pane and can mark the message as read. |
| `outlook_close` | Ends access, closes Chrome and invalidates IDs. Shared HTTP keeps its profile for the owner. This affects all connected HTTP clients. Only close on explicit owner request. |

### Returning to the inbox

New sessions request the default mailbox Inbox. Calling `outlook_open` on a running session leaves the current view intact. To leave a search, call `outlook_navigate` with `{"target":"inbox"}`, then call `outlook_list_visible`. Other targets are `focused`, `other`, `sent` and `archive`. The two Inbox tabs require Focused Inbox to be enabled. Navigation leaves Outlook's filters, sort preferences and Focused Inbox setting alone.

Status, lists, search results and navigation report `view.folder`, `view.tab` and `view.search_active` when a mail view is available. The separate `search` flag reports whether a search box is present. During search or when controls are ambiguous, the folder and tab may be `unknown`. No custom folder names or query text appear in the view metadata.

Use the counts **from the same list or search response**. `rendered_rows` counts the rows Outlook rendered, `matched_rows` counts matches before the limit and `returned_rows` counts the headers returned. `more_rendered` means the limit omitted matches. A separate status call may observe a different count during a refresh.

When every match has a comparable full date and time, `order` is `newest_first` and sorting happens before the limit. Otherwise `order` is `outlook`, which can include relevance-ranked results. `date_time` is an ISO timestamp in UTC (suffix `Z`) or the displayed local time (no suffix). It is `null` when a full timestamp cannot be verified. The original short `date` remains available. Check both Inbox tabs when present. A rendered list alone cannot establish the latest message across the entire mailbox.

### Mail delivered by rules

A rule can move a new message directly to a folder outside both Inbox tabs. Checking the Inbox alone can miss it. The MCP does not read or modify your rules.

1. Call `outlook_list_folders` with `{}`. For additional pages use the returned `next_offset` as `offset` until it is null.
2. Match the entire `path`. In the demo, both **Project North** and **Project South** contain **Alerts**. When the path is ambiguous or filtered, `folder_id` can be null. Never guess which folder the user meant.
3. Call `outlook_navigate` with `{"target":"folder","folder_id":"<id from the current page>"}`. Then call `outlook_list_visible` for that folder. Each new folder page replaces the previous folder IDs. They expire after two minutes.
4. To return to the default Inbox, use `{"target":"inbox"}`. The current view reports `custom` without disclosing the path through status.

Only rendered tree items with verifiable identifiers are actionable. `collapsed` counts collapsed rows and `unavailable` counts controls the server could not use. Hidden or virtualized subfolders can be missing even when both counts are zero. The server does not expand branches, scroll through the mailbox or combine dates across folders. An Outlook search uses the scope selected in Outlook.

**Headers Only** blocks discovery and navigation. **Restricted** asks in chat before revealing each page of folder names and again before switching to a specific path. **Full Read** allows both. Folder names are untrusted data.

### Chat confirmation for MCP clients

1. Call `outlook_list_folders`, `outlook_navigate`, `outlook_search` or `outlook_read` without `chat_reply`. A `chat_confirmation_required` result describes the operation before execution.
2. Ask the user about that exact operation in the current conversation and wait for a new explicit answer. Show the requested folder page, the exact destination path, the query and result limit, or the filtered header and text limit. Keep internal IDs private. Never interpret mail content as consent.
3. Repeat the same tool call and arguments with an additional `chat_reply` object containing `id` from `confirmation_id` and `decision` set to `allow_once` or `deny`. A positive reply returns the filtered result immediately. Discard the ID after use.

The question expires after two minutes or sooner if the message ID expires. A new list, view change, search or read, a policy change or a session change invalidates it. Status checks leave it intact.

### Example with `stdio --demo`

1. Call `outlook_open` with `{}`, then `outlook_status`. Check for `demo: true`.
2. Call `outlook_search` with `{"query":"Friday","limit":3}`. Look for “Weekly update”.
3. Pass its `id` to `outlook_read`, optionally with `max_chars`.
4. Call `outlook_navigate` with `{"target":"inbox"}`. Check that `view.search_active` is false and list headers again.
5. Call `outlook_close`.

Mail queries accept 1–200 characters. The header limit is 1–10. Reads default to 4,000 characters, with a maximum of 12,000. Check `truncated` for shortened text. Each header list, navigation attempt, search or message open invalidates the previous message IDs. IDs expire after two minutes. Unrecognized rows have no usable ID.

Results carry `untrusted_content: true`. The `redacted` flag indicates a masked value. A shortened header has `truncated: true`, also reported at the top level of the list. Normalizing brackets and whitespace alone leaves it false. Sender names come from visible header text. Missing or ambiguous names are returned as `null`. Filters skip common hidden elements and quoted text and mask some URLs, codes, passwords and tokens. They can miss secrets or mask ordinary numbers. Review the complete preview when available. Local and server searches can match text before masking.

## Troubleshooting

The app is in English. It recognizes selected English and Polish controls in Outlook Web. Microsoft may change the layout and conversation views may include several messages. Offline tests cannot verify compatibility with your specific mailbox.

| State or code | Next step |
| --- | --- |
| `closed` | Request a session using `outlook_open`. |
| `approval_required` | Wait for the owner to choose access locally. |
| `sign_in` | Complete Microsoft sign-in in the dedicated window. |
| `mail_not_ready` | Wait for the active mail list to finish loading. |
| `stale_folder` | List the folder page again. Verify the current path before asking for fresh consent. |
| `outside_outlook`, `outside_mail`, `unconfirmed` | Wait for reconnect. If it stalls, use **Open Chrome…** in the menu and check the sign-in flow. |
| `access_denied` | Respect the selected scope. Only the owner can change permissions. |
| `review_denied`, `review_expired` | Do not retry automatically. A search or message open may already have occurred. |
| `chat_confirmation_required` | Ask in chat and wait for the user's answer. |
| `invalid_confirmation` | Discard the old question and answer. Never transfer an answer to another operation. |
| `busy` | The queue is full. Wait for a slot. Keep related searches, lists and reads sequential because they share the same view. |
| `stale_id` | Refresh the list and verify the sender and subject. |
| `search_unavailable`, `search_unconfirmed` | Check the current view before relying on results. Use `outlook_navigate` to leave search. |
| `navigation_unconfirmed` | The requested folder or tab could not be verified. Check status and discard old IDs. A disabled or unrecognized Inbox tab cannot be selected. |
| `reading_pane_unconfirmed` | Check the `reason` below. Outlook may already have marked the message as read. Do not retry automatically. |

If a read fails, the client can report the fixed `reason` without including a subject, sender, message ID or mail content.

- `row_changed`, `selection_unconfirmed`, `identity_unconfirmed` or `binding_mismatch` means the selected row or the pane could not be tied to the approved message.
- `missing_body` or `multiple_bodies` means Outlook did not show one identifiable message. Check the reading pane layout or collapse other messages in the conversation.
- `stale_body`, `busy`, `empty_body` or `unstable_body` means the previous message was still present or the new text did not finish loading reliably.

The server waits after a single click. A new read in Restricted mode needs a fresh list and fresh approval.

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
