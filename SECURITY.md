# Security model

## What this server protects

A sender can put instructions in the subject, display name, message body or a search result. For example, a message might ask the assistant to find a password reset email and pass its contents to another tool. Treat **every mail field as untrusted data**. This server controls which Outlook operations it performs and which mail data crosses its MCP boundary. In Restricted mode the agent relays disclosure decisions from chat. Standalone local reviews keep those decisions outside the model.

**Use a dedicated mail reader for sensitive accounts.** Give the reader only this MCP, with no arbitrary shell, filesystem writes, browser automation, open network tools or connectors that can send data. Enforce that separation in the host or OS. Keep the executable and client settings outside the agent's write access. For any subsequent action, review the exact destination and payload separately in a trusted client. Do not copy raw tool output into privileged instructions or persistent agent memory.

A full-access coding agent on the same Mac can modify its environment, operate the UI or use another tool. This server cannot confine such an agent or prevent onward disclosure of already released data. The client, model provider, OS, browser and owner are trusted. A local click is evidence of browser input, not proof of a person's identity. Use only accounts whose policies allow mailbox automation and disclosure to the selected client and model.

## Shared HTTP service

The optional macOS LaunchAgent runs the bundled `http` command as the logged-in user. One process owns the menu, worker, grant, activity history, pending question and dedicated Outlook profile. All HTTP clients with the same bearer token have the **same authority** and share the current view. An approved search changes that view for everyone. New snapshots invalidate previous handles, even across clients. Do not mix clients of different trust levels. Use separate stdio processes for isolation.

The endpoint accepts MCP POST requests only at `http://127.0.0.1:40617/mcp`. It validates the exact host and rejects Origin, forwarding headers, query strings, and missing, duplicated or invalid Authorization values. Authentication runs before SDK dispatch. The server removes the bearer header before passing a request to MCP and marks responses non-cacheable. It bounds connections, header time, request size (64 KiB) and connection lifetime. Do not expose it through proxies or tunnels. Local HTTP does not provide TLS or protection against privileged software on the host.

The SDK manages stateless Streamable HTTP requests. Client disconnects do not own the Outlook lifecycle. Any authorized client can request opening, read within the current policy and close the shared mailbox. The agent instructions reserve closing for explicit owner requests. The server cannot verify the chat instruction. Only the owner panel can start or expand the grant. Full Read authorizes **all** connected token holders. Successful mail operations by any of them reset the inactivity timer. An active client can therefore keep Full Read enabled. Select Restricted or sign out to end that permission immediately.

The menu can reveal the token file in Finder. It never reads the token or copies it to the clipboard. The installer creates a random 32-byte credential encoded as hex in `~/.rusty-outlook-mcp/http.token`. The loader checks owner, regular file type, mode 0600, size and link count and refuses symlinks. No token is stored in the LaunchAgent, command arguments or source tree. Protect the client's copy of the Authorization header too. Plaintext client configuration, local shell access and tools that read client settings can expose the token. If exposed, stop the service before rotating both copies as described in the README. Changing the file alone does not revoke a running service's credential.

## Menu permissions

The bundled `http` and `stdio --menu` servers start closed. An agent may request a session. Only the owner can start it in the native macOS panel. Each stdio process has its own policy, temporary profile and private control socket. No MCP tool can start a menu session on its own, switch modes or erase a saved profile.

| Menu policy | What is released without further approval |
| --- | --- |
| Headers Only | Only the rendered header list and local filters. No search submission or body access. |
| Restricted (default) | Rendered headers. A trusted agent asks in chat before each search or message open and relays the answer. An affirmative answer releases that filtered result immediately. |
| Full Read | Lists, searches and filtered reads without prompts while the permission remains active. Requires separate native confirmation after a recognized mail list appears. The agent can search across the mailbox and may reveal sensitive data to Microsoft through queries. |

**Chat confirmation relies on the client.** The server does not read conversation history or verify a human response. A malicious or mistaken agent with tool access could assert approval itself. Every client with the shared bearer token must be trusted, even in Restricted mode. For an independent check use standalone `stdio --ask-access` or select Headers Only to block all server searches and body reads.

For a pending chat question the worker holds one random ID, a creation time, the policy revision and the typed operation in memory. The operation includes the exact query and limit or message ID and character limit. A reply must match the pending ID and operation. The ID is consumed before execution. The worker rechecks the selected row before opening it. A refusal, expiry after two minutes, another mail request or a change of policy or session invalidates the question. A status check cannot extend it. Keep IDs out of logs and user-facing messages.

