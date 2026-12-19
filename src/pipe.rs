//! Private, bounded Chrome DevTools pipe. No network listener or personal Chrome profile.
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use serde_json::{Value, json};
use std::io::{self, BufRead, BufReader, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::{net::UnixStream, process::CommandExt};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const CHROME: &str = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";

const MAX_FRAME: usize = 512 * 1024;
const COMMAND_TIMEOUT: Duration = Duration::from_secs(12);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Window {
    Headless,
    Interactive,
}

pub(super) struct Chrome {
    child: Child,
    _temporary: Option<tempfile::TempDir>,
    rx: BufReader<UnixStream>,
    tx: UnixStream,
    id: u64,
    session: String,
    target: String,
    headless: bool,
}

impl Chrome {
    pub fn open(headless: bool, offline: bool) -> io::Result<Self> {
        Self::launch(headless, offline, None)
    }

    pub fn saved(
        profile: &crate::profile::Profile,
        window: Window,
        offline: bool,
    ) -> io::Result<Self> {
        Self::launch(window == Window::Headless, offline, Some(profile))
    }

    pub fn window_pid(&self) -> Option<u32> {
        (!self.headless).then(|| self.child.id())
    }

    fn launch(
        headless: bool,
        offline: bool,
        saved: Option<&crate::profile::Profile>,
    ) -> io::Result<Self> {
        let temporary = if saved.is_none() {
            Some(
                tempfile::Builder::new()
                    .prefix("outlook-probe-")
                    .permissions(std::fs::Permissions::from_mode(0o700))
                    .tempdir()?,
            )
        } else {
            None
        };
        let dir = match saved {
            Some(store) => store.prepare()?,
            None => temporary
                .as_ref()
                .expect("private temporary profile")
                .path(),
        };
        let (tx, input) = UnixStream::pair()?;
        let (rx, output) = UnixStream::pair()?;
        // Chrome's inherited pipe uses fds 3 and 4. Move our source fds above both.
        let input = rustix::io::fcntl_dupfd_cloexec(input, 5)?;
        let output = rustix::io::fcntl_dupfd_cloexec(output, 5)?;
        tx.set_write_timeout(Some(Duration::from_secs(5)))?;
        let mut cmd = Command::new(CHROME);
        // Never forward MCP host credentials, API keys or shell overrides to Chrome.
        cmd.env_clear();
        for name in [
            "HOME",
            "USER",
            "LOGNAME",
            "TMPDIR",
            "LANG",
            "LC_ALL",
            "__CF_USER_TEXT_ENCODING",
        ] {
            if let Some(value) = std::env::var_os(name) {
                cmd.env(name, value);
            }
        }
        cmd.env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin");
        if offline {
            cmd.args([
                "--host-resolver-rules=MAP * ~NOTFOUND",
                "--disable-background-networking",
                "--disable-component-update",
            ]);
        }
        if temporary.is_some() {
            cmd.arg("--incognito");
        }
        let mut data_dir = std::ffi::OsString::from("--user-data-dir=");
        data_dir.push(dir);
        cmd.arg(data_dir)
            .args([
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-sync",
                "--disable-breakpad",
                "--disable-crash-reporter",
                "--disable-session-crashed-bubble",
                "--disable-notifications",
                "--disable-extensions",
                "--remote-debugging-pipe",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if headless {
            cmd.arg("--headless=new");
            // Give Outlook's virtual list a desktop-sized viewport.
            cmd.arg("--window-size=1440,1000");
        } else {
            // The minimized mailbox still needs bounded search and read timers.
            cmd.arg("--disable-background-timer-throttling");
        }
        cmd.arg("about:blank");
        // SAFETY: the child performs only async-signal-safe dup2 before exec.
        unsafe {
            cmd.pre_exec(move || {
                if libc::dup2(input.as_raw_fd(), 3) < 0 || libc::dup2(output.as_raw_fd(), 4) < 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = cmd.spawn()?;
        drop(cmd); // Release the parent copies of Chrome’s pipe ends.
        let mut browser = Self {
            child,
            _temporary: temporary,
            rx: BufReader::new(rx),
            tx,
            id: 0,
            session: String::new(),
            target: String::new(),
            headless,
        };
        let deadline = Instant::now() + Duration::from_secs(12);
        loop {
            let targets = browser.call("Target.getTargets", json!({}))?;
            if let Some(id) = targets["targetInfos"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|t| t["type"] == "page" && t["url"] == "about:blank")
                .and_then(|t| t["targetId"].as_str())
            {
                let attached = browser.call(
                    "Target.attachToTarget",
                    json!({"targetId":id,"flatten":true}),
                )?;
                browser.target = id.to_owned();
                browser.session = attached["sessionId"]
                    .as_str()
                    .ok_or_else(|| io::Error::other("No Chrome session"))?
                    .to_owned();
                // Chrome's startup tab is not a CDP-created context.
                // Apply the denial both to the browser and the attached page.
                browser.call("Browser.setDownloadBehavior", json!({"behavior":"deny"}))?;
                browser.call("Page.setDownloadBehavior", json!({"behavior":"deny"}))?;
                if offline {
                    browser.call(
                        "Network.emulateNetworkConditions",
                        json!({
                            "offline":true,"latency":0,"downloadThroughput":0,"uploadThroughput":0
                        }),
                    )?;
                }
                return Ok(browser);
            }
            if Instant::now() > deadline {
                return Err(io::Error::other("No startup tab"));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    // Resolve only the attached tab in this private Chrome process. Using the
    // system's frontmost window here could minimize an unrelated browser.
    pub fn set_minimized(&mut self, minimize: bool) -> io::Result<()> {
        if self.headless {
            return Ok(());
        }
        let window = self.call(
            "Browser.getWindowForTarget",
            json!({"targetId": self.target}),
        )?;
        let id = window["windowId"]
            .as_i64()
            .ok_or_else(|| io::Error::other("Missing Chrome window"))?;
        let current = window["bounds"]["windowState"].as_str();
        if (current == Some("minimized")) == minimize {
            return Ok(());
        }
        let state = if minimize { "minimized" } else { "normal" };
        self.call(
            "Browser.setWindowBounds",
            json!({"windowId":id, "bounds":{"windowState":state}}),
        )?;
        Ok(())
    }

    #[cfg(test)]
    pub fn minimized(&mut self) -> io::Result<bool> {
        if self.headless {
            return Ok(false);
        }
        let window = self.call(
            "Browser.getWindowForTarget",
            json!({"targetId": self.target}),
        )?;
        Ok(window["bounds"]["windowState"] == "minimized")
    }

    pub fn render_in_background(&mut self, enabled: bool) -> io::Result<()> {
        self.call(
            "Emulation.setFocusEmulationEnabled",
            json!({"enabled":enabled}),
        )?;
        Ok(())
    }

    pub(super) fn call(&mut self, method: &str, params: Value) -> io::Result<Value> {
        self.id += 1;
        let mut command = json!({"id":self.id,"method":method,"params":params});
        if !self.session.is_empty() && !method.starts_with("Browser.") {
            command["sessionId"] = json!(self.session);
        }
        let mut message = serde_json::to_vec(&command)?;
        message.push(0);
        self.tx.write_all(&message)?;
        let deadline = Instant::now() + COMMAND_TIMEOUT;
        loop {
            let mut reply = frame(&mut self.rx, deadline)?;
            #[cfg(test)]
            if reply["method"] == "Fetch.requestPaused" {
                self.serve_fixture(&reply["params"])?;
                continue;
            }
            if reply["id"] != self.id {
                continue;
            }
            if reply.get("error").is_some() {
                return Err(io::Error::other(format!("Chrome rejected {method}")));
            }
            return Ok(reply["result"].take());
        }
    }

    pub fn exited(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(None))
    }

    // Test-only interception on a temporary, offline Chrome instance. Never
    // forward a request. Reserve ID 0 so the waiting Page.navigate keeps its ID.
    #[cfg(test)]
    fn serve_fixture(&mut self, event: &Value) -> io::Result<()> {
        use base64::prelude::*;
        let url = event["request"]["url"].as_str().unwrap_or_default();
        let setup = match url {
            "https://outlook.cloud.microsoft/mail/inbox/" => "go(folders[0],tabs[0])",
            "https://outlook.cloud.microsoft/mail/sentitems/" => "go(folders[1])",
            "https://outlook.cloud.microsoft/mail/archive/" => "go(folders[2])",
            _ => return Err(io::Error::other("Unexpected offline destination")),
        };
        let html = format!("{}<script>{setup}</script>", include_str!("demo.html"));
        let mut command = serde_json::to_vec(&json!({
            "id":0, "sessionId":self.session, "method":"Fetch.fulfillRequest", "params":{
                "requestId":event["requestId"], "responseCode":200,
                "responseHeaders":[{"name":"Content-Type","value":"text/html; charset=utf-8"}],
                "body":BASE64_STANDARD.encode(html),
            }
        }))?;
        command.push(0);
        self.tx.write_all(&command)
    }
}

impl Drop for Chrome {
    fn drop(&mut self) {
        if !self.exited() {
            let _ = self
                .tx
                .write_all(b"{\"id\":0,\"method\":\"Browser.close\"}\0");
            for _ in 0..40 {
                if self.exited() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

// Check the absolute deadline even if a peer keeps sending small partial frames.
fn frame(rx: &mut BufReader<UnixStream>, deadline: Instant) -> io::Result<Value> {
    let mut data = Vec::new();
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        // On Darwin, setsockopt after peer shutdown can return EINVAL even
        // while unread bytes are queued. Poll only when the buffer is empty.
        if rx.buffer().is_empty() {
            let mut fds = [PollFd::new(rx.get_ref(), PollFlags::IN)];
            let timeout = Timespec::try_from(remaining).map_err(|_| io::ErrorKind::InvalidInput)?;
            match poll(&mut fds, Some(&timeout)) {
                Ok(0) => return Err(io::ErrorKind::TimedOut.into()),
                Ok(_) => {}
                Err(rustix::io::Errno::INTR) => continue,
                Err(err) => return Err(err.into()),
            }
        }
        let chunk = rx.fill_buf()?;
        if chunk.is_empty() {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let end = chunk.iter().position(|b| *b == 0);
        let len = end.unwrap_or(chunk.len());
        if data.len() + len > MAX_FRAME {
            return Err(io::ErrorKind::InvalidData.into());
        }
        data.extend_from_slice(&chunk[..len]);
        rx.consume(len + usize::from(end.is_some()));
        if end.is_some() {
            return serde_json::from_slice(&data).map_err(|_| io::ErrorKind::InvalidData.into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn framing_preserves_next_message_and_detects_eof() {
        let (reader, mut writer) = UnixStream::pair().unwrap();
        writer.write_all(b"{}\0[1]\0truncated").unwrap();
        drop(writer);
        let mut reader = BufReader::with_capacity(2, reader);
        let deadline = Instant::now() + Duration::from_secs(1);
        assert_eq!(frame(&mut reader, deadline).unwrap(), json!({}));
        assert_eq!(frame(&mut reader, deadline).unwrap(), json!([1]));
        assert_eq!(
            frame(&mut reader, deadline).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
    }
    #[test]
    fn oversized_frame_and_expired_deadline_fail_closed() {
        let (reader, mut writer) = UnixStream::pair().unwrap();
        let task = std::thread::spawn(move || {
            let _ = writer.write_all(&vec![b'a'; MAX_FRAME + 1]);
        });
        let mut reader = BufReader::new(reader);
        assert_eq!(
            frame(&mut reader, Instant::now()).unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
        assert_eq!(
            frame(&mut reader, Instant::now() + Duration::from_secs(2))
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
        drop(reader);
        task.join().unwrap();
    }
}
