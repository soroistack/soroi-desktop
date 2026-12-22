use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

use serde_json::{Value, json};

const ISSUES_URL: &str = "https://issues.soroi.dev";
/// The project key of desktop.soroi.dev. It is public: it can only send.
const PUBLIC_KEY: &str = "pk_6c97499f1e680638c8a00def986cc3fa";

const UNREACHABLE: &str = "Soroi cannot be reached. Your text is kept here, so you can send it later.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Bug,
    Idea,
}

impl Kind {
    fn key(self) -> &'static str {
        match self {
            Kind::Bug => "bug",
            Kind::Idea => "idea",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Feedback {
    pub kind: Kind,
    pub message: String,
    pub email: String,
}

/// What goes with the text. The dialog shows all of it.
#[derive(Clone, Debug)]
pub struct Context {
    pub app: &'static str,
    pub version: &'static str,
    pub os: String,
    pub arch: &'static str,
    /// The id of the last crash or error that this app sent to Soroi Errors.
    pub last_error: Option<String>,
}

impl Context {
    pub fn now() -> Self {
        let (app, version) = crate::APP.get().map_or(("", ""), |(app, version)| (app, version));
        Self { app, version, os: os_name(), arch: std::env::consts::ARCH, last_error: soroi_errors::last_event_id() }
    }
}

#[cfg(target_os = "linux")]
fn os_name() -> String {
    let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let name = release.lines().find_map(|line| line.strip_prefix("PRETTY_NAME="));
    name.map_or("Linux".into(), |name| name.trim_matches('"').to_string())
}

#[cfg(not(target_os = "linux"))]
fn os_name() -> String {
    let version = std::process::Command::new("sw_vers").arg("-productVersion").output();
    format!("macOS {}", version.map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string()).unwrap_or_default())
}

#[derive(Debug, PartialEq, Eq)]
enum Answer {
    Stored,
    NoEndpoint,
    Refused(u16),
}

/// An Issues server without the endpoint sends the request to its login page or answers with a web page.
/// So only `{"ok": true}` counts as stored.
fn answer(status: u16, body: &str) -> Answer {
    let ok = serde_json::from_str::<Value>(body).is_ok_and(|v| v["ok"] == true);
    match status {
        200..=299 if ok => Answer::Stored,
        200..=399 | 404..=406 => Answer::NoEndpoint,
        _ => Answer::Refused(status),
    }
}

fn refused(status: u16) -> String {
    match status {
        413 => "The text is too long. The limit is 64 KB.".into(),
        429 => "Too many reports right now. Your text is kept here, so you can send it later.".into(),
        500.. => UNREACHABLE.into(),
        _ => format!("Soroi did not take it (HTTP {status}). Your text is kept here."),
    }
}

fn post(base: &str, feedback: &Feedback, context: &Context) -> Result<Answer, ureq::Error> {
    // Redirects stay off: following one to the login page would look like success.
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .into();
    let body = json!({
        "kind": feedback.kind.key(),
        "message": feedback.message,
        "email": Some(&feedback.email).filter(|e| !e.is_empty()),
        "release": context.version,
        "environment": crate::environment(),
        "tags": { "app": context.app, "os": context.os, "arch": context.arch },
        "lastEventId": context.last_error,
    });
    let mut response = agent
        .post(format!("{base}/api/sdk/feedback"))
        .header("Content-Type", "application/json")
        .header("X-Soroi-Key", PUBLIC_KEY)
        .send(body.to_string())?;
    let status = response.status().as_u16();
    Ok(answer(status, &response.body_mut().read_to_string().unwrap_or_default()))
}

/// Sends to Soroi Issues. It blocks for seconds on a slow network, so call it off the UI thread.
/// The error is a text for the person.
pub fn send(feedback: &Feedback, context: &Context) -> Result<(), String> {
    // Debug builds only: lets a test send to a local server.
    let test_url = std::env::var("SOROI_ISSUES_URL").ok().filter(|_| cfg!(debug_assertions));
    match post(test_url.as_deref().unwrap_or(ISSUES_URL), feedback, context) {
        Ok(Answer::Stored) => Ok(()),
        Ok(Answer::NoEndpoint) => send_to_errors(feedback),
        Ok(Answer::Refused(status)) => Err(refused(status)),
        Err(_) => Err(UNREACHABLE.into()),
    }
}

/// The way before Soroi Issues took feedback. Remove it when issues.soroi.dev has the endpoint.
fn send_to_errors(feedback: &Feedback) -> Result<(), String> {
    let message = match feedback.kind {
        Kind::Bug => feedback.message.clone(),
        Kind::Idea => format!("Idea: {}", feedback.message),
    };
    let report = soroi_errors::Report { message, email: Some(feedback.email.clone()) };
    soroi_errors::send_report(report).map_err(|e| match e {
        soroi_errors::ReportError::Rejected(status) => refused(status),
        soroi_errors::ReportError::RateLimited => refused(429),
        _ => UNREACHABLE.into(),
    })
}

fn draft_file() -> Option<PathBuf> {
    static FILE: OnceLock<Option<PathBuf>> = OnceLock::new();
    FILE.get_or_init(|| Some(crate::state_dir(&crate::APP.get()?.0)?.join("feedback.json"))).clone()
}

/// Keeps text that is not sent yet, so it is still there after a restart. Empty text deletes the draft.
pub fn save_draft(feedback: &Feedback) {
    let Some(file) = draft_file() else { return };
    if feedback.message.trim().is_empty() {
        let _ = std::fs::remove_file(file);
        return;
    }
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let draft = json!({ "kind": feedback.kind.key(), "message": feedback.message, "email": feedback.email });
    let _ = std::fs::write(file, draft.to_string());
}

pub fn load_draft() -> Option<Feedback> {
    let draft: Value = serde_json::from_str(&std::fs::read_to_string(draft_file()?).ok()?).ok()?;
    Some(Feedback {
        kind: if draft["kind"] == "idea" { Kind::Idea } else { Kind::Bug },
        message: draft["message"].as_str()?.into(),
        email: draft["email"].as_str().unwrap_or_default().into(),
    })
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use super::*;

    /// Answers one request and returns what `post` made of it.
    fn post_to(answer: &'static str) -> Result<Answer, ureq::Error> {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let _ = stream.read(&mut [0; 4096]);
            stream.write_all(answer.as_bytes()).unwrap();
        });
        let feedback = Feedback { message: "It broke".into(), ..Default::default() };
        let context = Context { app: "test", version: "1.0.0", os: "Linux".into(), arch: "x86_64", last_error: None };
        post(&url, &feedback, &context)
    }

    #[test]
    fn only_a_stored_answer_is_success() {
        let stored = "HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\n{\"ok\":true}";
        assert_eq!(post_to(stored).unwrap(), Answer::Stored);
        let login =
            "HTTP/1.1 307 Temporary Redirect\r\nLocation: http://127.0.0.1:1/login\r\nContent-Length: 0\r\n\r\n";
        assert_eq!(post_to(login).unwrap(), Answer::NoEndpoint);
        let page = "HTTP/1.1 200 OK\r\nContent-Length: 13\r\n\r\n<html></html>";
        assert_eq!(post_to(page).unwrap(), Answer::NoEndpoint);
        let limit = "HTTP/1.1 429 Too Many Requests\r\nContent-Length: 2\r\n\r\n{}";
        assert_eq!(post_to(limit).unwrap(), Answer::Refused(429));
    }
}
