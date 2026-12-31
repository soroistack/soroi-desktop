#[macro_use]
extern crate soroi_desktop_report;

mod apps;
mod settings;
mod tools;
mod video;

use std::io::{BufRead, Write};

use serde_json::{Value, json};

const ERRORS_DSN: &str = "https://ad5c127a1de23b6c7109df48307a6637@monitor.soroi.dev/desktop-mcp";

const USAGE: &str = "usage: soroi-mcp

An MCP server over stdin and stdout. It gives any AI app that speaks MCP the tools of the
Soroi Desktop apps that are installed: find files with Burrow, disk usage with Headroom,
updates with Upkeep, tasks in Dispatch, frames and subtitles of videos for Matinee, and more.
Apps that are not installed add no tools.

Add it to Claude Code:
  claude mcp add --scope user soroi-desktop -- soroi-mcp

Add it to Claude Desktop, in claude_desktop_config.json:
  \"mcpServers\": { \"soroi-desktop\": { \"command\": \"soroi-mcp\" } }

Add it to Codex:
  codex mcp add soroi-desktop -- soroi-mcp

Other apps: add a stdio server with the command soroi-mcp.";

/// The newest MCP version this server knows. A client that asks for another one gets this.
const PROTOCOL: &str = "2025-06-18";

const INSTRUCTIONS: &str = "Tools of the Soroi Desktop apps on this computer. Each tool name starts \
with its app. Tools that open a window show it on the person's screen. Ask before you move files \
to the trash.";

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("-h" | "--help") => println!("{USAGE}"),
        Some("-V" | "--version") => println!("soroi-mcp {}", env!("CARGO_PKG_VERSION")),
        Some(a) => {
            eprintln!("soroi-mcp: unknown argument {a}\n\n{USAGE}");
            std::process::exit(2);
        }
        None => {
            let version = env!("CARGO_PKG_VERSION");
            soroi_desktop_report::init("soroi-mcp", ERRORS_DSN, version, settings::crash_reports());
            serve();
        }
    }
}

/// One JSON-RPC message per line, as the MCP stdio transport says.
fn serve() {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(msg) => answer(&msg),
            Err(e) => {
                Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": e.to_string() } }))
            }
        };
        if let Some(reply) = reply
            && writeln!(out, "{reply}").and_then(|()| out.flush()).is_err()
        {
            break;
        }
    }
}

/// The reply to a request, or `None` for a notification.
fn answer(msg: &Value) -> Option<Value> {
    let id = msg.get("id")?.clone();
    let params = msg.get("params").cloned().unwrap_or_default();
    let result = match msg["method"].as_str().unwrap_or_default() {
        "initialize" => Ok(json!({
            "protocolVersion": params["protocolVersion"].as_str().unwrap_or(PROTOCOL),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "soroi-desktop", "version": env!("CARGO_PKG_VERSION") },
            "instructions": INSTRUCTIONS,
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools::list() })),
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or_default();
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            Ok(match tools::call(name, &args) {
                Ok(content) => json!({ "content": content, "isError": false }),
                Err(e) => json!({ "content": [{ "type": "text", "text": e }], "isError": true }),
            })
        }
        m => Err(json!({ "code": -32601, "message": format!("unknown method {m}") })),
    };
    Some(match result {
        Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }),
        Err(e) => json!({ "jsonrpc": "2.0", "id": id, "error": e }),
    })
}
