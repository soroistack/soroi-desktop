//! Access from the Claude app, through `soroi-mcp remote`. That program keeps the settings, checks
//! every request and holds the link to Soroi. Tailor only shows it and sends the person's choices.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};

use eframe::egui;
use serde_json::Value;

use super::run;

const PROGRAM: &str = "soroi-mcp";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tool {
    pub name: String,
    pub title: String,
    pub app: String,
    /// False when it only reads.
    pub changes: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Request {
    /// Unix seconds.
    pub at: u64,
    pub agent: String,
    pub title: String,
    pub args: String,
    /// Why it did not run. Empty when it ran.
    pub refused: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Claude {
    pub tools: Vec<Tool>,
    /// off, connecting, confirm, connected or offline.
    pub state: String,
    /// Why it went off by itself.
    pub note: String,
    /// The code to compare in the browser.
    pub code: String,
    pub server: String,
    pub allowed: Vec<String>,
    pub folders: Vec<PathBuf>,
    pub log: Vec<Request>,
}

fn strings(v: &Value) -> impl Iterator<Item = String> {
    v.as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from)
}

fn tools(json: &str) -> Result<Vec<Tool>, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let s = |t: &Value, k: &str| t[k].as_str().unwrap_or_default().to_string();
    let tool = |t: &Value| Tool { name: s(t, "name"), title: s(t, "title"), app: s(t, "app"), changes: t["changes"] == true };
    Ok(v.as_array().into_iter().flatten().map(tool).collect())
}

fn status(json: &str, tools: &[Tool]) -> Result<Claude, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let s = |v: &Value, k: &str| v[k].as_str().unwrap_or_default().to_string();
    let request = |r: &Value| Request {
        at: r["at"].as_u64().unwrap_or_default(),
        agent: s(r, "agent"),
        title: s(r, "title"),
        args: s(r, "args"),
        refused: s(r, "refused"),
    };
    Ok(Claude {
        tools: tools.to_vec(),
        state: s(&v, "state"),
        note: s(&v, "note"),
        code: s(&v, "code"),
        server: s(&v, "server"),
        allowed: strings(&v["allowed"]).collect(),
        folders: strings(&v["folders"]).map(PathBuf::from).collect(),
        log: v["log"].as_array().into_iter().flatten().map(request).collect(),
    })
}

/// Runs `soroi-mcp remote <args>` for each message, in order, on its own thread: turning it on can take seconds.
pub fn spawn(ctx: egui::Context) -> (Sender<Vec<String>>, Receiver<Result<Claude, String>>) {
    let (tx, jobs) = mpsc::channel::<Vec<String>>();
    let (out, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut known: Option<Vec<Tool>> = None;
        while let Ok(args) = jobs.recv() {
            let mut a = vec!["remote"];
            a.extend(args.iter().map(String::as_str));
            let answer = run(PROGRAM, &a).and_then(|json| {
                if known.is_none() {
                    known = Some(tools(&run(PROGRAM, &["remote", "tools"])?)?);
                }
                status(&json, known.as_deref().unwrap_or_default())
            });
            let _ = out.send(answer);
            ctx.request_repaint();
        }
    });
    (tx, rx)
}

/// The visible folders in the home folder, which the person can share.
pub fn home_folders(home: &Path) -> Vec<PathBuf> {
    super::subdirs(home).into_iter().filter(|(name, _)| !name.starts_with('.')).map(|(_, path)| path).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_soroi_mcp_prints() {
        let t = tools(r#"[{"name":"pdf_read","title":"Read a PDF","app":"pdf","changes":false}]"#).unwrap();
        let c = status(
            r#"{"state":"connected","note":"","code":"","server":"https://account.soroi.dev","allowed":["pdf_read"],"folders":["/home/mari/Documents"],
                "log":[{"at":5,"agent":"Claude","tool":"pdf_read","title":"Read a PDF","args":"{}","refused":"no"}]}"#,
            &t,
        )
        .unwrap();
        assert_eq!((c.state.as_str(), c.allowed.len(), c.folders.len()), ("connected", 1, 1));
        assert_eq!((c.log[0].at, c.log[0].refused.as_str()), (5, "no"));
        assert_eq!(c.tools, t);
    }
}
