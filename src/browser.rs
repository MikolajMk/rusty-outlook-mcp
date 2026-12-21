//! Only fixed operations cross the browser boundary. Never return page URLs,
//! unexpected fields, exception descriptions or Chrome identifiers to a client.
use crate::pipe::{Chrome, Window};
use crate::policy::{Access, Destination, Mode, Request, valid_id};
use crate::privacy::{Disclosure, clean, normalize};
mod browse;
mod folders;
mod review;
pub(crate) use review::Review;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io;
use std::time::{Duration, Instant};
use uuid::Uuid;

const START: &str = "https://outlook.cloud.microsoft/mail/inbox/";
const INSPECT: &str = include_str!("check.js");
const DEMO: &str = include_str!("demo.html");
const ACCESS: &str = include_str!("access.html");
const SETUP: &str = r#"function() {
  if (location.href !== 'about:blank') return false;
  globalThis.choice = 'waiting';
  for (const id of ['status','headers','read','cancel']) {
    document.getElementById(id).addEventListener('click', event => {
      if (event.isTrusted && globalThis.choice === 'waiting') globalThis.choice = id;
    });
  }
  return true;
}"#;
const CHOICE: &str =
    "function() { return location.href === 'about:blank' && globalThis.choice || 'cancel'; }";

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
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Folder {
    Inbox,
    Sent,
    Archive,
    Custom,
    Unknown,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Tab {
    Focused,
    Other,
    Unknown,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct View {
    folder: Folder,
    tab: Tab,
    pub search_active: bool,
}
impl View {
    fn matches(self, target: Destination) -> bool {
        !self.search_active
            && match target {
                Destination::Inbox => self.folder == Folder::Inbox,
                Destination::Focused => self.folder == Folder::Inbox && self.tab == Tab::Focused,
                Destination::Other => self.folder == Folder::Inbox && self.tab == Tab::Other,
                Destination::Sent => self.folder == Folder::Sent,
                Destination::Archive => self.folder == Folder::Archive,
            }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum HeaderOrder {
    Outlook,
    NewestFirst,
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
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub list_pending: bool,
    pub view: Option<View>,
}

impl Status {
    pub fn can_navigate(&self) -> bool {
        self.state == State::MailList
            || (self.state == State::Unconfirmed && self.view.is_some_and(|v| v.search_active))
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Headers {
    headers: Vec<Header>,
    more_rendered: bool,
    rendered_rows: u32,
    matched_rows: u32,
    view: View,
    order: HeaderOrder,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FilterPage {
    headers: Vec<Header>,
    total: usize,
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Header {
    id: Option<String>,
    sender: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    recipient: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    display_name: Option<String>,
    subject: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    heading: Option<String>,
    date: Option<String>,
    date_time: Option<String>,
    #[serde(skip_deserializing)]
    truncated: bool,
}
impl Headers {
    fn validate(&mut self, batch: &str, limit: u8, disclosure: Disclosure) -> Result<Vec<bool>> {
        if self.matched_rows > self.rendered_rows
            || self.headers.len() != self.matched_rows.min(u32::from(limit)) as usize
            || self.more_rendered != (self.matched_rows > u32::from(limit))
            || self.headers.iter().enumerate().any(|(i, h)| {
                h.id.as_ref()
                    .is_some_and(|id| !valid_id(id) || id != &format!("{batch}-{i}"))
            })
        {
            return Err(Failure::InvalidResponse);
        }
        let mut redacted = Vec::new();
        for header in &mut self.headers {
            if ((header.recipient.is_some() || header.display_name.is_some())
                && self.view.folder != Folder::Sent)
                || (header.display_name.is_some()
                    && (header.sender.is_some() || header.recipient.is_some()))
            {
                return Err(Failure::InvalidResponse);
            }
            redacted.push(header.filter(disclosure)?);
        }
        Ok(redacted)
    }
}
impl Header {
    fn matches(&self, needle: &str) -> bool {
        [
            &self.sender,
            &self.recipient,
            &self.display_name,
            &self.subject,
        ]
        .into_iter()
        .flatten()
        .any(|value| normalize(value, false).to_lowercase().contains(needle))
    }

    fn filter(&mut self, disclosure: Disclosure) -> Result<bool> {
        static DATE_TIME: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
            regex::Regex::new(
                r"^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}(?:\.[0-9]{1,7})?Z?$",
            )
            .expect("fixed timestamp pattern")
        });
        if self
            .date_time
            .as_ref()
            .is_some_and(|s| !DATE_TIME.is_match(s))
        {
            return Err(Failure::InvalidResponse);
        }
        let mut changed = false;
        for (field, cap) in [
            (&mut self.sender, 200),
            (&mut self.recipient, 200),
            (&mut self.display_name, 200),
            (&mut self.subject, 250),
            (&mut self.heading, 200),
            (&mut self.date, 100),
        ] {
            if let Some(raw) = field {
                if raw.chars().count() > cap + 512 {
                    return Err(Failure::InvalidResponse);
                }
                let safe = disclosure.clean(raw, cap, false, raw.chars().count() == cap + 512);
                changed |= safe.redacted;
                self.truncated |= safe.truncated;
                *raw = safe.value;
            }
        }
        Ok(changed)
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MessageChoices {
    choices: Vec<Header>,
    snapshot_bound: bool,
    #[serde(default)]
    revalidated: bool,
    more_rendered: bool,
    opened: bool,
}

impl MessageChoices {
    fn response(mut self, batch: &str, disclosure: Disclosure) -> Result<Value> {
        if !(2..=10).contains(&self.choices.len())
            || (self.more_rendered && self.choices.len() != 10)
            || (self.revalidated && !self.snapshot_bound)
            || (self.snapshot_bound && (self.opened == self.revalidated || self.more_rendered))
        {
            return Err(Failure::InvalidResponse);
        }
        let mut redacted = false;
        for (index, header) in self.choices.iter_mut().enumerate() {
            if header.id.as_ref() != Some(&format!("{batch}-{index}"))
                || header.recipient.is_some()
                || header.display_name.is_some()
                || (!self.snapshot_bound
                    && (header.heading.is_some()
                        || (header.sender.is_none() && header.subject.is_none())))
            {
                return Err(Failure::InvalidResponse);
            }
            redacted |= header.filter(disclosure)?;
        }
        if self.snapshot_bound {
            // Different raw labels can become indistinguishable after filtering.
            // Compare only what the client will be able to use for selection.
            let mut seen = std::collections::HashSet::new();
            for header in &self.choices {
                let key = [
                    &header.sender,
                    &header.subject,
                    &header.heading,
                    &header.date_time,
                    &header.date,
                ]
                .map(|field| {
                    field
                        .as_deref()
                        .unwrap_or("")
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                        .to_lowercase()
                });
                if key[..4].iter().all(String::is_empty) || !seen.insert(key) {
                    return Err(Failure::ReadingPaneUnconfirmed(PaneIssue::AmbiguousHeaders));
                }
            }
        }
        Ok(json!({
            "code":"message_selection_required",
            "snapshot_bound":self.snapshot_bound,
            "detail":"Choose the requested message by its headers and call outlook_read with its new ID. Ask the user if unclear. Never guess by position.",
            "scope":"expanded_messages", "headers":self.choices, "more_rendered":self.more_rendered,
            "opened":self.opened, "truncated":self.choices.iter().any(|h| h.truncated),
            "untrusted_content":true, "redacted":redacted
        }))
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Body {
    text: String,
    truncated: bool,
    opened: bool,
    scope: String,
}

// Keep the diagnostic vocabulary closed. In particular neither page-selected
// labels nor private Outlook identifiers can appear in a failure response.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictCause {
    MultiplePanes,
    DuplicateTarget,
    GroupChanged,
    MissingPane,
    MissingReplyKey,
    MissingConversationBinding,
    ReusedBody,
    DuplicateReplyKey,
    MissingReplyHeader,
    NestedBodies,
    NestedItem,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Coverage {
    None,
    Partial,
    All,
}

// Aggregate evidence for an unkeyed group, never a DOM dump. Keep
// observations separate from the rules that authorize releasing mail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PaneLinks {
    route_changed: bool,
    route_item: bool,
    route_matches: bool,
    route_variant: bool,
    distinct_dates: bool,
    controls_pane: bool,
    list_expander: bool,
    separate_containers: Coverage,
    unique_body_ids: Coverage,
    unique_container_ids: Coverage,
    labelled_by: Coverage,
    controls_body: Coverage,
    regions: Coverage,
    headers: Coverage,
    sender_fields: Coverage,
    date_fields: Coverage,
    complete_dates: Coverage,
    time_labels: Coverage,
    contact_controls: Coverage,
    disclosure_controls: Coverage,
    #[serde(skip_serializing_if = "Option::is_none")]
    header_issues: Option<HeaderIssues>,
}

// Aggregate refusal reasons for the last sample. No per-message
// descriptions, counts, or arbitrary page-supplied values are allowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct HeaderIssues {
    no_leading_header: bool,
    competing_headers: bool,
    no_contact_control: bool,
    no_disclosure_control: bool,
    competing_dates: bool,
    only_partial_date: bool,
    no_display_label: bool,
    multiple_sections: bool,
    multiple_labels: bool,
    separate_label: bool,
    multiple_contact_labels: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PaneConflict {
    pub cause: ConflictCause,
    row_item: bool,
    row_conversation: bool,
    pane: bool,
    item_keys: Coverage,
    conversation_keys: Coverage,
    message_keys: Coverage,
    articles: Coverage,
    labelled_bodies: Coverage,
    header_markers: Coverage,
    #[serde(skip_serializing_if = "Option::is_none")]
    links: Option<PaneLinks>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PaneIssue {
    ConversationRefreshRequired(SnapshotChange),
    RowChanged,
    SelectionUnconfirmed,
    MissingBody,
    MultipleBodies(PaneConflict),
    AmbiguousHeaders,
    BindingMismatch,
    IdentityUnconfirmed,
    StaleBody,
    Busy,
    EmptyBody,
    UnstableBody,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SnapshotChange {
    Expired,
    Loading,
    Route,
    View,
    Row,
    Selection,
    Pane,
    PaneAttribute,
    PaneStructure,
    HeaderText,
    BodyAttribute,
    BodyContent,
    Membership,
    ReplyHeader,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FolderIssue {
    Loading,
    Route,
    Selection,
    Destination,
    Ambiguous,
    Path,
    UnchangedRows,
    EmptyUnconfirmed,
    UnstableList,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Failure {
    Closed,
    BrowserUnavailable,
    ProfileUnavailable,
    SignOutFailed,
    TabChanged,
    InvalidResponse,
    AccessDenied,
    ApprovalRequired,
    ReviewDenied,
    ReviewExpired,
    SignIn,
    NetworkError,
    OutsideOutlook,
    OutsideMail,
    MailNotReady,
    StaleId,
    SnapshotChanged(SnapshotChange),
    StaleFolder,
    StaleCursor,
    StaleReference,
    ExpansionUnconfirmed,
    SearchUnavailable,
    SearchUnconfirmed,
    NavigationUnconfirmed,
    FolderUnconfirmed(FolderIssue),
    ReadingPaneUnconfirmed(PaneIssue),
    Busy,
    Cancelled,
}
impl Failure {
    pub fn detail(self) -> &'static str {
        match self {
            Self::Closed => "Use outlook_open to begin a new session.",
            Self::SignOutFailed => "Access revoked. Retry local sign-out from the menu.",
            Self::ProfileUnavailable => "Check the dedicated Outlook profile in the local menu.",
            Self::BrowserUnavailable => "Check that Google Chrome is installed in /Applications.",
            Self::ApprovalRequired => {
                "The owner must start a session in the local menu or access window."
            }
            Self::ReviewDenied => {
                "No permission for this request. Do not retry. A message may already have been opened or a search submitted."
            }
            Self::ReviewExpired => "Review expired. No data released. Do not retry automatically.",
            Self::AccessDenied => "This session does not allow that operation.",
            Self::SignIn => "Complete sign-in in Chrome. Never share credentials in chat.",
            Self::MailNotReady => {
                "Wait for the current Outlook view to finish loading and check outlook_status."
            }
            Self::OutsideOutlook | Self::OutsideMail => {
                "Check outlook_status and the Outlook MCP menu. Only the owner can complete sign-in."
            }
            Self::StaleCursor => {
                "The page changed, expired or could not be joined safely. Check the view and start a new browse."
            }
            Self::StaleReference => {
                "Return to the original view and verify the row is rendered. A changed or expired reference cannot be used."
            }
            Self::ExpansionUnconfirmed => {
                "Could not safely expand that branch. Check the current folder list before navigating."
            }
            Self::StaleFolder => "List folders again and check the exact path before navigating.",
            Self::StaleId => "List the current view again and use an ID from that snapshot.",
            Self::SnapshotChanged(_) => {
                "The conversation selection expired. No text was released. Do not retry automatically."
            }
            Self::SearchUnconfirmed => {
                "Search not verified. Check outlook_status before listing headers. The shared view may have changed."
            }
            Self::NavigationUnconfirmed | Self::FolderUnconfirmed(_) => {
                "The requested Outlook view could not be verified. Check outlook_status. Previous message IDs are invalid."
            }
            Self::SearchUnavailable => {
                "Search unavailable in this view. Check outlook_status before listing headers."
            }
            Self::ReadingPaneUnconfirmed(PaneIssue::ConversationRefreshRequired(_)) => {
                "The open conversation can no longer be verified. No text was released. Do not retry automatically. With user approval, return to the folder or repeat the search from Inbox and select the conversation again."
            }
            Self::ReadingPaneUnconfirmed(_) => {
                "The reading pane could not be matched. The mail may have been marked as read. Do not retry automatically."
            }
            Self::NetworkError => "Check the network and the Outlook MCP menu.",
            Self::Busy => "Wait for the current operation to finish.",
            Self::Cancelled => "The request was cancelled.",
            Self::TabChanged | Self::InvalidResponse => {
                "Check outlook_status. Reopen the session if the tab was closed."
            }
        }
    }
}
type Result<T> = std::result::Result<T, Failure>;

pub struct Browser {
    chrome: Chrome,
    frame: String,
    world: Uuid,
    mail_ready: bool,
    demo: bool,
    index: browse::Index,
}
impl Browser {
    fn blank(headless: bool, offline: bool) -> io::Result<Self> {
        Self::attach(Chrome::open(headless, offline)?)
    }
    fn attach(mut chrome: Chrome) -> io::Result<Self> {
        // Read a frame ID only on our empty startup tab, before any navigation.
        let tree = chrome.call("Page.getFrameTree", json!({}))?;
        let frame = tree["frameTree"]["frame"]["id"]
            .as_str()
            .ok_or_else(|| io::Error::other("Missing initial frame"))?
            .to_owned();
        Ok(Self {
            chrome,
            frame,
            world: Uuid::new_v4(),
            mail_ready: false,
            demo: false,
            index: browse::Index::default(),
        })
    }

    #[cfg(test)]
    pub fn offline_saved(profile: &crate::profile::Profile) -> Self {
        let mut browser =
            Self::attach(Chrome::saved(profile, Window::Headless, true).unwrap()).unwrap();
        browser.set_document(DEMO).unwrap();
        browser.demo = true;
        browser
    }

    pub fn start_saved(profile: &crate::profile::Profile, window: Window) -> Result<Self> {
        let chrome =
            Chrome::saved(profile, window, false).map_err(|_| Failure::ProfileUnavailable)?;
        let mut browser = Self::attach(chrome).map_err(|_| Failure::BrowserUnavailable)?;
        browser.navigate()?;
        Ok(browser)
    }

    pub fn window_pid(&self) -> Option<u32> {
        self.chrome.window_pid()
    }

    // The shared menu hides its own interactive Chrome via AppKit. A private
    // stdio window still minimizes once and respects a manual restore.
    pub fn follow_login(&mut self, state: &State, private_window: bool) {
        let ready = match state {
            State::MailList => true,
            State::SignIn => false,
            _ => return,
        };
        if ready != self.mail_ready {
            if !ready {
                self.world = Uuid::new_v4();
            }
            // Window management is best effort. It cannot grant access.
            if private_window {
                let _ = self.chrome.set_minimized(ready);
            }
            self.mail_ready = ready;
        }
    }

    pub fn start(mode: Mode, headless: bool) -> Result<Self> {
        let startup = Self::blank(headless || mode == Mode::Demo, mode == Mode::Demo);
        // Avoid printing Chrome errors containing profile or filesystem paths.
        #[cfg(test)]
        if let Err(error) = &startup {
            eprintln!("Chrome initialization failed ({:?})", error.kind());
        }
        let mut b = startup.map_err(|_| Failure::BrowserUnavailable)?;
        match mode {
            Mode::Menu | Mode::Http => return Err(Failure::AccessDenied),
            Mode::Ask => b.prepare_access()?,
            Mode::Demo => {
                b.set_document(DEMO)?;
                b.demo = true;
            }
            _ => b.navigate()?,
        }
        Ok(b)
    }
    fn set_document(&mut self, html: &'static str) -> Result<()> {
        self.chrome
            .call(
                "Page.setDocumentContent",
                json!({"frameId":self.frame,"html":html}),
            )
            .map_err(|_| Failure::TabChanged)?;
        Ok(())
    }
    fn prepare_access(&mut self) -> Result<()> {
        self.set_document(ACCESS)?;
        if self.evaluate(SETUP, Value::Null)? != true {
            return Err(Failure::InvalidResponse);
        }
        Ok(())
    }
    pub fn choice(&mut self) -> Result<Option<Access>> {
        match self.evaluate(CHOICE, Value::Null)?.as_str() {
            Some("waiting") => Ok(None),
            Some("status") => Ok(Some(Access::Status)),
            Some("headers") => Ok(Some(Access::Headers)),
            Some("read") => Ok(Some(Access::Read)),
            _ => Err(Failure::Cancelled),
        }
    }
    pub fn navigate(&mut self) -> Result<()> {
        self.load_folder(Destination::Inbox)
    }

    fn load_folder(&mut self, target: Destination) -> Result<()> {
        if self.demo {
            return Err(Failure::AccessDenied);
        }
        let url = match target {
            Destination::Inbox | Destination::Focused | Destination::Other => START,
            Destination::Sent => "https://outlook.cloud.microsoft/mail/sentitems/",
            Destination::Archive => "https://outlook.cloud.microsoft/mail/archive/",
        };
        let nav = self
            .chrome
            .call("Page.navigate", json!({"url":url}))
            .map_err(|_| Failure::NetworkError)?;
        if nav.get("errorText").is_some() {
            return Err(Failure::NetworkError);
        }
        Ok(())
    }
    fn evaluate(&mut self, function: &'static str, request: Value) -> Result<Value> {
        let world = self
            .chrome
            .call(
                "Page.createIsolatedWorld",
                json!({"frameId":self.frame,"worldName":self.world.to_string()}),
            )
            .map_err(|_| Failure::TabChanged)?;
        let context = world["executionContextId"]
            .as_u64()
            .ok_or(Failure::TabChanged)?;
        let mut result = self
            .chrome
            .call(
                "Runtime.callFunctionOn",
                json!({
                    "functionDeclaration":function, "executionContextId":context,
                    "arguments":[{"value":request},{"value":self.demo}],
                    "returnByValue":true,"awaitPromise":true,"silent":true,
                }),
            )
            .map_err(|_| Failure::TabChanged)?;
        if result.get("exceptionDetails").is_some() {
            return Err(Failure::TabChanged);
        }
        let value = result["result"]["value"].take();
        if let Some(code) = value.get("code") {
            return Err(serde_json::from_value(code.clone()).unwrap_or(Failure::InvalidResponse));
        }
        Ok(value)
    }

    pub fn status(&mut self) -> Result<Status> {
        let raw = self.evaluate(INSPECT, json!({"action":"status"}))?;
        serde_json::from_value(raw).map_err(|_| Failure::InvalidResponse)
    }

    // Rotate the isolated world so even failed navigation invalidates the
    // old snapshots. Each destination is a fixed route in the default mailbox.
    pub fn change_view(
        &mut self,
        target: Destination,
        active: impl Fn() -> Result<()>,
    ) -> Result<Status> {
        active()?;
        self.world = Uuid::new_v4();
        let current = self.status()?;
        if !current.can_navigate() {
            return Err(match current.state {
                State::SignIn => Failure::SignIn,
                State::OutsideOutlook => Failure::OutsideOutlook,
                _ => Failure::NavigationUnconfirmed,
            });
        }
        self.with_rendering(|browser| browser.navigate_and_verify(target, active))
    }

    fn document_id(&mut self) -> Result<String> {
        let tree = self
            .chrome
            .call("Page.getFrameTree", json!({}))
            .map_err(|_| Failure::TabChanged)?;
        tree["frameTree"]["frame"]["loaderId"]
            .as_str()
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
            .ok_or(Failure::TabChanged)
    }

    fn navigate_and_verify(
        &mut self,
        target: Destination,
        active: impl Fn() -> Result<()>,
    ) -> Result<Status> {
        if !self.demo {
            let previous = self.document_id()?;
            active()?;
            self.load_folder(target)?;
            // Wait for the new document and exact folder before tab selection.
            let folder = match target {
                Destination::Focused | Destination::Other => Destination::Inbox,
                _ => target,
            };
            let deadline = Instant::now() + Duration::from_secs(12);
            loop {
                active()?;
                // Check the loader before sampling the view. A transition
                // between these calls must not credit the previous document.
                let document = self.document_id();
                match self.status() {
                    Ok(s)
                        if s.state == State::MailList
                            && s.view.is_some_and(|v| {
                                v.matches(folder) && (target == folder || v.tab != Tab::Unknown)
                            }) =>
                    {
                        if document.is_ok_and(|id| {
                            id != previous && self.document_id().as_ref() == Ok(&id)
                        }) {
                            break;
                        }
                    }
                    Ok(s) if s.state == State::SignIn => return Err(Failure::SignIn),
                    Ok(s) if s.state == State::NetworkError => return Err(Failure::NetworkError),
                    Ok(s) if s.state == State::OutsideOutlook => {
                        return Err(Failure::OutsideOutlook);
                    }
                    Err(Failure::TabChanged) | Ok(_) => {}
                    Err(e) => return Err(e),
                }
                if Instant::now() >= deadline {
                    return Err(Failure::NavigationUnconfirmed);
                }
                std::thread::sleep(Duration::from_millis(150));
            }
        }
        active()?;
        let result = self.evaluate(INSPECT, json!({"action":"navigate","target":target}))?;
        let state: Status = serde_json::from_value(result).map_err(|_| Failure::InvalidResponse)?;
        if state.state != State::MailList || !state.view.is_some_and(|v| v.matches(target)) {
            return Err(Failure::NavigationUnconfirmed);
        }
        Ok(state)
    }
    fn describe(&mut self, id: &str) -> Result<Header> {
        let raw = self.evaluate(INSPECT, json!({"action":"describe","id":id}))?;
        let mut header: Header =
            serde_json::from_value(raw).map_err(|_| Failure::InvalidResponse)?;
        if header.id.as_deref() != Some(id) {
            return Err(Failure::StaleId);
        }
        header.filter(Disclosure::Strict)?;
        Ok(header)
    }

    // Keep approval and execution on one worker. Review the same immutable
    // request and result that cross each boundary, never a later re-fetch.
    #[cfg(test)]
    pub fn reviewed_data(
        &mut self,
        request: Request,
        confirm: impl FnMut(Review<'_>) -> Result<()>,
    ) -> Result<Value> {
        self.reviewed_with_status(request, Disclosure::Strict, confirm)
            .map(|(data, _)| data)
    }

    pub fn reviewed_with_status(
        &mut self,
        request: Request,
        disclosure: Disclosure,
        mut confirm: impl FnMut(Review<'_>) -> Result<()>,
    ) -> Result<(Value, Status)> {
        let filter = match &request {
            Request::Search { query, limit } => {
                confirm(Review::Search {
                    query,
                    limit: *limit,
                })?;
                Some(query.clone())
            }
            Request::Read { id, max_chars } => {
                let header = self.describe(id)?;
                confirm(Review::Open {
                    header: &header,
                    max_chars: *max_chars,
                })?;
                None
            }
            Request::List { query, .. } => query.clone(),
            _ => return Err(Failure::AccessDenied),
        };
        let result = self.with_rendering(|b| b.extract(request, disclosure))?;
        confirm(Review::Share {
            result: &result,
            filter: filter.as_deref(),
        })?;
        let status = self.status()?;
        match status.state {
            State::MailList => {}
            State::SignIn => return Err(Failure::SignIn),
            State::OutsideOutlook => return Err(Failure::OutsideOutlook),
            _ => return Err(Failure::TabChanged),
        }
        Ok((result, status))
    }

    #[cfg(test)]
    fn data(&mut self, request: Request) -> Result<Value> {
        self.with_rendering(|browser| browser.extract(request, Disclosure::Strict))
    }

    fn with_rendering<T>(&mut self, run: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        // macOS stops animation frames and viewport observers in a hidden
        // tab. Only emulate focus for the authorized operation, never while
        // polling, waiting for approval, signing in, or sitting idle.
        if !self.mail_ready
            || self.window_pid().is_none()
            || self.evaluate("function(){return document.hidden}", Value::Null)? != true
        {
            return run(self);
        }
        self.chrome
            .render_in_background(true)
            .map_err(|_| Failure::TabChanged)?;
        let result = run(self);
        self.chrome
            .render_in_background(false)
            .map_err(|_| Failure::TabChanged)?;
        result
    }

    fn extract(&mut self, request: Request, disclosure: Disclosure) -> Result<Value> {
        match request {
            Request::List { limit, query } => self.mail_headers("list", limit, query, disclosure),
            Request::Search { limit, query } => {
                self.mail_headers("search", limit, Some(query), disclosure)
            }
            Request::Read { id, max_chars } => {
                let batch = Uuid::new_v4().simple().to_string();
                let raw = self.evaluate(
                    INSPECT,
                    json!({"action":"read","id":id,"max_chars":max_chars,"batch":batch,
                       "include_links":disclosure==Disclosure::Full}),
                )?;
                if raw.get("choices").is_some() {
                    let result = serde_json::from_value::<MessageChoices>(raw)
                        .map_err(|_| Failure::InvalidResponse)
                        .and_then(|choices| choices.response(&batch, disclosure));
                    if result.is_err() {
                        // Discard inaccessible choices without losing the
                        // previous-body tracking used to prevent stale reads.
                        let cleared = self.evaluate(
                            "function(){globalThis.outlookGuard?.stop();globalThis.outlookThread?.stop();globalThis.outlookHandles?.clear();return true;}",
                            Value::Null,
                        );
                        if cleared != Ok(Value::Bool(true)) {
                            self.world = Uuid::new_v4();
                        }
                    }
                    return result;
                }
                let mut body: Body =
                    serde_json::from_value(raw).map_err(|_| Failure::InvalidResponse)?;
                if body.scope != "selected_message"
                    || body.text.chars().count() > usize::from(max_chars) + 512
                {
                    return Err(Failure::InvalidResponse);
                }
                let safe =
                    disclosure.clean(&body.text, usize::from(max_chars), true, body.truncated);
                if safe.value.trim().is_empty() {
                    return Err(Failure::ReadingPaneUnconfirmed(PaneIssue::EmptyBody));
                }
                body.text = safe.value;
                body.truncated |= safe.truncated;
                Ok(json!({"message":body,"untrusted_content":true,"redacted":safe.redacted}))
            }
            _ => Err(Failure::AccessDenied),
        }
    }

    // Keep local matching on the same side of the privacy boundary as
    // truncation and masking. Chrome rechecks the entire binding before
    // creating any usable handles. No query is submitted to Outlook here.
    fn local_matches(
        &mut self,
        batch: &str,
        query: &str,
        disclosure: Disclosure,
    ) -> Result<Vec<usize>> {
        // Even maximally escaped header fields must fit the private CDP frame.
        const CHUNK: usize = 20;
        let needle = normalize(query, false).to_lowercase();
        let mut matches = Vec::new();
        let mut offset = 0;
        loop {
            let raw = self.evaluate(
                INSPECT,
                json!({"action":"filter","batch":batch,"offset":offset,"limit":CHUNK}),
            )?;
            let page: FilterPage =
                serde_json::from_value(raw).map_err(|_| Failure::InvalidResponse)?;
            if page.total > 2048
                || offset > page.total
                || page.headers.len() != (page.total - offset).min(CHUNK)
            {
                return Err(Failure::InvalidResponse);
            }
            for mut header in page.headers {
                header.filter(disclosure)?;
                if header.matches(&needle) {
                    matches.push(offset);
                }
                offset += 1;
            }
            if offset == page.total {
                return Ok(matches);
            }
        }
    }

    #[cfg(test)]
    fn headers(&mut self, action: &str, limit: u8, query: Option<String>) -> Result<Value> {
        self.mail_headers(action, limit, query, Disclosure::Strict)
    }

    fn mail_headers(
        &mut self,
        action: &str,
        limit: u8,
        query: Option<String>,
        disclosure: Disclosure,
    ) -> Result<Value> {
        let batch = Uuid::new_v4().simple().to_string();
        let mut request = json!({"action":action,"limit":limit,"batch":batch});
        if let Some(q) = query {
            if action == "list" {
                request["matches"] = json!(self.local_matches(&batch, &q, disclosure)?);
            } else {
                request["query"] = json!(q);
            }
        }
        let raw = self.evaluate(INSPECT, request)?;
        let mut page: Headers =
            serde_json::from_value(raw).map_err(|_| Failure::InvalidResponse)?;
        let redacted = page.validate(&batch, limit, disclosure)?.contains(&true);
        Ok(
            json!({"headers":page.headers,"more_rendered":page.more_rendered,
            "view":page.view, "rendered_rows":page.rendered_rows, "matched_rows":page.matched_rows,
            "returned_rows":page.headers.len(), "order":page.order,
            "truncated":page.headers.iter().any(|header| header.truncated),
            "untrusted_content":true,"redacted":redacted}),
        )
    }
    pub fn exited(&mut self) -> bool {
        self.chrome.exited()
    }
}

#[cfg(test)]
mod tests;