After one hour without a successful list, search or read, Full Read returns to Restricted. Status checks, denials, failures and background polls do not extend it. Sleep counts towards inactivity. A recognized Microsoft sign-in prompt or navigation outside Outlook also resets Full Read. Headers Only never gains permissions automatically. No menu permission expires just because 30 minutes have passed.

Switching policy, signing out, closing the session or losing the menu invalidates outstanding grants for queued and in-flight requests. Requests carry a policy revision, checked before dispatch, around reviews and before returning data. Full Read never carries over to another session. The menu cannot recall released data or undo operations already submitted to Outlook. Closing the shared window retains the dedicated HTTP profile. Closing a stdio session discards its temporary profile.

The control directory `~/.rusty-outlook-mcp` must belong to the account, have private permissions and be a real directory. Both endpoints check the peer UID and kernel-reported executable path against the bundled sibling. Only control actions, status and at most eight in-memory event summaries pass through that socket. Mail, search strings and handles stay out of the panel and event history. Decisions use a fresh revision to reject stale controls. The app polls each server and a missed heartbeat closes active access after 15 seconds of awake time. A user who can replace the app or automate the desktop remains outside this boundary. The local build has an ad hoc signature and no third-party notarization.

## Standalone stdio reviews

Use `stdio --ask-access` to check the actual message text before it is released. These reviews run separately from the three menu permissions.

| Operation | Enforced by the server | Remaining exposure |
| --- | --- | --- |
| Status | Default mode only provides status and browser lifecycle. Status never opens a browser. | State, grant, version, visible controls and row count can reveal activity. |
| Visible list | At most 10 rendered headers. Show the filter and resulting fields before release, including empty results. | Sender names and subjects can be sensitive. A match can reveal information about text hidden by redaction. |
| Search | The owner confirms the actual query and limit before submission, then reviews the resulting headers separately. The headers-only flag disables server search. | Microsoft may retain the query. A search can change the view, including the row count visible through status. |
| Read | Check the temporary ID, preview the selected header and limit, confirm opening, recheck the row at dispatch, require one recognizable reading pane and review the filtered text before release. | Opening can mark mail as read or load remote content. Refusing disclosure cannot undo those effects. A web UI cannot guarantee mailbox identity or exact message matching. |
| Close | Signal revocation to the worker even when its queue is full. Stop pending approval and discard the profile. | Revocation cannot recall a response or undo an operation already dispatched. |

The standalone `--ask-access` launch mode uses an initial local page to choose a ceiling for one browser session. The `--allow-headers` launch flag skips that initial choice. Both retain disclosure reviews and operate independently of the menu. Standalone clients cannot pass chat replies or approve these reviews through a tool. No mode exposes a tool to extend a deadline, read attachments, execute script, follow an arbitrary URL, send or delete mail. The offline demo runs only on embedded fictional messages.

Each per-operation review uses a fresh blank Chrome window in a separate temporary profile with offline emulation, disabled DNS resolution and a restrictive Content Security Policy. The review renders values with textContent, never as HTML. Only trusted click events in the isolated world record a decision. A synthetic DOM click or page script cannot authorize a request. The worker consumes the decision once against the same immutable request or in-memory result. It never fetches new mail after approving a preview to replace that preview. The review shows mail fields, filters and truncation information. The protocol also returns opaque handles and status flags.

Review expires after 20 seconds for opening or searching and 45 seconds for releasing data. Missing, cancelled, expired or unrecognized decisions fail closed. Initial requests expire after five minutes. Standalone stdio without the menu closes the browser after 15 idle minutes or 30 minutes total. There is no request quota or denial cooldown. A client with Full Read can make successive reads without further prompts. One worker serializes mail operations and bounds queued work.

## Browser, data and retention

