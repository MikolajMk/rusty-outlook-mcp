//! A fresh, offline window for one decision. Outlook and the MCP client
//! have no API to answer it. The payload is transported as a CDP value.
use super::{Browser, Failure, Header, Result};
use serde::Serialize;
use serde_json::Value;
use std::time::{Duration, Instant};

const PAGE: &str = include_str!("../review.html");
const RENDER: &str = include_str!("../review.js");
const DECISION: &str = r#"function() {
  if (location.href !== 'about:blank') return 'deny';
  const decision = globalThis.outlookDecision;
  if (decision !== 'waiting') globalThis.outlookDecision = 'deny';
  return decision || 'deny';
}"#;
const WINDOW: Duration = Duration::from_secs(20);
const PREVIEW: Duration = Duration::from_secs(45);

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Review<'a> {
    Search {
        query: &'a str,
        limit: u8,
    },
    Open {
        header: &'a Header,
        max_chars: u16,
    },
    Share {
        result: &'a Value,
        filter: Option<&'a str>,
    },
}

impl Review<'_> {
    fn timeout(&self) -> Duration {
        match self {
            Self::Share { .. } => PREVIEW,
            _ => WINDOW,
        }
    }

    fn display(&self, headless: bool, single: bool) -> Result<Browser> {
        let mut window = Browser::blank(headless, true).map_err(|_| Failure::BrowserUnavailable)?;
        window.set_document(PAGE)?;
        let payload = serde_json::to_value(self).map_err(|_| Failure::InvalidResponse)?;
        if window.evaluate(
            RENDER,
            serde_json::json!({"review":payload, "seconds":self.timeout().as_secs(),"single":single}),
        )? != true
        {
            return Err(Failure::ReviewDenied);
        }
        Ok(window)
    }

    pub(crate) fn confirm(self, single: bool, active: impl Fn() -> Result<()>) -> Result<()> {
        active()?;
        let mut window = self.display(false, single)?;
        wait_for_owner(&mut window, Instant::now() + self.timeout(), active)
    }
}

fn wait_for_owner(
    window: &mut Browser,
    until: Instant,
    active: impl Fn() -> Result<()>,
) -> Result<()> {
    loop {
        active()?;
        let decision = window
            .evaluate(DECISION, Value::Null)
            .map_err(|_| Failure::ReviewDenied)?;
        if Instant::now() >= until {
            return Err(Failure::ReviewExpired);
        }
        match decision.as_str() {
            Some("allow") => return active(),
            Some("waiting") => std::thread::sleep(Duration::from_millis(125)),
            _ => return Err(Failure::ReviewDenied),
        }
    }
}

#[cfg(test)]
mod tests;
