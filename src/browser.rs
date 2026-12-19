use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::{net::UnixStream, process::CommandExt};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const CHROME: &str = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const CHECK: &str = include_str!("check.js");
const START: &str = "https://outlook.cloud.microsoft/mail/";

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum State {
    SignIn,
    NetworkError,
    OutsideOutlook,
    OutsideMail,
    MailList,
    Unconfirmed,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Status {
    pub state: State,
    #[serde(default)]
    pub search: bool,
    #[serde(default)]
    pub folders: bool,
    #[serde(default)]
    pub list: bool,
    #[serde(default)]
    pub rendered_rows: u32,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Headers {
    pub headers: Vec<Header>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Header {
    pub sender: Option<String>,
    pub subject: Option<String>,
}

pub struct Browser {
    child: Child,
    _profile: tempfile::TempDir,
    rx: BufReader<UnixStream>,
    tx: UnixStream,
    id: u64,
    session: String,
}

// Chrome takes commands on fd 3 and replies on fd 4. Move both source fds
// out of that range before fork, including when started by a GUI MCP host.
fn above_four(socket: &UnixStream) -> io::Result<OwnedFd> {
    // SAFETY: fcntl duplicates a live fd and returns a new owned fd on success.
    let fd = unsafe { libc::fcntl(socket.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 5) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

impl Browser {
    fn open(headless: bool) -> io::Result<Self> {
        let profile = tempfile::Builder::new()
            .prefix("outlook-probe-")
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempdir()?;
        let (tx, input) = UnixStream::pair()?;
        let (rx, output) = UnixStream::pair()?;
        let input = above_four(&input)?;
        let output = above_four(&output)?;
        tx.set_write_timeout(Some(Duration::from_secs(5)))?;
        let mut cmd = Command::new(CHROME);
        cmd.arg(format!("--user-data-dir={}", profile.path().display()))
            .args([
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-sync",
                "--disable-extensions",
                "--remote-debugging-pipe",
                "--incognito",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if headless {
            cmd.arg("--headless=new");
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
        let mut browser = Self {
            child: cmd.spawn()?,
            _profile: profile,
            rx: BufReader::new(rx),
            tx,
            id: 0,
            session: String::new(),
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
                browser.session = attached["sessionId"]
                    .as_str()
                    .ok_or_else(|| io::Error::other("No Chrome session"))?
                    .to_owned();
                return Ok(browser);
            }
            if Instant::now() > deadline {
                return Err(io::Error::other("No startup tab"));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    pub fn start(headless: bool) -> io::Result<Self> {
        let mut browser = Self::open(headless)?;
        let navigation = browser.call("Page.navigate", json!({"url":START}))?;
        if navigation.get("errorText").is_some() {
            return Err(io::Error::other("Outlook navigation failed"));
        }
        Ok(browser)
    }

    fn call(&mut self, method: &str, params: Value) -> io::Result<Value> {
        self.id += 1;
        let mut command = json!({"id":self.id,"method":method,"params":params});
        if !self.session.is_empty() && !method.starts_with("Browser.") {
            command["sessionId"] = json!(self.session);
        }
        let mut message = serde_json::to_vec(&command)?;
        message.push(0);
        self.tx.write_all(&message)?;
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.rx.get_ref().set_read_timeout(Some(remaining))?;
            let mut data = Vec::new();
            self.rx
                .by_ref()
                .take(1024 * 1024)
                .read_until(0, &mut data)?;
            if data.pop() != Some(0) {
                return Err(io::Error::other("Chrome disconnected or frame too large"));
            }
            let mut reply: Value = serde_json::from_slice(&data)?;
            if reply["id"] != self.id {
                continue;
            }
            if reply.get("error").is_some() {
                return Err(io::Error::other(format!("Chrome rejected {method}")));
            }
            return Ok(reply["result"].take());
        }
    }

    pub fn status(&mut self) -> io::Result<Status> {
        self.inspect(&format!("{CHECK}(false)"))
    }
    pub fn headers(&mut self) -> io::Result<Headers> {
        let data: Headers = self.inspect(&format!("{CHECK}(true)"))?;
        if data.headers.len() > 10
            || data.headers.iter().any(|h| {
                h.sender.as_ref().is_some_and(|s| s.chars().count() > 200)
                    || h.subject.as_ref().is_some_and(|s| s.chars().count() > 250)
            })
        {
            return Err(io::Error::other("Invalid header response"));
        }
        Ok(data)
    }

    fn inspect<T: serde::de::DeserializeOwned>(&mut self, expression: &str) -> io::Result<T> {
        let mut result = self.call(
            "Runtime.evaluate",
            json!({"expression":expression,"returnByValue":true,"silent":true}),
        )?;
        serde_json::from_value(result["result"]["value"].take())
            .map_err(|_| io::Error::other("No valid status from the tab"))
    }
    pub fn exited(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for Browser {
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_unexpected_data() {
        assert!(serde_json::from_value::<Status>(json!({"state":"sign_in","email":"a"})).is_err());
        assert!(
            serde_json::from_value::<Headers>(
                json!({"headers":[{"subject":"a","body":"private"}]})
            )
            .is_err()
        );
    }

    #[test]
    #[ignore = "requires local Google Chrome on macOS"]
    fn chrome_fixture() -> io::Result<()> {
        let mut b = Browser::open(true)?;
        assert_eq!(b.status()?.state, State::OutsideOutlook);
        let fixture = r#"<input role="searchbox"><div role="listbox" aria-label="Lista wiadomości"><div role="option" data-convid="1"><span title="Ada">Ada</span><span class="TtcXM">Spotkanie</span><p>private preview</p></div><div role="option" data-convid="2">private body</div><div role="option" hidden data-convid="3">hidden</div></div>"#;
        b.call(
            "Runtime.evaluate",
            json!({"expression":format!("document.body.innerHTML={};void 0",json!(fixture))}),
        )?;
        let simulate = |origin: &str, path: &str, headers: bool| {
            format!(
                "((location) => {CHECK}({headers}))({})",
                json!({"origin":origin,"pathname":path})
            )
        };
        let good = "https://outlook.cloud.microsoft";
        let status: Status = b.inspect(&simulate(good, "/mail/inbox", false))?;
        assert_eq!(status.state, State::MailList);
        assert!(status.search && status.list);
        assert_eq!(status.rendered_rows, 2);
        let headers: Headers = b.inspect(&simulate(good, "/mail", true))?;
        assert_eq!(
            json!(headers),
            json!({"headers":[{"sender":"Ada","subject":"Spotkanie"},{"sender":null,"subject":null}]})
        );
        for (host, path, expected) in [
            (
                "https://outlook.cloud.microsoft.example.org",
                "/mail",
                State::OutsideOutlook,
            ),
            ("https://login.microsoftonline.com", "/mail", State::SignIn),
            (good, "/calendar", State::OutsideMail),
            (good, "/mailbox", State::OutsideMail),
        ] {
            let state: Status = b.inspect(&simulate(host, path, true))?;
            assert_eq!(state.state, expected);
        }
        Ok(())
    }
}
