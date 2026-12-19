# rusty-outlook-mcp

A local, read-only MCP server for Outlook Web on macOS. It opens a dedicated Chrome profile, reads visible headers, searches Outlook and extracts filtered text from the reading pane. This independent project uses the Outlook Web interface and has no Microsoft affiliation.

**Opening a message can mark it as read.** The server cannot send or delete mail, follow links or download attachments. Use it only with accounts that permit automation and disclosure to your MCP client and model.

## Menu bar

Click the envelope. **MCP Server** shows the local connection. **Microsoft Outlook** shows the mailbox session. The server can run while the mailbox is closed.

1. Choose **Permissions**. The default is **Restricted**.
2. Select **Open Outlook…** on first use or **Allow Access…** if a profile exists. Sign in directly in the dedicated Microsoft window when prompted. Complete MFA there. Never share credentials, codes or session data with an agent.
3. Use **Pause** to suspend access and **Resume** to restore it. **Close Window** ends shared agent access and keeps the local Chrome profile. In isolated stdio mode, **End Session** removes the temporary profile.

### Sign-in and agent access

Shared HTTP keeps Microsoft sign-in separate from permission to read mail. The **Access** timer pauses the agent after 15 minutes without a successful data operation or 30 minutes from the grant, whichever comes first. Outlook stays open. After **Access expired**, choose **Resume** to grant access again in the same window. The agent cannot resume itself. Full Read resets to Restricted and old message IDs no longer work.

Chrome can reuse the dedicated profile after you close the window, restart the service or restart your Mac. **Profile saved** means a local directory exists. Microsoft or your organization may still require sign-in or MFA under its [session policies](https://learn.microsoft.com/en-us/entra/identity/conditional-access/concept-session-lifetime). The service starts with agent access closed and never opens Chrome on startup.

To remove the local sign-in and cached data, choose **Close Window**, then **Forget Sign-In…** and confirm. Do this before switching accounts or uninstalling. This affects only the Outlook MCP profile on this Mac. To revoke Microsoft sessions, use Microsoft's account controls. Each stdio session, demo and review continues to use a temporary profile.

| Permissions | Visible headers | Search | Message text |
| --- | --- | --- | --- |
| Headers Only | Allowed | Blocked | Blocked |
| **Restricted** | Allowed | Approve each query | Approve each message |
| Full Read | Allowed | Allowed | Allowed |

In Restricted mode, check the sender, subject, date and text limit before choosing **Open and share once**. The agent immediately receives the filtered result. To inspect each result before releasing it, run a separate client with `stdio --ask-access`.

**Full Read** requires confirmation in an open session. It lasts until you change permissions, pause or end the session, or the session expires. Pausing reverts Full Read to Restricted. Resuming requires a local click. An ordinary pause keeps the existing access deadline. Resuming after expiry starts a fresh grant.

**Shared HTTP** gives every client with the token the same access to one Outlook window, including any shared mailbox open in that window. All clients share the view, permissions, limits, and temporary IDs. A list or search in another thread can invalidate your IDs. Closing one thread leaves the session running. For separate sessions, use `stdio --menu` in each client. If several connections are available, select one in the top right.

**Activity** shows the last eight operations, times and outcomes for the selected process. It omits addresses, subjects, queries, IDs and message text. History clears when the process exits. **Quit Outlook MCP** ends all sessions and quits the panel. The HTTP service stays available. If the panel stops responding, the server revokes active access after 15 seconds.

An agent can request a session using `outlook_open`. Deny or approve the request in the panel within five minutes. The 15-minute idle and 30-minute absolute limits close standalone stdio sessions and pause shared HTTP access. Status checks and errors do not extend access. Lists, searches and reads share a limit of six attempts per rolling minute and 30 per grant, except in the offline demo.

Search and open decisions expire after 20 seconds. Result previews expire after 45 seconds. Denial, closing a review or a timeout withholds the result and starts a 30-second cooldown. Allow at least 90 seconds for tool calls that may require reviews.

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

To upgrade, end the session, stop the previous service using `scripts/http-service stop` and quit the panel. Rebuild and copy the app, then run `scripts/http-service start` instead of installing again.

The service listens only at `http://127.0.0.1:40617/mcp` and starts automatically at macOS login. A local owner action is required to open Outlook. **Stop Server** is available when the shared session is closed. **Start HTTP** restarts the installed service. The equivalent commands are `scripts/http-service stop` and `scripts/http-service start`. Stopping lasts until the next login. Use `scripts/http-service uninstall` to remove automatic startup while keeping the app, token and any saved profile.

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
| `outlook_search` | Submits `query` to Microsoft and changes the Outlook view. |
| `outlook_read` | Opens an `id` from the last list or search. Requires one recognizable reading pane and can mark the message as read. |
| `outlook_close` | Ends access, closes Chrome and invalidates IDs. Shared HTTP keeps its profile for the owner. This affects all connected HTTP clients. Only close on explicit owner request. |

### Example with `stdio --demo`

1. Call `outlook_open` with `{}`, then `outlook_status`. Check for `demo: true`.
2. Call `outlook_search` with `{"query":"Friday","limit":3}`. Look for “Weekly update”.
3. Pass its `id` to `outlook_read`, optionally with `max_chars`.
4. Call `outlook_close`.

Queries accept 1–200 characters. The result limit is 1–10. Reads default to 4,000 characters, with a maximum of 12,000. Check `truncated` for shortened text. Each list, search or message open invalidates the previous IDs. IDs expire after two minutes. Unrecognized rows have no usable ID.

Results carry `untrusted_content: true`. The `redacted` flag indicates filtering or header truncation. Filters skip common hidden elements and quoted text and mask some URLs, codes, passwords and tokens. They can miss secrets or mask ordinary numbers. Review the complete preview when available. Local and server searches can match text before masking.

## Troubleshooting

The app is in English. It recognizes selected English and Polish controls in Outlook Web. Microsoft may change the layout and conversation views may include several messages. Offline tests cannot verify compatibility with your specific mailbox.

| State or code | Next step |
| --- | --- |
| `closed` | Request a session using `outlook_open`. |
| `approval_required` | Wait for the owner to choose access locally. |
| `sign_in`, `outside_outlook` | Check the sign-in window for an organization-specific redirect. |
| `outside_mail`, `unconfirmed`, `mail_not_ready` | Open a mail folder and wait for the list. |
| `access_denied`, `paused` | Respect the selected scope. Only the owner can change or resume access. |
| `review_denied`, `review_expired` | Do not retry automatically. A search or message open may already have occurred. |
| `rate_limited` | Stop making requests. The owner can open a new session if the session budget is exhausted. |
| `stale_id` | Refresh the list and verify the sender and subject. |
| `search_unavailable`, `search_unconfirmed` | Check Outlook manually and use `outlook_list_visible`. |
| `reading_pane_unconfirmed` | Check the reading pane. The message may already be marked as read. |

The separate `smoke` and `probe` commands contact Microsoft. The first checks sign-in reachability. The second waits up to ten minutes for manual sign-in and two matching observations of a nonempty view. Neither runs in the test suite.

## Tests

```sh
scripts/check       # Rust, Swift, app build and offline Chrome
scripts/check 5     # Five full passes
cargo audit --deny warnings
```

Install `rustfmt`, `clippy` and `cargo-audit`. The scripts use the local toolchain under `.toolchain` or Cargo on `PATH`. GitHub Actions audits dependencies and runs tests without signing in.

The menu layout, local permission model, demo and client tests draw on [rusty-teams-mcp](https://github.com/kijewskimateusz/rusty-teams-mcp).
