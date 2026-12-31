//! MCP servers of a Claude Code login, like `/mcp` in the terminal. A `claude -p` process with no
//! prompt answers control requests on stdin: `mcp_status`, `mcp_toggle`, `mcp_reconnect`,
//! `mcp_authenticate` and `mcp_clear_auth`. It never calls the model, so it costs no tokens.
//! Adding and removing go through `claude mcp add` and `claude mcp remove`.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use serde_json::{Value, json};

use crate::accounts::Account;

/// How often the list is read again while a server connects or a sign-in waits.
const POLL: Duration = Duration::from_millis(1500);
/// A claude.ai connector signs in on claude.ai, so Claude Code only sees it after a reconnect.
const RECONNECT_POLL: Duration = Duration::from_secs(5);
/// A sign-in that has not finished in this time stops waiting.
const SIGN_IN_WAIT: Duration = Duration::from_secs(300);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Server {
    pub name: String,
    /// `connected`, `pending`, `needs-auth`, `failed` or `disabled`.
    pub status: String,
    /// Where it runs: the URL host, the command, or "claude.ai connector".
    pub target: String,
    /// `user`, `project`, `local`, `claudeai` or `dynamic` (a plugin's).
    pub scope: String,
    pub transport: String,
    pub tools: usize,
    pub error: String,
}

impl Server {
    fn from(v: &Value) -> Server {
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        let config = v.get("config").cloned().unwrap_or_default();
        let c = |k: &str| config.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        let transport = s("transport");
        let target = if transport == "claudeai-proxy" {
            "claude.ai connector".to_string()
        } else if !c("command").is_empty() {
            let args: Vec<&str> =
                config.get("args").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
            let line = std::iter::once(c("command").as_str()).chain(args).collect::<Vec<_>>().join(" ");
            let home = dirs::home_dir().map(|h| h.display().to_string()).unwrap_or_default();
            if home.is_empty() { line } else { line.replace(&home, "~") }
        } else if !s("urlHost").is_empty() {
            s("urlHost")
        } else {
            host(&c("url"))
        };
        Server {
            name: s("name"),
            status: s("status"),
            target,
            scope: s("scope"),
            transport,
            tools: v.get("tools").and_then(Value::as_array).map_or(0, Vec::len),
            error: s("error"),
        }
    }

    /// `claude mcp remove` handles only servers of your own config, not plugin or claude.ai ones.
    pub fn removable(&self) -> bool {
        matches!(self.scope.as_str(), "user" | "project" | "local")
    }

    /// Sign-in again or sign-out (drops the stored OAuth tokens). Only HTTP and SSE servers have them.
    pub fn signs_out(&self) -> bool {
        matches!(self.transport.as_str(), "http" | "sse") && self.status == "connected"
    }

    pub fn disabled(&self) -> bool {
        self.status == "disabled"
    }

    fn has_words(&self, words: &[String]) -> bool {
        let text = format!("{} {}", self.name, self.target).to_lowercase();
        words.iter().all(|w| text.contains(w.as_str()))
    }
}

pub fn matching(servers: &[Server], query: &str) -> Vec<Server> {
    let words = crate::search::words(query);
    servers.iter().filter(|s| s.has_words(&words)).cloned().collect()
}

/// A line for the form: what happened, or an error.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub text: String,
    pub error: bool,
}

pub fn info(text: impl Into<String>) -> Note {
    Note { text: text.into(), error: false }
}

