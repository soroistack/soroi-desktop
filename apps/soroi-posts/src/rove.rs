//! A client of `rove mcp`. Claude never talks to Rove itself: the tools in mcp.rs decide which pages
//! open and which text is typed. The click that sends a text is not one of them: the app does it on Enter.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::Duration;

use serde_json::{Value, json};

const SHOW_TRIES: u32 = 60;
const WAKE_TRIES: u32 = 50;
const SPACE: &str = "--space=";
const EMPTY: &str = "about:blank";

pub struct Rove {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    id: u64,
}

impl Drop for Rove {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Rove {
    pub fn connect(command: &[String]) -> Result<Rove, String> {
        let (program, args) = command.split_first().ok_or("No Rove command.")?;
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Cannot start Rove: {e}"))?;
        let stdin = child.stdin.take().ok_or("No pipe to Rove.")?;
        let stdout = BufReader::new(child.stdout.take().ok_or("No pipe to Rove.")?);
        let mut rove = Rove { child, stdin, stdout, id: 0 };
        let info = json!({ "name": "soroi-posts", "title": "Soroi Posts", "version": env!("CARGO_PKG_VERSION") });
        rove.request("initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": info }))?;
        Ok(rove)
    }

    fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.id += 1;
        let msg = json!({ "jsonrpc": "2.0", "id": self.id, "method": method, "params": params });
        writeln!(self.stdin, "{msg}").map_err(|e| format!("Rove closed: {e}"))?;
        let mut line = String::new();
        loop {
            line.clear();
            if self.stdout.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
                return Err("Rove closed.".into());
            }
            let Ok(reply) = serde_json::from_str::<Value>(&line) else { continue };
            if reply["id"] == self.id {
                return match reply["error"]["message"].as_str() {
                    Some(e) => Err(e.to_string()),
                    None => Ok(reply["result"].clone()),
                };
            }
        }
    }

    /// Calls a tool. The answer is its first content block.
    pub fn call(&mut self, tool: &str, args: Value) -> Result<Value, String> {
        let result = self.request("tools/call", json!({ "name": tool, "arguments": args }))?;
        let content = result["content"][0].clone();
        if result["isError"] == true {
            return Err(content["text"].as_str().unwrap_or("Rove could not do it.").to_string());
        }
        Ok(content)
    }
}

/// The brand's own Rove. It shares no logins with the Rove the person uses, so a personal account is never in reach.
pub fn of_brand(command: &[String], space: &str) -> Result<Vec<String>, String> {
    // The name comes from the server and becomes a folder.
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
    if command.is_empty() || !(1..=40).contains(&space.len()) || !space.bytes().all(plain) {
        return Err("This brand has no window in Rove.".into());
    }
    Ok(command.iter().cloned().chain([format!("{SPACE}{space}")]).collect())
}

/// Opens a page in front of the person, only in the window of a brand.
pub fn start(command: &[String], url: &str) -> Result<(), String> {
    let program = command.first().ok_or("No Rove command.")?;
    let space = command.iter().find(|arg| arg.starts_with(SPACE)).ok_or("This brand has no window in Rove.")?;
    let mut opener = Command::new(program)
        .args([space, url])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Cannot open Rove: {e}"))?;
    std::thread::spawn(move || opener.wait());
    Ok(())
}

/// Opens the window of a brand when it is closed. True: it was closed.
pub fn wake(command: &[String]) -> Result<bool, String> {
    let is_open = || Rove::connect(command)?.call("tabs", json!({})).map(|_| ());
    if is_open().is_ok() {
        return Ok(false);
    }
    start(command, EMPTY)?;
    for _ in 0..WAKE_TRIES {
        std::thread::sleep(Duration::from_millis(500));
        if is_open().is_ok() {
            return Ok(true);
        }
    }
    Err("Rove did not open the window of this brand. Update Rove, and check rove://settings.".into())
}

/// Closes the window that `wake` opened, when nothing else was opened in it.
pub fn sleep(command: &[String]) {
    let Ok(mut rove) = Rove::connect(command) else { return };
    if let Ok([(tab, url)]) = tabs(&mut rove).as_deref()
        && url == EMPTY
    {
        let _ = rove.call("close_tab", json!({ "tab": tab }));
    }
}

/// Opens a page in front of the person and gives its tab. Rove's own tools open tabs only in the background.
pub fn show(command: &[String], url: &str) -> Result<i64, String> {
    let mut rove = Rove::connect(command)?;
    let before = tabs(&mut rove)?;
    start(command, url)?;
    let site = crate::mcp::site(url);
    for _ in 0..SHOW_TRIES {
        std::thread::sleep(Duration::from_millis(250));
        let new = tabs(&mut rove)?.into_iter().find(|t| !before.contains(t) && crate::mcp::site(&t.1) == site);
        if let Some((tab, _)) = new {
            return Ok(tab);
        }
    }
    Err("Rove did not open the page.".into())
}

/// Closes a tab that this app opened.
pub fn close(command: &[String], tab: i64) {
    if let Ok(mut rove) = Rove::connect(command) {
        let _ = rove.call("close_tab", json!({ "tab": tab }));
    }
}

/// Id and address of each open web page.
fn tabs(rove: &mut Rove) -> Result<Vec<(i64, String)>, String> {
    let list = rove.call("tabs", json!({}))?;
    Ok(list["text"].as_str().unwrap_or_default().lines().filter_map(tab_line).collect())
}

/// A line of Rove's list: "7 (current) (on the screen): Title | https://…".
fn tab_line(line: &str) -> Option<(i64, String)> {
    let id = line.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()?;
    Some((id, line.rsplit_once(" | ")?.1.to_string()))
}

/// The tab and the address of a page that Rove read: "Tab 7: Title", then "URL: https://…". After a click there is
/// a line about the click before them.
pub fn tab_and_url(page: &str) -> (Option<i64>, Option<&str>) {
    let tab = |line: &str| line.strip_prefix("Tab ")?.split(':').next()?.parse().ok();
    let found = page.lines().zip(page.lines().skip(1)).find_map(|(a, b)| Some((tab(a)?, b.strip_prefix("URL: ")?)));
    (found.map(|f| f.0), found.map(|f| f.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn works_only_in_the_window_of_a_brand() {
        let main = ["rove", "mcp", "--key", "k"].map(String::from);
        assert_eq!(of_brand(&main, "kodu-kute").unwrap().join(" "), "rove mcp --key k --space=kodu-kute");
        for space in ["", "../x", "A", "a b"] {
            assert!(of_brand(&main, space).is_err(), "{space}");
        }
        assert!(start(&main, "https://x.com").is_err(), "never the window with the person's own logins");
    }

    #[test]
    fn reads_the_tab_list() {
        let line = "12 (current) (on the screen): Ask HN: a | b | https://news.ycombinator.com/item?id=1";
        assert_eq!(tab_line(line), Some((12, "https://news.ycombinator.com/item?id=1".into())));
        assert_eq!(tab_line("No web page is open."), None);
    }

    #[test]
    fn finds_the_address_also_after_a_click() {
        for page in
            ["Tab 7: Ask\nURL: https://x.com/a\n\nText", "Clicked Reply.\nTab 7: Ask\nURL: https://x.com/a\n\nText"]
        {
            assert_eq!(tab_and_url(page), (Some(7), Some("https://x.com/a")));
        }
    }
}
