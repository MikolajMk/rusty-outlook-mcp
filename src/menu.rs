//! Owner-only state for one server process. HTTP clients share one controller.
//! Every policy change invalidates work already queued or awaiting approval.
mod transport;
use crate::browser::{Failure, State, Status};
use crate::pipe::Window;
use crate::policy::Request;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
pub use transport::Listener;
pub(crate) use transport::private_dir;
use uuid::Uuid;

const FULL_IDLE: Duration = Duration::from_secs(60 * 60);
const LEASE: Duration = Duration::from_secs(15);
const REQUEST: Duration = Duration::from_secs(300);
// A silent SSO redirect can briefly pass through Microsoft's login page.
const SSO_GRACE: Duration = Duration::from_secs(8);
const RESUME_WAIT: Duration = Duration::from_secs(45);

#[derive(Default)]
struct SilentResume {
    waiting: Option<Instant>,
    sign_in: Option<Instant>,
}

impl SilentResume {
    // Called only on a fresh observation from the browser worker. Status
    // requests and the passage of time alone cannot open a window.
    fn needs_login(&mut self, state: Option<&State>, now: Instant) -> bool {
        if state == Some(&State::MailList) {
            *self = Self::default();
        } else {
            self.waiting.get_or_insert(now);
        }
        if state != Some(&State::SignIn) {
            self.sign_in = None;
            return false;
        }
        now.duration_since(*self.sign_in.get_or_insert(now)) >= SSO_GRACE
    }

