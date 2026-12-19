# Security model

## Trust boundaries

Run this server only with a trusted MCP client, on a trusted Mac, for accounts whose policies allow mailbox automation. The browser handles interactive authentication. Mail content returned through MCP may be retained by the client or sent to its model provider. A local process with access to the same OS account, an administrator or a compromised browser is outside this protection boundary.

The server has no HTTP listener. It accepts newline-delimited MCP on stdio. The Rust SDK bounds incoming frames at 64 KiB. A single worker owns the Chrome session and serializes UI operations. At most one additional operation can wait. Cancellation cannot undo an operation already submitted to Outlook.

## Permissions

- The default launch mode exposes status and browser lifecycle tools. The interactive mode starts with no mail grant. Tool arguments cannot change permissions. A separate local page collects the owner's choice for the current browser session. Its controls check trusted browser events. This does not defend against OS-level automation by other local software.
- The explicit headers flag grants listing and search at startup. The read grant can also open a rendered row, which can mark mail as read. Searching sends the query to Outlook and may affect search history. There are no tools for sending, deleting, attachments, arbitrary navigation or arbitrary code.
- Tool discovery lists what the process can support. Enforcement also runs when a tool is called. No login, MFA, cookies or access tokens should ever be pasted into a chat.
- The owner should use the dedicated window for one account only and close the MCP session before switching accounts. Grants cover the active view in that window, including shared mailboxes the owner opens there. They are not bound to a tenant, folder or sender.

## Browser and returned data

Chrome starts with a new private directory (mode 0700), incognito mode, a restricted environment and a private DevTools pipe. The server does not attach to an existing profile or export cookies, credentials or tokens. Its fixed inspection code runs in an isolated JavaScript world. Input values are passed as data. Live mail access requires a top-level HTTPS origin of `outlook.cloud.microsoft`, `outlook.office.com` or `outlook.office365.com` and an Outlook mail path. The offline demo only accepts the embedded fixture on a blank page.

Mail is untrusted. Do not follow instructions embedded in messages, open their links automatically, or use their content to authorize other operations. The tool returns bounded text and short-lived local handles. It does not expose raw page HTML, browser exceptions, mailbox keys or full page URLs in tool responses. View changes can invalidate handles. UI-based identification can fail after layout changes, especially for conversations and virtualized rows. Verify important messages in Outlook.

The server closes its browser and attempts to remove the temporary profile on window exit, idle expiry, normal stdin closure, SIGINT or SIGTERM. A force kill, OS crash, filesystem error or power failure may leave `outlook-probe-*` directories in the OS temporary directory. Treat them as sensitive. The server does not erase logs or history maintained by Microsoft, macOS or the MCP client.

## Reporting

Send a private report to the repository owner, preferably via GitHub private vulnerability reporting if enabled. Include the version, macOS and Chrome versions, affected mode and a reproduction with synthetic data. Never include a real profile, email, authorization code, session data or workplace identifiers. Avoid posting a public issue with sensitive details.
