mod browser;
mod mcp;
use browser::{Browser, State};
use std::io;
use std::time::{Duration, Instant};

fn main() -> io::Result<()> {
    match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [cmd] if cmd == "stdio" => mcp::serve(false),
        [cmd, flag] if cmd == "stdio" && flag == "--allow-headers" => mcp::serve(true),
        [cmd] if cmd == "smoke" => probe(true),
        [cmd] if cmd == "probe" => probe(false),
        _ => Err(io::Error::other(
            "Usage: outlook-mcp probe | smoke | stdio [--allow-headers]",
        )),
    }
}

fn probe(headless: bool) -> io::Result<()> {
    let mut browser = Browser::start(headless)?;
    let start = Instant::now();
    let mut last = None;
    let mut errors = 0;
    while start.elapsed() < Duration::from_secs(if headless { 30 } else { 600 })
        && !browser.exited()
    {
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
            Err(e) => return Err(e),
        };
        if Some(&status) != last.as_ref() {
            println!("{}", serde_json::to_string(&status)?);
        }
        if status.state == State::MailList
            && last.as_ref() == Some(&status)
            && status.rendered_rows > 0
        {
            return Ok(());
        }
        if headless && status.state == State::SignIn {
            return Ok(());
        }
        last = Some(status);
        std::thread::sleep(Duration::from_secs(1));
    }
    Err(io::Error::other(
        "Test ended without confirming visible mail rows",
    ))
}
