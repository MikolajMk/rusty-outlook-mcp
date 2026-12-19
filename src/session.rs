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
const MAX_SESSION: Duration = Duration::from_secs(30 * 60);
const MINUTE: Duration = Duration::from_secs(60);
const VERSION: &str = env!("CARGO_PKG_VERSION");
#[derive(Default)]
struct Budget {
    attempts: Vec<Instant>,
    denied: Option<Instant>,
}
impl Budget {
    fn reserve(&mut self, now: Instant) -> Result<(), Failure> {
        if self.attempts.len() >= 30
            || self
                .attempts
                .iter()
                .rev()
                .take_while(|&&t| now.duration_since(t) < MINUTE)
                .count()
                >= 6
            || self
                .denied
                .is_some_and(|t| now.duration_since(t) < Duration::from_secs(30))
        {
            return Err(Failure::RateLimited);
        }
        self.attempts.push(now);
        Ok(())
    }
}
pub struct Work {
    pub request: Request,
    pub reply: oneshot::Sender<Response>,
}

struct Session {
    mode: Mode,
    browser: Option<Browser>,
    access: Option<Access>,
    started: Instant,
    last_use: Instant,
    budget: Budget,
}
impl Session {
    fn new(mode: Mode) -> Self {
        Self {
            mode,
            browser: None,
            access: None,
            started: Instant::now(),
            last_use: Instant::now(),
            budget: Budget::default(),
        }
    }
    fn close(&mut self) {
        self.access = None;
        self.browser = None;
        self.budget = Budget::default();
    }
    fn maintain(&mut self) {
        let Some(b) = self.browser.as_mut() else {
            return;
        };
        let pending = self.access.is_none();
        if self.started.elapsed() >= MAX_SESSION
            || self.last_use.elapsed() >= if pending { APPROVAL } else { IDLE }
            || b.exited()
        {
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

    fn perform(&mut self, req: Request, cancelled: impl Fn() -> bool) -> Response {
        if req == Request::Close {
            self.close()
        } else {
            self.maintain();
        }
        if cancelled() {
            return Err(Failure::Cancelled);
        }
        if req == Request::Open && self.browser.is_none() {
            self.browser = Some(Browser::start(self.mode, false)?);
            self.access = (self.mode != Mode::Ask).then(|| self.mode.ceiling());
            self.started = Instant::now();
            self.last_use = self.started;
        }
        let status = matches!(req, Request::Status | Request::Open | Request::Close);
        let demo = self.mode == Mode::Demo;
        let Some(browser) = self.browser.as_mut() else {
            if status {
                return Ok(json!({"state":"closed","demo":demo,"access":null,"version":VERSION}));
            }
            return Err(Failure::Closed);
        };
        let Some(access) = self.access else {
            if status {
                return Ok(
                    json!({"state":"approval_required","demo":false,"access":null,"version":VERSION}),
                );
            }
            return Err(Failure::ApprovalRequired);
        };
        if !self.mode.allows(&req) || req.access() > access {
            return Err(Failure::AccessDenied);
        }
        if status {
            let mut reply = json!(browser.status()?);
            reply["access"] = json!(access);
            reply["demo"] = json!(demo);
            reply["version"] = json!(VERSION);
            return Ok(reply);
        }
        if !demo {
            self.budget.reserve(Instant::now())?;
        }
        let deadline = (self.started + MAX_SESSION).min(self.last_use + IDLE);
        let active = || {
            if cancelled() {
                Err(Failure::Cancelled)
            } else if Instant::now() >= deadline {
                Err(Failure::Closed)
            } else {
                Ok(())
            }
        };
        let response = browser.reviewed_data(req, |decision| {
            active()?;
            if !demo {
                decision.confirm(active)?;
            }
            active()
        });
        active()?;
        match response {
            Ok(_) => self.last_use = Instant::now(),
            Err(Failure::ReviewDenied | Failure::ReviewExpired) => {
                self.budget.denied = Some(Instant::now());
            }
            Err(_) => {}
        }
        response
    }
}

pub struct Worker {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}
pub struct Queue {
    sender: mpsc::SyncSender<Work>,
    revoke: Arc<AtomicBool>,
}
impl Queue {
    pub fn try_send(&self, work: Work) -> Result<(), mpsc::TrySendError<Work>> {
        // Revocation preempts a pending decision even if the bounded queue is full.
        if work.request == Request::Close {
            self.revoke.store(true, Ordering::Release);
        }
        self.sender.try_send(work)
    }
}
impl Worker {
    pub fn spawn(mode: Mode) -> std::io::Result<(Self, Queue)> {
        let (send, recv) = mpsc::sync_channel::<Work>(1);
        let stop = Arc::new(AtomicBool::new(false));
        let done = stop.clone();
        let queue = Queue {
            sender: send,
            revoke: Arc::new(AtomicBool::new(false)),
        };
        let revoke = queue.revoke.clone();
        let thread = std::thread::Builder::new()
            .name("outlook-session".into())
            .spawn(move || {
                let mut session = Session::new(mode);
                while !done.load(Ordering::Acquire) {
                    if revoke.swap(false, Ordering::AcqRel) {
                        session.close();
                    }
                    match recv.recv_timeout(Duration::from_millis(250)) {
                        Ok(job) => {
                            if !job.reply.is_closed() && !done.load(Ordering::Acquire) {
                                let closing = job.request == Request::Close;
                                let response = session.perform(job.request, || {
                                    job.reply.is_closed()
                                        || done.load(Ordering::Acquire)
                                        || (!closing && revoke.load(Ordering::Acquire))
                                });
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
            queue,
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
    fn rolling_budget_counts_attempts_and_has_a_finite_session_limit() {
        let start = Instant::now();
        let mut budget = Budget::default();
        for n in 0..5 {
            let now = start + MINUTE * n;
            for _ in 0..6 {
                budget.reserve(now).unwrap();
            }
            assert_eq!(
                budget.reserve(now + MINUTE - Duration::from_millis(1)),
                Err(Failure::RateLimited)
            );
        }
        assert_eq!(
            budget.reserve(start + MINUTE * 10),
            Err(Failure::RateLimited)
        );
        let mut denied = Budget {
            denied: Some(start),
            ..Default::default()
        };
        assert_eq!(
            denied.reserve(start + Duration::from_secs(29)),
            Err(Failure::RateLimited)
        );
        assert!(denied.reserve(start + Duration::from_secs(30)).is_ok());
    }

    #[test]
    fn close_revokes_pending_review_even_when_queue_is_full() {
        let (sender, _rx) = mpsc::sync_channel(1);
        let q = Queue {
            sender,
            revoke: Arc::new(AtomicBool::new(false)),
        };
        let work = |request| Work {
            request,
            reply: oneshot::channel().0,
        };
        assert!(q.try_send(work(Request::Status)).is_ok());
        assert!(q.try_send(work(Request::Close)).is_err());
        assert!(q.revoke.load(Ordering::Acquire));
    }

    #[test]
    #[ignore = "offline Chrome"]
    fn absolute_expiry_cancellation_and_narrow_mode_are_checked_by_worker() {
        let mut s = Session::new(Mode::Demo);
        s.perform(Request::Open, || false).unwrap();
        s.mode = Mode::Headers;
        s.access = Some(Access::Headers);
        let last = s.last_use;
        assert_eq!(
            s.perform(
                Request::Search {
                    query: "private".into(),
                    limit: 2
                },
                || false
            ),
            Err(Failure::AccessDenied)
        );
        assert_eq!(
            s.perform(
                Request::List {
                    query: None,
                    limit: 2
                },
                || true
            ),
            Err(Failure::Cancelled)
        );
        assert_eq!(s.last_use, last);
        s.started = Instant::now() - MAX_SESSION;
        assert_eq!(
            s.perform(Request::Status, || false).unwrap()["state"],
            "closed"
        );
        assert!(s.browser.is_none() && s.access.is_none());
    }

    #[test]
    #[ignore = "offline Chrome"]
    fn grants_checked_on_dispatch_and_cleared_on_expiry() {
        let mut s = Session::new(Mode::Demo);
        s.perform(Request::Open, || false).unwrap();
        s.access = Some(Access::Status);
        assert_eq!(
            s.perform(
                Request::List {
                    limit: 2,
                    query: None
                },
                || false
            ),
            Err(Failure::AccessDenied)
        );
        s.access = Some(Access::Headers);
        assert_eq!(
            s.perform(
                Request::Read {
                    id: "any".into(),
                    max_chars: 100
                },
                || false
            ),
            Err(Failure::AccessDenied)
        );
        s.last_use = Instant::now() - IDLE;
        assert_eq!(
            s.perform(Request::Status, || false).unwrap()["state"],
            "closed"
        );
        assert!(s.browser.is_none() && s.access.is_none());
    }
}