pub fn error(text: impl Into<String>) -> Note {
    Note { text: text.into(), error: true }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Ask {
    Status,
    Toggle,
    Reconnect,
    SignIn,
    SignOut,
}

struct SignIn {
    since: Instant,
    /// Claude Code waits for the browser on localhost and finishes by itself. False for claude.ai
    /// connectors: they finish on claude.ai and need a reconnect to show up.
    callback: bool,
    last_reconnect: Instant,
    /// Some servers (Greptile) show as connected with no sign-in and only refuse tool calls. Their
    /// status does not change, so a new token in the login's credentials file ends the wait.
    connected: bool,
    token: Option<String>,
}

#[derive(Default)]
struct State {
    servers: Vec<Server>,
    loaded: bool,
    /// request id -> what it asked and for which server.
    asked: HashMap<String, (Ask, String)>,
    signing_in: HashMap<String, SignIn>,
    /// Connected servers with a sign-in on the way, and their token from before.
    starting: HashMap<String, Option<String>>,
    /// Servers with a reconnect on the way.
    reconnecting: Vec<String>,
    /// Errors and notes for the form to show.
    message: Option<Note>,
    signed_in: Vec<String>,
    /// A URL to open in the browser.
    open: Option<String>,
    exited: bool,
    /// The list changed on disk: the form starts a new process.
    restart: bool,
}

impl State {
    fn finish_sign_in(&mut self, name: String) {
        self.signing_in.remove(&name);
        self.message = Some(info(format!("Signed in to {name}")));
        self.signed_in.push(name);
    }
}

/// One `claude -p` process for the MCP form. Dropping it ends the process.
pub struct Manager {
    pub account: String,
    pub folder: PathBuf,
    child: Child,
    stdin: Option<ChildStdin>,
    state: Arc<Mutex<State>>,
    next: u64,
    last_poll: Instant,
    program: String,
    config_dir: Option<PathBuf>,
    ctx: egui::Context,
}

/// The command for a Claude Code call with this login: no API key, so it runs on the subscription.
pub fn command(program: &str, config_dir: Option<&Path>, folder: &Path) -> Command {
    let mut cmd = Command::new(program);
    match config_dir {
        Some(d) => cmd.env("CLAUDE_CONFIG_DIR", d),
        None => cmd.env_remove("CLAUDE_CONFIG_DIR"),
    };
    cmd.env_remove("ANTHROPIC_API_KEY")
        .env_remove("ANTHROPIC_AUTH_TOKEN")
        .env_remove("CLAUDECODE")
        .env_remove("CLAUDE_CODE_ENTRYPOINT")
        .current_dir(folder);
    cmd
}

impl Manager {
    pub fn start(program: &str, account: &Account, folder: &Path, ctx: &egui::Context) -> Result<Manager, String> {
        let mut child = command(program, account.dir.as_deref(), folder)
            .args([
                "-p",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--verbose",
                "--no-session-persistence",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("cannot start {program}: {e}"))?;
        let state = Arc::new(Mutex::new(State::default()));
        if let Some(out) = child.stdout.take() {
            let (state, ctx) = (state.clone(), ctx.clone());
            std::thread::spawn(move || {
                for line in BufReader::new(out).lines().map_while(Result::ok) {
                    let v = serde_json::from_str::<Value>(&line).unwrap_or_default();
                    if v.get("type").and_then(Value::as_str) == Some("control_response") {
                        take_response(&mut state.lock().unwrap(), &v["response"]);
                        ctx.request_repaint();
                    }
                }
                state.lock().unwrap().exited = true;
                ctx.request_repaint();
            });
        }
        let stdin = child.stdin.take();
        let mut m = Manager {
            account: account.name.clone(),
            folder: folder.to_path_buf(),
            child,
            stdin,
            state,
            next: 0,
            last_poll: Instant::now(),
            program: program.to_string(),
            config_dir: account.dir.clone(),
            ctx: ctx.clone(),
        };
        m.ask(Ask::Status, "", json!({ "subtype": "mcp_status" }));
        Ok(m)
    }

    fn ask(&mut self, what: Ask, server: &str, request: Value) {
        self.next += 1;
        let id = format!("mcp-{}", self.next);
        self.state.lock().unwrap().asked.insert(id.clone(), (what, server.to_string()));
        let line = json!({ "type": "control_request", "request_id": id, "request": request });
        if let Some(w) = self.stdin.as_mut()
            && writeln!(w, "{line}").and_then(|_| w.flush()).is_err()
        {
            self.stdin = None;
        }
    }

    pub fn servers(&self) -> Vec<Server> {
        self.state.lock().unwrap().servers.clone()
    }

    pub fn loaded(&self) -> bool {
        self.state.lock().unwrap().loaded
    }

    pub fn exited(&self) -> bool {
        self.state.lock().unwrap().exited
    }

    pub fn signing_in(&self, name: &str) -> bool {
        self.state.lock().unwrap().signing_in.contains_key(name)
    }

    pub fn any_signing_in(&self) -> bool {
        !self.state.lock().unwrap().signing_in.is_empty()
    }

    pub fn reconnecting(&self, name: &str) -> bool {
        self.state.lock().unwrap().reconnecting.iter().any(|n| n == name)
    }

    pub fn take_message(&self) -> Option<Note> {
        self.state.lock().unwrap().message.take()
    }

    pub fn take_signed_in(&self) -> Vec<String> {
        std::mem::take(&mut self.state.lock().unwrap().signed_in)
    }

    /// True once after `claude mcp add` or `remove` changed the config.
    pub fn take_restart(&self) -> bool {
        std::mem::take(&mut self.state.lock().unwrap().restart)
    }

    pub fn toggle(&mut self, s: &Server) {
        let enabled = s.disabled();
        self.ask(Ask::Toggle, &s.name, json!({ "subtype": "mcp_toggle", "serverName": s.name, "enabled": enabled }));
    }

    pub fn reconnect(&mut self, name: &str) {
        self.state.lock().unwrap().reconnecting.push(name.to_string());
        self.ask(Ask::Reconnect, name, json!({ "subtype": "mcp_reconnect", "serverName": name }));
    }

    pub fn sign_in(&mut self, name: &str) {
        let connected = self.servers().iter().any(|s| s.name == name && s.status == "connected");
        if connected {
            let token = token(self.config_dir.as_deref(), name);
            self.state.lock().unwrap().starting.insert(name.to_string(), token);
        }
        self.ask(Ask::SignIn, name, json!({ "subtype": "mcp_authenticate", "serverName": name }));
    }

    pub fn sign_out(&mut self, name: &str) {
        self.ask(Ask::SignOut, name, json!({ "subtype": "mcp_clear_auth", "serverName": name }));
    }

    /// Runs `claude mcp add` in the background. `line` is the name, then a URL or a command.
    pub fn add(&self, line: &str) -> Result<(), String> {
        let args = add_args(line)?;
        let name = line.split_whitespace().next().unwrap_or_default();
        self.cli(args, &format!("Added {name}. Sign in with Enter if it asks."));
        Ok(())
    }

    pub fn remove(&self, s: &Server) {
        let args = vec!["mcp".into(), "remove".into(), "-s".into(), s.scope.clone(), s.name.clone()];
        self.cli(args, &format!("Removed {}", s.name));
    }

    fn cli(&self, args: Vec<String>, done: &str) {
        let mut cmd = command(&self.program, self.config_dir.as_deref(), &self.folder);
        cmd.args(&args).stdin(Stdio::null());
        let (state, ctx, done) = (self.state.clone(), self.ctx.clone(), done.to_string());
        std::thread::spawn(move || {
            let out = cmd.output();
            let mut st = state.lock().unwrap();
            match out {
                Ok(o) if o.status.success() => {
                    st.message = Some(info(done));
                    st.restart = true;
                }
                Ok(o) => {
                    let err = String::from_utf8_lossy(&o.stderr).to_string() + &String::from_utf8_lossy(&o.stdout);
                    let last = err.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("claude mcp failed");
                    st.message = Some(error(crate::format::line(last, 200)));
                }
                Err(e) => st.message = Some(error(e.to_string())),
            }
            ctx.request_repaint();
        });
    }

    /// Reads the list again while a server connects or a sign-in waits. Call it each frame.
    pub fn tick(&mut self) {
        let (busy, reconnect) = {
            let mut st = self.state.lock().unwrap();
            st.signing_in.retain(|_, s| s.since.elapsed() < SIGN_IN_WAIT);
            let busy = !st.loaded || !st.signing_in.is_empty() || st.servers.iter().any(|s| s.status == "pending");
            let mut reconnect = Vec::new();
            for (name, s) in st.signing_in.iter_mut() {
                if !s.callback && s.last_reconnect.elapsed() > RECONNECT_POLL {
                    s.last_reconnect = Instant::now();
                    reconnect.push(name.clone());
                }
            }
            (busy, reconnect)
        };
        for name in reconnect {
            self.ask(Ask::Reconnect, &name, json!({ "subtype": "mcp_reconnect", "serverName": name }));
        }
        if busy && self.last_poll.elapsed() > POLL {
            self.last_poll = Instant::now();
            self.ask(Ask::Status, "", json!({ "subtype": "mcp_status" }));
            let mut st = self.state.lock().unwrap();
            let done: Vec<String> = st
                .signing_in
                .iter()
                .filter(|(name, s)| {
                    s.connected && token(self.config_dir.as_deref(), name).is_some_and(|t| s.token.as_ref() != Some(&t))
                })
                .map(|(name, _)| name.clone())
                .collect();
            for name in done {
                st.finish_sign_in(name);
            }
        }
        if busy {
            self.ctx.request_repaint_after(POLL);
        }
    }

    /// A URL the form should open in the browser, once.
    pub fn take_open(&self) -> Option<String> {
        self.state.lock().unwrap().open.take()
    }
}

impl Drop for Manager {
    fn drop(&mut self) {
        self.stdin = None;
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn take_response(st: &mut State, r: &Value) {
    let id = r.get("request_id").and_then(Value::as_str).unwrap_or_default();
    let Some((what, server)) = st.asked.remove(id) else { return };
    if what == Ask::Reconnect {
        st.reconnecting.retain(|n| *n != server);
    }
    if r.get("subtype").and_then(Value::as_str) == Some("error") {
        let err = r.get("error").and_then(Value::as_str).unwrap_or("failed");
        // A claude.ai connector stays unconnected until you finish on claude.ai. Its reconnects fail till then.
        if !(what == Ask::Reconnect && st.signing_in.contains_key(&server)) {
            st.message = Some(error(format!("{server}: {}", crate::format::line(err, 200))));
        }
        if what == Ask::SignIn {
            st.signing_in.remove(&server);
            st.starting.remove(&server);
        }
        return;
    }
    let body = r.get("response").cloned().unwrap_or_default();
    match what {
        Ask::Status => {
            st.loaded = true;
            st.servers =
                body.get("mcpServers").and_then(Value::as_array).into_iter().flatten().map(Server::from).collect();
            let connected: Vec<String> =
                st.servers.iter().filter(|s| s.status == "connected").map(|s| s.name.clone()).collect();
            for name in connected {
                if st.signing_in.get(&name).is_some_and(|s| !s.connected) {
                    st.finish_sign_in(name);
                }
            }
        }
        Ask::SignIn => match body.get("authUrl").and_then(Value::as_str) {
            Some(url) => {
                let callback = body.get("callbackExpected").and_then(Value::as_bool) == Some(true);
                let before = st.starting.remove(&server);
                let sign_in = SignIn {
                    since: Instant::now(),
                    callback,
                    last_reconnect: Instant::now(),
                    connected: before.is_some(),
                    token: before.flatten(),
                };
                st.signing_in.insert(server.clone(), sign_in);
                st.open = Some(url.to_string());
            }
            None => {
                st.starting.remove(&server);
                st.message = Some(info(format!("{server} needs no sign-in")));
            }
        },
        Ask::SignOut => st.message = Some(info(format!("Signed out of {server}"))),
        Ask::Toggle | Ask::Reconnect => {}
    }
    if what != Ask::Status {
        // The next tick reads the list again.
        st.loaded = false;
    }
}

/// The server's OAuth token from the login's `.credentials.json`. None on macOS: it keeps them in the
/// Keychain, so there a sign-in on a connected server just stops waiting after a while.
fn token(config_dir: Option<&Path>, name: &str) -> Option<String> {
    let dir = config_dir.map(Path::to_path_buf).or_else(|| dirs::home_dir().map(|h| h.join(".claude")))?;
    let creds: Value = serde_json::from_str(&std::fs::read_to_string(dir.join(".credentials.json")).ok()?).ok()?;
    token_in(&creds, name)
}

fn token_in(creds: &Value, name: &str) -> Option<String> {
    let all = creds.get("mcpOAuth")?.as_object()?;
    all.values()
        .filter(|v| v.get("serverName").and_then(Value::as_str) == Some(name))
        .find_map(|v| v.get("accessToken").and_then(Value::as_str).filter(|t| !t.is_empty()))
        .map(String::from)
}

/// `https://mcp.figma.com/mcp` gives `mcp.figma.com`.
fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.split(['/', '?']).next().unwrap_or(rest).to_string()
}

/// `name https://host/mcp` adds an HTTP server, `name command args...` a local (stdio) one.
/// Both go to the login's user config, so every folder has them.
pub fn add_args(line: &str) -> Result<Vec<String>, String> {
    let mut words = line.split_whitespace();
    let (Some(name), Some(first)) = (words.next(), words.next()) else {
        return Err("Write a name, then a URL or a command".into());
    };
    let mut a: Vec<String> = ["mcp", "add", "-s", "user"].map(String::from).to_vec();
    if first.starts_with("http://") || first.starts_with("https://") {
        if words.next().is_some() {
            return Err("A URL server takes only a name and the URL".into());
        }
        a.extend(["-t".into(), "http".into(), name.into(), first.into()]);
    } else {
        a.extend([name.into(), "--".into(), first.into()]);
        a.extend(words.map(String::from));
    }
    Ok(a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_add_args() {
        assert_eq!(
            add_args("linear https://mcp.linear.app/mcp").unwrap(),
            ["mcp", "add", "-s", "user", "-t", "http", "linear", "https://mcp.linear.app/mcp"]
        );
        assert_eq!(
            add_args("files npx -y @x/fs /tmp").unwrap(),
            ["mcp", "add", "-s", "user", "files", "--", "npx", "-y", "@x/fs", "/tmp"]
        );
        assert!(add_args("lonely").is_err());
        assert!(add_args("x https://a b").is_err());
    }

    #[test]
    fn reads_servers() {
        let v: Value = serde_json::from_str(
            r#"{"name":"dokkr","status":"connected","config":{"type":"http","url":"https://dokkr.kaarel.dev/mcp"},
            "transport":"http","urlHost":"dokkr.kaarel.dev","scope":"user","tools":[{"name":"a"},{"name":"b"}]}"#,
        )
        .unwrap();
        let s = Server::from(&v);
        assert_eq!((s.target.as_str(), s.tools, s.removable(), s.signs_out()), ("dokkr.kaarel.dev", 2, true, true));
        let v: Value =
            serde_json::from_str(r#"{"name":"fs","status":"failed","config":{"command":"npx","args":["-y","fs"]},"transport":"stdio","scope":"local"}"#)
                .unwrap();
        assert_eq!(Server::from(&v).target, "npx -y fs");
        assert_eq!(host("https://mcp.context7.com/mcp?client=x"), "mcp.context7.com");
    }

    #[test]
    fn search_needs_every_word_in_the_name_or_target() {
        let server =
            |name: &str, target: &str| Server { name: name.into(), target: target.into(), ..Default::default() };
        let all = [server("claude.ai Google Calendar", "claude.ai connector"), server("figma", "mcp.figma.com")];
        let names = |q: &str| matching(&all, q).into_iter().map(|s| s.name).collect::<Vec<_>>();
        assert_eq!(names("cal GOOGLE"), ["claude.ai Google Calendar"]);
        assert_eq!(names("figma.com"), ["figma"]);
        assert_eq!(names(" ").len(), 2);
        assert!(names("figma google").is_empty());
    }

    #[test]
    fn sign_in_waits_until_connected() {
        let mut st = State::default();
        st.asked.insert("1".into(), (Ask::SignIn, "ctx".into()));
        take_response(
            &mut st,
            &json!({"subtype":"success","request_id":"1","response":{"authUrl":"https://x","callbackExpected":true}}),
        );
        assert_eq!(st.open.as_deref(), Some("https://x"));
        assert!(st.signing_in.contains_key("ctx"));
        st.asked.insert("2".into(), (Ask::Status, String::new()));
        take_response(
            &mut st,
            &json!({"subtype":"success","request_id":"2","response":{"mcpServers":[{"name":"ctx","status":"connected"}]}}),
        );
        assert!(st.signing_in.is_empty());
        assert_eq!(st.message, Some(info("Signed in to ctx")));
        assert_eq!(st.signed_in, ["ctx"]);

        // A server that was connected before the sign-in waits for its new token instead.
        st.starting.insert("greptile".into(), None);
        st.asked.insert("3".into(), (Ask::SignIn, "greptile".into()));
        take_response(
            &mut st,
            &json!({"subtype":"success","request_id":"3","response":{"authUrl":"https://y","callbackExpected":true}}),
        );
        st.asked.insert("4".into(), (Ask::Status, String::new()));
        take_response(
            &mut st,
            &json!({"subtype":"success","request_id":"4","response":{"mcpServers":[{"name":"greptile","status":"connected"}]}}),
        );
        assert!(st.signing_in.contains_key("greptile"));
        let creds = json!({"mcpOAuth":{"greptile|1":{"serverName":"greptile","accessToken":"t"}}});
        assert_eq!(token_in(&creds, "greptile").as_deref(), Some("t"));
        assert_eq!(token_in(&creds, "ctx"), None);
    }
}