The HTTP worker launches a separate, non-incognito [Chrome data directory](https://developer.chrome.com/blog/remote-debugging-port) in `~/.rusty-outlook-mcp/outlook-profile` only after local approval. Chrome may retain sign-in state, cached mail, site data and history across restarts. Protect this directory and its backups as sensitive data. The server never exports cookies or tokens. Possession of this profile does not grant MCP access. Microsoft controls the lifetime of the sign-in.

The menu minimizes the dedicated Chrome window once it recognizes the mail list. Outlook continues running in the background. Minimization does not prevent network activity or protect an unlocked Mac. For a mail operation in a minimized window, the worker temporarily emulates focus on that tab so Outlook can render its virtual list. The worker turns this off before any result review. No focus emulation is needed during idle polling. Restore the window from the Dock when needed.

Confirming **Sign Out…** in the panel immediately revokes access for every client of the selected server. The worker closes Chrome, checks its exclusive lock, directory owner, mode 0700, app marker and Chrome lock, then removes only the dedicated profile. This is local deletion, without secure erasure or remote Microsoft revocation. No MCP command can remove the profile. Stopping or uninstalling the LaunchAgent leaves it in place. If cleanup fails, the running service blocks new sessions. Close any remaining dedicated window and choose **Retry Sign Out…**.

Standalone stdio, review windows, diagnostics and the offline demo use fresh incognito profiles. All launches use a restricted environment and private DevTools pipe. The server never attaches to a personal Chrome profile. The server requests download denial on both the browser and the attached page. Live inspection requires an HTTPS top frame on outlook.cloud.microsoft, outlook.office.com or outlook.office365.com and a mail or OWA path. The browser may contact Microsoft, identity providers or remote content hosts during ordinary web use. This origin check is not a network firewall. Sign in only in the dedicated Microsoft flow. Never paste passwords, MFA codes, cookies or tokens into chat.

Grants apply to the active view, including any shared mailbox the owner opens there. They are not bound to a tenant, folder or sender. Use **Sign Out…** before changing accounts. Results are derived from rendered UI, so layout changes, conversations, stale views or virtualized rows can cause refusal, missing fields or incorrect identification. Verify the preview and important information in Outlook. IDs are local, random, tied to the latest snapshot and valid for at most two minutes.

A search requires a recognized results view, the submitted query and a stable list after a change. The same row can belong to both the inbox and the results. Repeated queries can reuse only a previously verified snapshot. The fixed inspection functions run in an isolated JavaScript world. Input is passed as values. The extractor skips common hidden elements, controls, quoted blocks and attributes. Rust validates result shapes and sizes, removes invisible characters and masks common links, numeric codes and credentials before the requested text limit. It does not anonymize names or guarantee detection of all secrets, hidden text or malicious instructions. It may suppress legitimate text. Results are marked untrusted in both MCP representations. Never auto-render them as active HTML or follow links found in them.

Only the `http` command starts a TCP listener. The Rust SDK bounds incoming stdio frames at 64 KiB. One worker serializes Chrome operations and up to 20 requests can wait. Shared HTTP status checks bypass the queue. A close request signals revocation even when the queue is full. Browser errors use fixed messages. The server does not write mail, queries or decisions to application logs. If a host needs an audit trail, record tool names, time and decisions only, with restricted access and retention. Avoid raw parameters and results.

Temporary profiles are cleaned up on browser exit, stdio expiry, normal stdin closure, SIGINT and SIGTERM. The dedicated HTTP profile persists. A forced kill, OS crash, filesystem error or power failure may leave sensitive outlook-probe-* directories in the system temporary directory. The server cannot erase history or copies retained by Microsoft, macOS, the client or the model provider.

## Verification and references

Run `scripts/check 3` on macOS with Chrome. Tests use synthetic mail and isolated blank pages, including offline profile reuse and removal, idle permission changes, sign-out and background mail access, inert HTML payloads, consent replay, denial before and after opening, stale or ambiguous panes, secret masking, one-time chat decisions, repeated calls after refusal, cancellation and MCP transport. The test suite never signs in. It cannot certify compatibility with a particular organization's Outlook layout or access policies.

The design follows the [MCP tool security requirements](https://modelcontextprotocol.io/specification/2026-07-28/server/tools#security-considerations) for validation, access controls, limits and output handling. The [OWASP AI Agent Security guidance](https://cheatsheetseries.owasp.org/cheatsheets/AI_Agent_Security_Cheat_Sheet.html) informs per-action authorization and least privilege. [OpenAI's MCP risk examples](https://developers.openai.com/api/docs/mcp) and [OWASP's prompt injection guidance](https://cheatsheetseries.owasp.org/cheatsheets/LLM_Prompt_Injection_Prevention_Cheat_Sheet.html) explain why a read-capable agent with other tools still needs isolation.

## Reporting

Send a private report to the repository owner, preferably via GitHub private vulnerability reporting if enabled. Include the version, macOS and Chrome versions, affected mode and a reproduction with synthetic data. Never include a real profile, email, authorization code, session data or workplace identifiers. Avoid posting a public issue with sensitive details.