    fn stalled(&self) -> bool {
        self.waiting.is_some_and(|t| t.elapsed() >= RESUME_WAIT)
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Policy {
    Headers,
    #[default]
    Restricted,
    Full,
}
impl Policy {
    pub fn allows(self, request: &Request) -> bool {
        self != Self::Headers || !Self::needs_consent(request)
    }
    pub fn asks(self, request: &Request) -> bool {
        self == Self::Restricted && Self::needs_consent(request)
    }
    fn needs_consent(request: &Request) -> bool {
        matches!(
            request,
            Request::Search { .. }
                | Request::Read { .. }
                | Request::Navigate { .. }
                | Request::Folders { .. }
                | Request::Folder { .. }
        )
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Closed,
    Requested,
    Starting,
    Running,
    Closing,
    SigningOut,
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Command {
    Status,
    Start { revision: String, policy: Policy },
    Show { revision: String },
    Select { revision: String, policy: Policy },
    End { revision: String },
    SignOut { revision: String },
}
#[derive(Serialize)]
struct Entry {
    time: u64,
    operation: &'static str,
    outcome: &'static str,
}

struct Panel {
    revision: Uuid,
    phase: Phase,
    policy: Policy,
    saved_profile: bool,
    silent: Option<SilentResume>,
    chrome_pid: Option<u32>,
    status: Option<Status>,
    // On macOS Instant tracks awake time. Sleep should count towards Full
    // Read inactivity, but a sleeping Mac does not mean the panel crashed.
    last_ping: Option<Instant>,
    requested_until: Option<Instant>,
    full_activity: Option<SystemTime>,
    history: VecDeque<Entry>,
    error: Option<Failure>,
}
impl Default for Panel {
    fn default() -> Self {
        Self {
            revision: Uuid::new_v4(),
            phase: Phase::Closed,
            policy: Policy::default(),
            saved_profile: false,
            silent: None,
            chrome_pid: None,
            status: None,
            last_ping: None,
            requested_until: None,
            full_activity: None,
            history: VecDeque::new(),
            error: None,
        }
    }
}
impl Panel {
    fn record(&mut self, operation: &'static str, outcome: &'static str) {
        self.history.truncate(7);
        self.history.push_front(Entry {
            time: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
            operation,
            outcome,
        });
    }
    fn change(&mut self, phase: Phase) {
        self.revision = Uuid::new_v4();
        self.phase = phase;
    }
    fn end(&mut self, phase: Phase) {
        self.change(phase);
        self.status = None;
        self.silent = None;
        self.chrome_pid = None;
        self.full_activity = None;
        self.policy = Policy::Restricted;
    }
    fn restrict(&mut self, outcome: &'static str) {
        if self.policy == Policy::Full {
            self.policy = Policy::Restricted;
            self.full_activity = None;
            self.change(Phase::Running);
            self.record("restricted", outcome);
        }
    }
    fn connected(&self) -> bool {
        self.last_ping.is_some_and(|t| t.elapsed() < LEASE)
    }
    fn tick(&mut self) {
        if self.phase == Phase::Requested
            && self.requested_until.is_some_and(|t| Instant::now() >= t)
        {
            self.change(Phase::Closed);
        }
        if matches!(self.phase, Phase::Starting | Phase::Running) && !self.connected() {
            self.end(Phase::Closing);
        } else if self.phase == Phase::Running
            && self.policy == Policy::Full
            && self
                .full_activity
                .and_then(|t| t.elapsed().ok())
                .is_none_or(|age| age >= FULL_IDLE)
        {
            // Invalidate queued and in-flight work, without touching sign-in.
            self.restrict("idle");
        }
    }
    fn mail_ready(&self) -> bool {
        self.status
            .as_ref()
            .is_some_and(|s| s.state == State::MailList)
    }
    fn can_show(&self) -> bool {
        self.phase == Phase::Running && self.silent.as_ref().is_some_and(SilentResume::stalled)
    }
    fn start_interactive(&mut self) {
        self.restrict("reauth");
        self.silent = None;
        self.status = None;
        self.change(Phase::Starting);
    }
    fn require_reauth(&mut self) {
        // Invalidate queued work immediately, even during the SSO grace period.
        if self.policy != Policy::Full && self.status.as_ref().is_some_and(Status::can_navigate) {
            self.change(Phase::Running);
        }
        self.restrict("reauth");
    }
    fn observe(&mut self, status: Option<Status>, now: Instant) {
        if self.phase != Phase::Running {
            return;
        }
        let state = status.as_ref().map(|s| &s.state);
        if matches!(state, Some(State::SignIn | State::OutsideOutlook)) {
            self.require_reauth();
        }
        if let Some(silent) = &mut self.silent {
            if silent.needs_login(state, now) {
                self.start_interactive();
                return;
            }
            if state == Some(&State::SignIn) {
                // There is no sign-in window to direct the user to yet.
                self.status = None;
                return;
            }
        }
        self.status = status;
    }
    fn command(&mut self, cmd: Command) -> bool {
        self.last_ping = Some(Instant::now());
        let revision = self.revision.to_string();
        let running = self.phase == Phase::Running;
        match cmd {
            Command::Status => return true,
            Command::Start {
                revision: r,
                policy,
            } if r == revision
                && matches!(self.phase, Phase::Requested | Phase::Closed)
                && self.error != Some(Failure::SignOutFailed)
                && policy != Policy::Full =>
            {
                self.policy = policy;
                self.error = None;
                self.silent = self.saved_profile.then(SilentResume::default);
                self.change(Phase::Starting);
                self.record("start", "ok");
            }
            Command::Show { revision: r } if r == revision && self.can_show() => {
                self.start_interactive();
            }
            Command::Select {
                revision: r,
                policy,
            } if running
                && r == revision
                && policy != self.policy
                && (policy != Policy::Full || self.mail_ready()) =>
            {
                self.policy = policy;
                self.full_activity = (policy == Policy::Full).then(SystemTime::now);
                self.change(Phase::Running);
                self.record(
                    match policy {
                        Policy::Full => "full",
                        Policy::Restricted => "restricted",
                        Policy::Headers => "headers",
                    },
                    "ok",
                );
            }
            Command::End { revision: r }
                if r == revision
                    && self.phase != Phase::SigningOut
                    && self.error != Some(Failure::SignOutFailed) =>
            {
                self.end(Phase::Closing)
            }
            Command::SignOut { revision: r }
                if r == revision
                    && (running
                        || self.phase == Phase::Starting
                        || (self.saved_profile
                            && matches!(self.phase, Phase::Closed | Phase::Requested))) =>
            {
                self.end(Phase::SigningOut);
                self.error = None;
            }
            _ => return false,
        }
        true
    }
    fn snapshot(&self, accepted: bool) -> Value {
        json!({"pid":std::process::id(),"revision":self.revision.to_string(),"accepted":accepted,
            "phase":self.phase,"policy":self.policy,"state":self.status.as_ref().map(|s|&s.state),
            "saved_profile":self.saved_profile,
            "background":self.silent.is_some(), "can_show":self.can_show(),
            "chrome_pid":self.chrome_pid,
            "history":self.history,"error":self.error,"version":env!("CARGO_PKG_VERSION")})
    }
}

#[derive(Clone, Default)]
pub struct Controller(Arc<Mutex<Panel>>, bool);
impl Controller {
    pub fn shared() -> Self {
        Self(Arc::default(), true)
    }
    fn with<T>(&self, f: impl FnOnce(&mut Panel) -> T) -> T {
        let mut p = self.0.lock().expect("menu state");
        p.tick();
        f(&mut p)
    }
    fn handle(&self, cmd: Command) -> Value {
        self.with(|p| {
            let ok = p.command(cmd);
            let mut snapshot = p.snapshot(ok);
            snapshot["shared"] = json!(self.1);
            snapshot
        })
    }
    pub fn revision(&self) -> Uuid {
        self.with(|p| p.revision)
    }
    pub fn phase(&self) -> Phase {
        self.with(|p| p.phase)
    }
    pub fn request(&self) {
        self.with(|p| {
            if p.phase == Phase::Closed && p.error != Some(Failure::SignOutFailed) {
                p.change(Phase::Requested);
                p.requested_until = Some(Instant::now() + REQUEST);
                p.error = None;
            }
        })
    }
    pub fn starting_window(&self) -> Option<Window> {
        self.with(|p| {
            (p.phase == Phase::Starting).then_some(if p.silent.is_some() {
                Window::Headless
            } else {
                Window::Interactive
            })
        })
    }
    pub fn running(&self, chrome_pid: Option<u32>) {
        self.with(|p| {
            if p.phase == Phase::Starting {
                if self.1 && p.silent.is_none() {
                    p.chrome_pid = chrome_pid;
                }
                p.change(Phase::Running);
            }
        })
    }
    pub fn require_reauth(&self) {
        self.with(|p| {
            if p.phase == Phase::Running {
                p.require_reauth();
                p.status = None;
            }
        });
    }
    pub fn update(&self, status: Option<Status>) {
        self.with(|p| p.observe(status, Instant::now()))
    }
    pub fn profile_present(&self, present: bool) {
        self.with(|p| p.saved_profile = self.1 && present);
    }
    pub fn signed_out(&self, success: bool) {
        self.with(|p| {
            if p.phase == Phase::SigningOut {
                p.change(Phase::Closed);
                p.saved_profile = !success;
                p.error = (!success).then_some(Failure::SignOutFailed);
                p.record("sign_out", if success { "ok" } else { "error" });
            }
        });
    }
    pub fn used(&self) {
        self.with(|p| {
            if p.phase == Phase::Running && p.policy == Policy::Full {
                p.full_activity = Some(SystemTime::now());
            }
        });
    }
    pub fn closed(&self, error: Option<Failure>) {
        self.with(|p| {
            if p.phase == Phase::SigningOut || p.error == Some(Failure::SignOutFailed) {
                return;
            }
            if p.phase != Phase::Closed {
                p.record("close", if error.is_some() { "error" } else { "ok" });
            }
            let history = std::mem::take(&mut p.history);
            *p = Panel {
                history,
                saved_profile: p.saved_profile,
                last_ping: p.last_ping,
                error,
                ..Default::default()
            };
        })
    }
    pub fn is_shared(&self) -> bool {
        self.1
    }
    // Read policy and phase under the same lock. Only the typed browser
    // metadata comes from polling. Never cache or expose a mail response here.
    pub fn status(&self) -> Value {
        self.with(|p| {
            let mut reply = match p.phase {
                Phase::Requested => json!({"state":"approval_required"}),
                Phase::Starting => json!({"state":"starting"}),
                Phase::Closed | Phase::Closing | Phase::SigningOut => json!({"state":"closed"}),
                Phase::Running => match &p.status {
                    Some(status) => json!(status),
                    None => json!({"state":"unconfirmed"}),
                },
            };
            reply["access"] = match (p.phase, p.mail_ready(), p.policy) {
                (Phase::Running, true, Policy::Headers) => json!("headers"),
                (Phase::Running, true, _) => json!("read"),
                _ => Value::Null,
            };
            reply["demo"] = json!(false);
            reply["version"] = json!(env!("CARGO_PKG_VERSION"));
            reply["menu"] = json!({"policy":p.policy,"phase":p.phase,"shared":self.1,
                "connected":p.connected()});
            reply
        })
    }
    pub fn authorize(&self, req: &Request) -> Result<Policy, Failure> {
        self.with(|p| {
            if p.phase != Phase::Running || !p.policy.allows(req) {
                return Err(Failure::AccessDenied);
            }
            if matches!(req, Request::Navigate { .. })
                && p.status.as_ref().is_some_and(Status::can_navigate)
            {
                return Ok(p.policy);
            }
            match p.status.as_ref().map(|s| &s.state) {
                Some(State::MailList) => Ok(p.policy),
                Some(State::SignIn) => Err(Failure::SignIn),
                Some(State::OutsideOutlook) => Err(Failure::OutsideOutlook),
                Some(State::OutsideMail) => Err(Failure::OutsideMail),
                Some(State::NetworkError) => Err(Failure::NetworkError),
                Some(State::Unconfirmed) | None => Err(Failure::MailNotReady),
            }
        })
    }
    pub fn history(&self, request: &Request, result: &Result<Value, Failure>) {
        let op = match request {
            Request::List { .. } => "list",
            Request::Search { .. } => "search",
            Request::Navigate { .. } | Request::Folder { .. } => "navigate",
            Request::Folders { .. } => "folders",
            Request::Read { .. } => "read",
            _ => return,
        };
        let outcome = match result {
            Ok(data) if data["code"] == "chat_confirmation_required" => "asked",
            Ok(_) => "ok",
            Err(Failure::AccessDenied | Failure::ReviewDenied | Failure::ReviewExpired) => "denied",
            Err(Failure::Cancelled) => "cancelled",
            Err(_) => "error",
        };
        self.with(|p| p.record(op, outcome))
    }

    #[cfg(test)]
    pub fn test_idle(&self) {
        self.with(|p| p.full_activity = Some(SystemTime::now() - FULL_IDLE));
    }

    #[cfg(test)]
    pub fn test_command(&self, action: &str, policy: Option<Policy>) -> bool {
        let revision = self.revision().to_string();
        let mut payload = json!({"action":action,"revision":revision});
        if let Some(policy) = policy {
            payload["policy"] = json!(policy);
        }
        self.handle(serde_json::from_value(payload).unwrap())["accepted"] == true
    }
}
#[cfg(test)]
mod tests;
