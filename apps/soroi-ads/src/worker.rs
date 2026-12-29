//! The work of the tray process: it asks Soroi Ads what is due, and runs Claude for it. One job at a time.

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;

use crate::account::Account;
use crate::claude::{self, Tools};
use crate::mcp::Job;
use crate::model::{State, network_name};
use crate::remote::{Api, ApiError};
use crate::settings::Settings;
use crate::status::Status;
use crate::{prompts, rove, window};

const POLL: Duration = Duration::from_secs(15);
const LOOK_LIMIT: Duration = Duration::from_secs(25 * 60);
const POST_LIMIT: Duration = Duration::from_secs(6 * 60);

#[derive(Default)]
pub struct Shared {
    pub state: Option<State>,
    pub status: Status,
}

struct Busy {
    child: Child,
    until: Instant,
    output: PathBuf,
    late: bool,
    /// What to call the text in a notice when posting fails.
    network: String,
}

struct Worker {
    shared: Arc<Mutex<Shared>>,
    wake: Box<dyn Fn() + Send>,
    status: Status,
    busy: Option<Busy>,
}

/// Works until the process ends.
pub fn run(shared: Arc<Mutex<Shared>>, wake: impl Fn() + Send + 'static) {
    let mut w = Worker { shared, wake: Box::new(wake), status: Status::load(), busy: None };
    // Left over from a tray process that ended in the middle of a job.
    if let Some(account) = Account::load() {
        w.report(&Api::new(&account), "The app on this computer closed before it was done.");
    }
    w.status = Status::default();
    w.publish(None);
    let mut next = Instant::now();
    loop {
        let ended = w.busy.as_mut().and_then(|b| {
            if !b.late && Instant::now() > b.until {
                b.late = true;
                w.status.stop();
            }
            b.child.try_wait().ok().flatten()
        });
        if let Some(status) = ended {
            w.finished(status);
            next = Instant::now();
        }
        if crate::status::woken() || Instant::now() >= next {
            w.tick();
            next = Instant::now() + POLL;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

impl Worker {
    fn publish(&mut self, state: Option<State>) {
        let Ok(mut shared) = self.shared.lock() else { return };
        let mut changed = shared.status != self.status;
        if state.is_some() && state != shared.state {
            shared.state = state;
            changed = true;
        }
        if changed {
            shared.status = self.status.clone();
            self.status.save();
        }
        drop(shared);
        if changed {
            (self.wake)();
        }
    }

    fn tick(&mut self) {
        let settings = Settings::load();
        let Some(account) = Account::load() else {
            self.status.problem = "Connect to Soroi Ads first".into();
            return self.publish(Some(State::default()));
        };
        let api = Api::new(&account);
        let state = match api.state(settings.work.then(computer).as_deref()) {
            Ok(s) => s,
            Err(e) => {
                self.status.problem = match e {
                    ApiError::Unauthorized => "Connect to Soroi Ads again".into(),
                    e => e.to_string(),
                };
                return self.publish(None);
            }
        };
        if self.busy.is_none() {
            self.status.problem = match self.start_due(&settings, &api, &state) {
                Ok(()) => String::new(),
                Err(e) => e,
            };
        }
        self.publish(Some(state));
    }

    /// Starts the next job, if one is due. Without the browser or a login it waits and says why.
    fn start_due(&mut self, settings: &Settings, api: &Api, state: &State) -> Result<(), String> {
        let post = state.next_post();
        if !settings.work || (post.is_none() && !state.look_is_due(chrono::Local::now())) {
            return Ok(());
        }
        if post.is_none()
            && let Some(missing) = state.missing()
        {
            return Err(missing.into());
        }
        let login = claude::pick(&settings.login)?;
        rove::check(login.rove.as_deref().unwrap_or_default()).map_err(|e| {
            eprintln!("soroi-ads: {e}");
            "Open Rove to go on".to_string()
        })?;
        let output = crate::status::dir().ok_or("No runtime folder.")?.join("soroi-ads-claude.log");
        let (job, prompt, tools, limit) = if let Some(item) = post {
            let taken = api.post("start-posting", json!({ "itemId": item.id })).map_err(|e| e.to_string())?;
            let field = |k: &str| taken[k].as_str().unwrap_or_default().to_string();
            self.status.item = Some(item.id.clone());
            let job = Job::Post { item: item.id.clone(), open: field("open"), text: field("text") };
            (job, prompts::POST, Tools::None, POST_LIMIT)
        } else {
            let run = api.post("start-run", json!({ "agentName": computer() })).map_err(|e| e.to_string())?;
            let run = run["runId"].as_str().unwrap_or_default().to_string();
            self.status.run = Some(run.clone());
            (Job::Look { run }, prompts::LOOK, Tools::WebSearch, LOOK_LIMIT)
        };
        match claude::start(&login, prompt, &job.to_json(), tools, &output) {
            Ok(child) => {
                self.status.claude = Some(child.id() as i32);
                let network = post.map(|i| network_name(&i.network).to_string()).unwrap_or_default();
                self.busy = Some(Busy { child, until: Instant::now() + limit, output, late: false, network });
                Ok(())
            }
            Err(e) => {
                self.report(api, &e);
                (self.status.run, self.status.item) = (None, None);
                Err(e)
            }
        }
    }

    /// Tells the server that the job ended without a result. The server ignores it when Claude has
    /// already said how it ended.
    fn report(&self, api: &Api, why: &str) -> bool {
        let run = self.status.run.as_ref().is_some_and(|r| api.finish_run(r, why, true).is_ok());
        let item = self.status.item.as_ref().is_some_and(|i| api.posting_failed(i, why).is_ok());
        run || item
    }

    fn finished(&mut self, exit: std::process::ExitStatus) {
        let Some(busy) = self.busy.take() else { return };
        // Claude's tools are in its group and end with it, also when Claude crashed.
        self.status.stop();
        let why = if busy.late {
            "It took too long, so the app stopped it.".to_string()
        } else if stopped(exit) {
            "It was stopped.".to_string()
        } else {
            claude::reason(&std::fs::read_to_string(&busy.output).unwrap_or_default())
        };
        let looked = self.status.run.clone();
        if let Some(account) = Account::load() {
            let api = Api::new(&account);
            let early = self.report(&api, &why);
            if let Ok(state) = api.state(None) {
                match looked {
                    Some(id) => {
                        let run = state.runs.iter().find(|r| r.id == id);
                        if stopped(exit) {
                            // The person clicked Stop, so they know.
                        } else if early {
                            notify("The run failed", &why);
                        } else if let Some(run) = run.filter(|r| r.state == "failed") {
                            notify("The run failed", &run.summary);
                        } else if let Some(run) = run.filter(|r| r.items > 0) {
                            let title = if run.items == 1 { "1 new to approve".into() } else { format!("{} new to approve", run.items) };
                            notify(&title, &run.summary);
                        }
                    }
                    None => {
                        let item = state.outgoing.iter().find(|i| Some(&i.id) == self.status.item.as_ref());
                        if let Some(item) = item.filter(|i| i.unclear()) {
                            let title = format!("Could not post on {}", busy.network);
                            notify(&title, item.error.as_deref().unwrap_or_default());
                        }
                    }
                }
            }
        }
        self.status = Status::default();
    }
}

fn stopped(exit: std::process::ExitStatus) -> bool {
    use std::os::unix::process::ExitStatusExt;
    exit.signal() == Some(libc::SIGTERM) || exit.code() == Some(128 + libc::SIGTERM)
}

/// The name the web app shows for this computer.
pub fn computer() -> String {
    std::fs::read_to_string("/etc/hostname").ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| "This computer".into())
}

/// A notice that opens the window on a click.
fn notify(title: &str, body: &str) {
    let mut cmd = Command::new("notify-send");
    cmd.args(["-a", "Ads", "-i", "soroi-ads", "--action=default=Open", title, body]).stdin(Stdio::null()).stderr(Stdio::null());
    std::thread::spawn(move || {
        if cmd.output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "default") {
            window::open();
        }
    });
}

/// Asks for a run, like "Look now" on the web.
pub fn look_now() {
    std::thread::spawn(|| {
        if let Some(account) = Account::load()
            && let Err(e) = Api::new(&account).post("look", json!({}))
        {
            eprintln!("soroi-ads: {e}");
        }
        crate::status::wake();
    });
}

/// Starts the tray process when none works yet.
pub fn ensure() {
    if let Some(lock) = crate::status::lock() {
        drop(lock);
        crate::autostart::spawn_tray();
    }
}
