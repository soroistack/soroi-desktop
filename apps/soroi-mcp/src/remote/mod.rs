//! Lets AI apps on other devices use this computer through the person's Soroi account, like the
//! Claude app on a phone. Off until the person turns it on here. This computer only calls out to
//! Soroi and opens no port. It checks each request itself: the tool must be allowed here, and
//! paths must be in an allowed folder. Soroi can pass on requests, but it cannot allow more.

mod guard;
mod history;
mod link;
mod settings;

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::{Value, json};

use crate::tools::{self, Remote};
use settings::Settings;

pub const USAGE: &str = "usage: soroi-mcp remote <command>

Lets the Claude app on your phone or the web use this computer, through your Soroi account.
Off by default. Only the tools and folders you allow work.

  on [--server URL]       Turns it on and opens Soroi in the browser to confirm
  off                     Cuts the access at once and deletes this computer's key
  status                  Prints the state, what is allowed and the last requests, as JSON
  tools                   Prints the tools of the installed apps that you can allow, as JSON
  allow <tool>...         Allows tools
  deny <tool>...          Takes tools back
  folder add <path>...    Allows a folder and what is in it, without hidden files
  folder remove <path>...

After a restart of the computer it stays off until you turn it on again.";

pub fn run(args: &[String]) -> Result<(), String> {
    let rest = args.get(1..).unwrap_or_default();
    match args.first().map(String::as_str) {
        Some("on") => on(rest)?,
        Some("off") => off()?,
        Some("status") => {}
        Some("tools") => {
            println!("{}", json!(allowable().iter().map(|t| json!({ "name": t.name, "title": t.title, "app": t.name.split('_').next(), "changes": t.changes })).collect::<Vec<_>>()));
            return Ok(());
        }
        Some("allow") => {
            for name in rest {
                let tool = tools::find(name).ok_or_else(|| format!("unknown tool {name}"))?;
                if tool.remote == Remote::Never {
                    return Err(format!("{name} can run any command, so it only works on this computer"));
                }
            }
            Settings::change(|s| {
                s.allowed.extend(rest.iter().cloned());
                s.allowed.sort();
                s.allowed.dedup();
            })?;
        }
        Some("deny") => Settings::change(|s| s.allowed.retain(|t| !rest.contains(t)))?,
        Some("folder") => folder(rest)?,
        Some("run") => return link::run(),
        _ => return Err(USAGE.into()),
    }
    println!("{}", status());
    Ok(())
}

fn allowable() -> Vec<&'static tools::Tool> {
    tools::installed().into_iter().filter(|t| t.remote != Remote::Never).collect()
}

fn folder(args: &[String]) -> Result<(), String> {
    let paths = || args[1..].iter().map(|p| crate::apps::path(p));
    match args.first().map(String::as_str) {
        Some("add") => {
            let added = paths().map(|p| guard::shareable(&p)).collect::<Result<Vec<PathBuf>, String>>()?;
            Settings::change(|s| {
                s.folders.extend(added);
                s.folders.sort();
                s.folders.dedup();
            })
        }
        Some("remove") => Settings::change(|s| s.folders.retain(|f| !paths().any(|p| p == *f))),
        _ => Err(USAGE.into()),
    }
}

fn on(args: &[String]) -> Result<(), String> {
    let server = match args {
        [flag, url] if flag == "--server" => Some(url.trim_end_matches('/').to_string()),
        [] => None,
        _ => return Err(USAGE.into()),
    };
    if server.as_deref().is_some_and(|s| !settings::safe_server(s)) {
        return Err("the server must be an https:// address".into());
    }
    if !link::is_running() {
        let state = settings::State::load();
        // A key that Soroi ended never works again.
        let fresh = state.ended || server.is_some();
        Settings::change(|s| {
            if fresh || s.key.is_empty() {
                s.key = settings::new_key()?;
                settings::State::default().save();
            }
            if let Some(url) = server {
                s.server = url;
            }
            Ok::<(), String>(())
        })??;
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        use std::os::unix::process::CommandExt;
        // Its own process group: the window or terminal that started it can close.
        Command::new(exe)
            .args(["remote", "run"])
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        for _ in 0..50 {
            std::thread::sleep(Duration::from_millis(100));
            if link::is_running() && settings::State::load().now != "connecting" {
                break;
            }
        }
    }
    if settings::State::load().now == "confirm" {
        let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
        crate::apps::open(opener, &[&Settings::load().link()])?;
    }
    Ok(())
}

fn off() -> Result<(), String> {
    let old = Settings::load();
    // The running link stops when its key is gone, also without a network.
    Settings::change(|s| s.key.clear())?;
    if !old.key.is_empty() {
        link::end(&old);
    }
    for _ in 0..30 {
        if !link::is_running() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    settings::State::default().save();
    Ok(())
}

fn status() -> Value {
    let s = Settings::load();
    let state = settings::State::load();
    let now = if link::is_running() { state.now.as_str() } else { "off" };
    json!({
        "state": now,
        "note": state.note,
        "code": if now == "confirm" { s.code() } else { String::new() },
        "computer": settings::computer(),
        "server": s.server,
        "allowed": s.allowed,
        "folders": s.folders,
        "log": history::last(50),
    })
}
