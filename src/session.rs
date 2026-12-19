//! Chrome is owned by a single worker. Serialize UI actions and bound the queue
//! so cancelled requests cannot accumulate or run after a session closes.
use crate::browser::{Browser, Failure};
use crate::policy::{Access, Mode, Request};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

pub type Response = Result<Value, Failure>;
const IDLE: Duration = Duration::from_secs(15 * 60);
const APPROVAL: Duration = Duration::from_secs(5 * 60);
pub struct Work {
    pub request: Request,
    pub reply: oneshot::Sender<Response>,
}

struct Session {
    mode: Mode,
    browser: Option<Browser>,
    access: Option<Access>,
    last_use: Instant,
}
impl Session {
    fn new(mode: Mode) -> Self {
        Self {
            mode,
            browser: None,
            access: None,
            last_use: Instant::now(),
        }
    }
    fn close(&mut self) {
        self.access = None;
        self.browser = None;
    }
    fn maintain(&mut self) {
        let Some(b) = self.browser.as_mut() else {
            return;
        };
        let pending = self.access.is_none();
        if self.last_use.elapsed() >= if pending { APPROVAL } else { IDLE } || b.exited() {
            self.close();
            return;
        }
        if pending {
            match b.choice() {
                Ok(Some(choice)) if choice <= self.mode.ceiling() => {
                    if b.navigate().is_ok() {
                        self.access = Some(choice);
                        self.last_use = Instant::now();
                    } else {
                        self.close();
                    }
                }
                Ok(None) => {}
                _ => self.close(),
            }
        }
    }

    fn perform(&mut self, req: Request) -> Response {
        self.maintain();
        if req == Request::Close {
            self.close()
        }
        if req == Request::Open && self.browser.is_none() {
            self.browser = Some(Browser::start(self.mode, false)?);
            self.access = (self.mode != Mode::Ask).then(|| self.mode.ceiling());
            self.last_use = Instant::now();
        }
        let status = matches!(req, Request::Status | Request::Open | Request::Close);
        let demo = self.mode == Mode::Demo;
        let Some(browser) = self.browser.as_mut() else {
            if status {
                return Ok(json!({"state":"closed","demo":demo,"access":null}));
            }
            return Err(Failure::Closed);
        };
        let Some(access) = self.access else {
            if status {
                return Ok(json!({"state":"approval_required","demo":false,"access":null}));
            }
            return Err(Failure::ApprovalRequired);
        };
        if req.access() > access {
            return Err(Failure::AccessDenied);
        }
        if status {
            let mut reply = json!(browser.status()?);
            reply["access"] = json!(access);
            reply["demo"] = json!(demo);
            return Ok(reply);
        }
        self.last_use = Instant::now();
        browser.data(req)
    }
}

pub struct Worker {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Worker {
    pub fn spawn(mode: Mode) -> std::io::Result<(Self, mpsc::SyncSender<Work>)> {
        let (send, recv) = mpsc::sync_channel::<Work>(1);
        let stop = Arc::new(AtomicBool::new(false));
        let done = stop.clone();
        let thread = std::thread::Builder::new()
            .name("outlook-session".into())
            .spawn(move || {
                let mut session = Session::new(mode);
                while !done.load(Ordering::Acquire) {
                    match recv.recv_timeout(Duration::from_millis(250)) {
                        Ok(job) => {
                            if !job.reply.is_closed() && !done.load(Ordering::Acquire) {
                                let response = session.perform(job.request);
                                let _ = job.reply.send(response);
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) => session.maintain(),
                    }
                }
            })?;
        Ok((
            Self {
                stop,
                thread: Some(thread),
            },
            send,
        ))
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "offline Chrome"]
    fn grants_checked_on_dispatch_and_cleared_on_expiry() {
        let mut s = Session::new(Mode::Demo);
        s.perform(Request::Open).unwrap();
        s.access = Some(Access::Status);
        assert_eq!(
            s.perform(Request::List {
                limit: 2,
                query: None
            }),
            Err(Failure::AccessDenied)
        );
        s.access = Some(Access::Headers);
        assert_eq!(
            s.perform(Request::Read {
                id: "any".into(),
                max_chars: 100
            }),
            Err(Failure::AccessDenied)
        );
        s.last_use = Instant::now() - IDLE;
        assert_eq!(s.perform(Request::Status).unwrap()["state"], "closed");
        assert!(s.browser.is_none() && s.access.is_none());
    }
}
