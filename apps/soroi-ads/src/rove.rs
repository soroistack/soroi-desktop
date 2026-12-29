//! A client of `rove mcp`. Claude never talks to Rove itself: the tools in mcp.rs decide which pages
//! open and which text is typed.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};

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
        let info = json!({ "name": "soroi-ads", "title": "Soroi Ads", "version": env!("CARGO_PKG_VERSION") });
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

/// Whether Rove is open and lets this login in.
pub fn check(command: &[String]) -> Result<(), String> {
    Rove::connect(command)?.call("tabs", json!({})).map(|_| ())
}

/// The tab and the address at the top of a page that Rove read: "Tab 7: Title", then "URL: https://…".
pub fn tab_and_url(page: &str) -> (Option<i64>, Option<&str>) {
    let mut lines = page.lines();
    let tab = lines.next().and_then(|l| l.strip_prefix("Tab ")?.split(':').next()?.parse().ok());
    (tab, lines.next().and_then(|l| l.strip_prefix("URL: ")))
}
