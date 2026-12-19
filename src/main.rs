#![deny(unsafe_op_in_unsafe_fn)]
mod browser;
mod mcp;
mod menu;
mod pipe;
mod policy;
mod privacy;
mod profile;
mod session;

use browser::{Browser, State};
use policy::Mode;
use std::io;
use std::time::{Duration, Instant};

const HELP: &str = "rusty-outlook-mcp
  http init               create a private local access token if missing
  http                    shared menu-controlled MCP on 127.0.0.1:40617/mcp
  stdio                   status-only MCP server
  stdio --menu            use the bundled macOS menu to control a session
  stdio --ask-access      choose access locally for each new session
  stdio --allow-headers   review visible headers locally, no server search
  stdio --demo            isolated headless Chrome with fictional mail
  probe                   interactively check Outlook Web for up to 10 minutes
  smoke                   verify reachability of Microsoft sign-in
  demo                    check the offline fixture and exit";

fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["http", "init"] => mcp::http::init(),
        ["http"] => mcp::http::serve(),
        ["stdio"] => mcp::serve(Mode::Status),
        ["stdio", "--menu"] => mcp::serve(Mode::Menu),
        ["stdio", "--ask-access"] => mcp::serve(Mode::Ask),
        ["stdio", "--allow-headers"] => mcp::serve(Mode::Headers),
        ["stdio", "--demo"] => mcp::serve(Mode::Demo),
        ["probe"] => probe(false, false),
        ["smoke"] => probe(true, false),
        ["demo"] => probe(true, true),
        ["--version"] => {
            println!("outlook-mcp {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        ["--help"] | ["-h"] => {
            println!("{HELP}");
            Ok(())
        }
        _ => Err(io::Error::other(HELP)),
    }
}

fn probe(headless: bool, demo: bool) -> io::Result<()> {
    let mode = if demo { Mode::Demo } else { Mode::Status };
    let mut browser = Browser::start(mode, headless).map_err(|e| io::Error::other(e.detail()))?;
    let deadline = Instant::now() + Duration::from_secs(if headless { 30 } else { 600 });
    let mut last = None;
    let mut errors = 0;
    while Instant::now() < deadline && !browser.exited() {
        let status = match browser.status() {
            Ok(s) => {
                errors = 0;
                s
            }
            Err(_) if errors < 3 => {
                errors += 1;
                std::thread::sleep(Duration::from_millis(500));
                continue;
            }
            Err(e) => return Err(io::Error::other(e.detail())),
        };
        if Some(&status) != last.as_ref() {
            println!("{}", serde_json::to_string(&status)?);
        }
        if status.state == State::MailList
            && (demo || last.as_ref() == Some(&status))
            && status.rendered_rows > 0
        {
            return Ok(());
        }
        if headless && !demo && status.state == State::SignIn {
            return Ok(());
        }
        last = Some(status);
        std::thread::sleep(Duration::from_secs(1));
    }
    Err(io::Error::other(
        "Test ended without confirming visible mail rows",
    ))
}
