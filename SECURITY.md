# Security model

## What this server protects

A sender can put instructions in the subject, display name, message body or a search result. For example, a message might ask the assistant to find a password reset email and pass its contents to another tool. Treat **every mail field as untrusted data**. This server controls which Outlook operations it performs and which mail data crosses its stdio boundary. The owner makes disclosure decisions outside the model.

**Use a dedicated mail reader for sensitive accounts.** Give the reader only this MCP, with no arbitrary shell, filesystem writes, browser automation, open network tools or connectors that can send data. Enforce that separation in the host or OS. Keep the executable and client settings outside the agent's write access. For any subsequent action, review the exact destination and payload separately in a trusted client. Do not copy raw tool output into privileged instructions or persistent agent memory.

A full-access coding agent on the same Mac can modify its environment, operate the UI or use another tool. This server cannot confine such an agent or prevent onward disclosure of already released data. The client, model provider, OS, browser and owner are trusted. A local click is evidence of browser input, not proof of a person's identity. Use only accounts whose policies allow mailbox automation and disclosure to the selected client and model.

## Operation boundaries

| Operation | Enforced by the server | Remaining exposure |
| --- | --- | --- |
| Status | Default mode only provides status and browser lifecycle. Status never opens a browser. | State, grant, version, visible controls and row count can reveal activity. |
| Visible list | At most 10 rendered headers. Show the filter and resulting fields before release, including empty results. | Sender names and subjects can be sensitive. A match can reveal information about text hidden by redaction. |
| Search | The owner confirms the actual query and limit before submission, then reviews the resulting headers separately. The headers-only flag disables server search. | Microsoft may retain the query. A search can change the view, including the row count visible through status. |
| Read | Check the temporary ID, preview the selected header and limit, confirm opening, recheck the row at dispatch, require one recognizable reading pane and review the filtered text before release. | Opening can mark mail as read or load remote content. Refusing disclosure cannot undo those effects. A web UI cannot guarantee mailbox identity or exact message matching. |
| Close | Signal revocation to the worker even when its queue is full. Stop pending approval and discard the profile. | Revocation cannot recall a response or undo an operation already dispatched. |

The interactive launch mode starts without a mail grant. The initial local page chooses a ceiling for one browser session. The headers-only launch flag skips that initial choice. Neither mode skips a mail disclosure review. There is no tool or parameter for approving a request, extending a deadline, reading attachments, executing script, following an arbitrary URL, sending, deleting or exporting mail. The only approval-free data path is a separate offline demo with four embedded fictional messages.

Each decision gets a fresh blank Chrome window in a separate temporary profile with offline emulation, disabled DNS resolution and a restrictive Content Security Policy. The review renders values with textContent, never as HTML. Only trusted click events in the isolated world record a decision. A synthetic DOM click or page script cannot authorize a request. The worker consumes the decision once against the same immutable request or in-memory result. It never fetches new mail after approving a preview to replace that preview. The review shows mail fields, filters and truncation information. The protocol also returns opaque handles and status flags.

Review expires after 20 seconds for opening or searching and 45 seconds for releasing data. Missing, cancelled, expired or unrecognized decisions fail closed. Refusal or expiry adds a 30-second cooldown. Attempts are limited to six per rolling minute and 30 per live session. Sessions expire after five minutes waiting for the initial grant, 15 minutes without a successful data operation or 30 minutes from opening, whichever applies first. These are per-process controls. They do not prevent repeated launches by software that controls the host.

## Browser, data and retention

Chrome uses an incognito window, a fresh mode-0700 directory, a restricted environment and a private DevTools pipe. It does not attach to an existing profile. The server requests download denial on both the browser and the attached page. Live inspection requires an HTTPS top frame on outlook.cloud.microsoft, outlook.office.com or outlook.office365.com and a mail or OWA path. The browser may contact Microsoft, identity providers or remote content hosts during ordinary web use. This origin check is not a network firewall. Sign in only in the dedicated Microsoft flow. Never paste passwords, MFA codes, cookies or tokens into chat.

Grants apply to the active view, including any shared mailbox the owner opens there. They are not bound to a tenant, folder or sender. Close the session before changing accounts. Results are derived from rendered UI, so layout changes, conversations, stale views or virtualized rows can cause refusal, missing fields or incorrect identification. Verify the preview and important information in Outlook. IDs are local, random, tied to the latest snapshot and valid for at most two minutes.

The fixed inspection functions run in an isolated JavaScript world. Input is passed as values. The extractor skips common hidden elements, controls, quoted blocks and attributes. Rust validates result shapes and sizes, removes invisible characters and masks common links, numeric codes and credentials before the requested text limit. It does not anonymize names or guarantee detection of all secrets, hidden text or malicious instructions. It may suppress legitimate text. Results are marked untrusted in both MCP representations. Never auto-render them as active HTML or follow links found in them.

There is no HTTP listener. The Rust SDK bounds incoming stdio frames at 64 KiB. One worker serializes Chrome operations and at most one more request can wait. Errors use fixed messages. The server does not write mail, queries or decisions to application logs. If a host needs an audit trail, record tool names, time and decisions only, with restricted access and retention. Avoid raw parameters and results.

Browser exit, expiry, normal stdin closure, SIGINT and SIGTERM trigger cleanup. A forced kill, OS crash, filesystem error or power failure may leave sensitive outlook-probe-* directories in the system temporary directory. The server cannot erase history or copies retained by Microsoft, macOS, the client or the model provider.

## Verification and references

Run `scripts/check 3` on macOS with Chrome. Tests use synthetic mail and isolated blank pages, including inert HTML payloads, consent replay, denial before and after opening, stale or ambiguous panes, secret masking, budget limits, cancellation and MCP transport. The test suite never signs in. It cannot certify compatibility with a particular organization's Outlook layout or access policies.

The design follows the [MCP tool security requirements](https://modelcontextprotocol.io/specification/2026-07-28/server/tools#security-considerations) for validation, access controls, limits and output handling. The [OWASP AI Agent Security guidance](https://cheatsheetseries.owasp.org/cheatsheets/AI_Agent_Security_Cheat_Sheet.html) informs per-action authorization and least privilege. [OpenAI's MCP risk examples](https://developers.openai.com/api/docs/mcp) and [OWASP's prompt injection guidance](https://cheatsheetseries.owasp.org/cheatsheets/LLM_Prompt_Injection_Prevention_Cheat_Sheet.html) explain why a read-capable agent with other tools still needs isolation.

## Reporting

Send a private report to the repository owner, preferably via GitHub private vulnerability reporting if enabled. Include the version, macOS and Chrome versions, affected mode and a reproduction with synthetic data. Never include a real profile, email, authorization code, session data or workplace identifiers. Avoid posting a public issue with sensitive details.
