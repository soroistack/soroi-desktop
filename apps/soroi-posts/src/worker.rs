//! The work of the tray process: it asks Soroi Posts what is due, and runs Claude for it. It looks for threads and
//! fills in replies, each with at most one Claude at a time. The person's Enter sends a filled-in reply (`post`).

use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;

use crate::account::Account;
use crate::claude::{self, Login, Tools};
use crate::identity;
use crate::mcp::{Fill, Job};
use crate::model::{Item, State, network_name};
use crate::remote::{Api, ApiError};
use crate::rove::{self, Rove, tab_and_url};
use crate::settings::Settings;
use crate::status::{self, Ready, Status};
use crate::{prompts, window};

const POLL: Duration = Duration::from_secs(15);
const LOOK_LIMIT: Duration = Duration::from_secs(25 * 60);
const FILL_LIMIT: Duration = Duration::from_secs(4 * 60);

#[derive(Default)]
pub struct Shared {
    pub state: Option<State>,
    pub status: Status,
}

/// A Claude at work.
struct Busy {
    child: Child,
    until: Instant,
    output: PathBuf,
    late: bool,
}

impl Busy {
    fn start(login: &Login, prompt: &str, job: &Job, tools: Tools, limit: Duration, log: &str) -> Result<Busy, String> {
        let output = status::dir().ok_or("No runtime folder.")?.join(log);
        let child = claude::start(login, prompt, &job.to_json(), tools, &output)?;
        Ok(Busy { child, until: Instant::now() + limit, output, late: false })
    }

    fn pid(&self) -> Option<i32> {
        Some(self.child.id() as i32)
    }

    fn ended(&mut self) -> Option<ExitStatus> {
        if !self.late && Instant::now() > self.until {
            self.late = true;
            status::stop(self.pid());
        }
        self.child.try_wait().ok().flatten()
    }

    fn why(&self, exit: ExitStatus) -> String {
        if self.late {
            "It took too long, so the app stopped it.".into()
        } else if stopped(exit) {
            "It was stopped.".into()
        } else {
            claude::reason(&std::fs::read_to_string(&self.output).unwrap_or_default())
        }
    }
}

struct Worker {
    shared: Arc<Mutex<Shared>>,
    wake: Box<dyn Fn() + Send>,
    status: Status,
    look: Option<Busy>,
    /// The Rove that opened only for the look. It closes after it.
    opened: Option<Vec<String>>,
    fill: Option<Busy>,
    /// The brand's own Rove, where the fill works.
    fill_space: String,
}

/// Works until the process ends.
pub fn run(shared: Arc<Mutex<Shared>>, wake: impl Fn() + Send + 'static) {
    let old = Status::load();
    // Left over from a tray process that ended in the middle of a run.
    if let (Some(run), Some(account)) = (&old.run, Account::load()) {
        let _ = Api::new(&account).finish_run(run, "The app on this computer closed before it was done.", true);
    }
    let status = Status { ready: old.ready, ..Status::default() };
    let mut w = Worker {
        shared,
        wake: Box::new(wake),
        status,
        look: None,
        opened: None,
        fill: None,
        fill_space: String::new(),
    };
    w.publish(None);
    let mut next = Instant::now();
    loop {
        if let Some(exit) = w.look.as_mut().and_then(Busy::ended) {
            w.looked(exit);
            next = Instant::now();
        }
        if let Some(exit) = w.fill.as_mut().and_then(Busy::ended) {
            w.filled(exit);
            next = Instant::now();
        }
        if status::woken() || Instant::now() >= next {
            w.tick();
            next = Instant::now() + POLL;
        }
        std::thread::sleep(Duration::from_millis(250));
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
            self.status.problem = "Connect to Soroi Posts first".into();
            self.status.ready = None;
            return self.publish(Some(State::default()));
        };
        let api = Api::new(&account);
        let state = match api.state(settings.work.then(computer).as_deref()) {
            Ok(s) => s,
            Err(e) => {
                self.status.problem = match e {
                    ApiError::Unauthorized => "Connect to Soroi Posts again".into(),
                    e => e.to_string(),
                };
                return self.publish(None);
            }
        };
        self.drop_moved(&settings, &state);
        // Enter goes first: the person waits for it.
        let done = self.start_fill(&settings, &api, &state).and_then(|()| self.start_look(&settings, &api, &state));
        self.status.problem = done.err().unwrap_or_default();
        self.publish(Some(state));
    }

    /// The person took back, skipped or sent the text that is on the page or on its way there. The tab closes when
    /// they took it back or skipped it. After a problem it stays, because they may have to sign in there.
    fn drop_moved(&mut self, settings: &Settings, state: &State) {
        let gone = |id: &str| !state.outgoing.iter().any(|i| i.id == id && !i.unclear());
        let unwanted = |id: &str| {
            state.waiting.iter().any(|i| i.id == id && i.error.is_none())
                || state.decided.iter().any(|i| i.id == id && i.status == "skipped")
        };
        let mut close = None;
        if let Some(ready) = self.status.ready.take_if(|r| gone(&r.item)) {
            close = unwanted(&ready.item).then_some((ready.tab, ready.space));
        }
        if self.status.item.as_deref().is_some_and(|id| gone(id) && unwanted(id)) {
            status::stop(self.status.fill);
            close = self.status.tab.take().map(|tab| (tab, self.fill_space.clone()));
        }
        if let (Some((tab, space)), Ok(login)) = (close, claude::pick(&settings.login))
            && let Ok(command) = brand_rove(&login, &space)
        {
            rove::close(&command, tab);
        }
    }

    /// Opens the page of the next text in front of the person, and lets Claude fill it in.
    fn start_fill(&mut self, settings: &Settings, api: &Api, state: &State) -> Result<(), String> {
        // One page at a time, so the next one does not cover the page the person looks at.
        if self.fill.is_some() || self.status.ready.is_some() {
            return Ok(());
        }
        let asked = status::asked();
        let Some(item) = state.outgoing.iter().find(|i| i.status == "approved" && asked.contains(&i.id)) else {
            return Ok(());
        };
        let login = claude::pick(&settings.login)?;
        Ready::take();
        let started = brand_rove(&login, &item.space).and_then(|command| open(&command, item)).and_then(|tab| {
            let job = Job::Fill(Fill {
                item: item.id.clone(),
                space: item.space.clone(),
                network: item.network.clone(),
                handle: item.handle.clone(),
                tab,
                open: item.url.clone(),
                text: item.text.clone().unwrap_or_default(),
            });
            Ok((tab, Busy::start(&login, prompts::FILL, &job, Tools::None, FILL_LIMIT, "soroi-posts-fill.log")?))
        });
        match started {
            Ok((tab, busy)) => {
                (self.status.item, self.status.fill, self.status.tab) = (Some(item.id.clone()), busy.pid(), Some(tab));
                self.fill = Some(busy);
                self.fill_space = item.space.clone();
            }
            Err(e) => {
                let _ = api.give_back(&item.id, &e);
                status::wake();
            }
        }
        Ok(())
    }

    fn start_look(&mut self, settings: &Settings, api: &Api, state: &State) -> Result<(), String> {
        if !settings.work || self.look.is_some() {
            return Ok(());
        }
        if let Some(missing) = state.missing() {
            return Err(missing.into());
        }
        let Some(brand) = state.due(chrono::Local::now()) else { return Ok(()) };
        let login = claude::pick(&settings.login)?;
        let command = brand_rove(&login, &brand.space)?;
        if rove::wake(&command)? {
            self.opened = Some(command);
        }
        let run = api
            .post("start-run", json!({ "brandId": brand.id, "agentName": computer() }))
            .map_err(|e| e.to_string())?;
        let run = run["runId"].as_str().unwrap_or_default().to_string();
        let job = Job::Look { run: run.clone(), brand: brand.id.clone(), space: brand.space.clone() };
        match Busy::start(&login, prompts::LOOK, &job, Tools::WebSearch, LOOK_LIMIT, "soroi-posts-look.log") {
            Ok(busy) => {
                (self.status.run, self.status.look) = (Some(run), busy.pid());
                self.look = Some(busy);
                Ok(())
            }
            Err(e) => {
                let _ = api.finish_run(&run, &e, true);
                Err(e)
            }
        }
    }

    fn looked(&mut self, exit: ExitStatus) {
        let (Some(busy), Some(id)) = (self.look.take(), self.status.run.take()) else { return };
        // Claude's tools are in its group and end with it, also when Claude crashed.
        status::stop(self.status.look.take());
        if let Some(command) = self.opened.take() {
            rove::sleep(&command);
        }
        let Some(account) = Account::load() else { return };
        let api = Api::new(&account);
        let why = busy.why(exit);
        // The server refuses this when Claude has already said how it ended.
        if api.finish_run(&id, &why, true).is_ok() {
            if !stopped(exit) || busy.late {
                notify("The run failed", &why);
            }
            return;
        }
        let Ok(state) = api.state(None) else { return };
        let Some(run) = state.runs.iter().find(|r| r.id == id) else { return };
        if run.state == "failed" {
            notify("The run failed", &run.summary);
        } else if run.items > 0 {
            notify(&format!("{} new for {}", run.items, run.brand), &run.summary);
        }
    }

    fn filled(&mut self, exit: ExitStatus) {
        let (Some(busy), Some(id)) = (self.fill.take(), self.status.item.take()) else { return };
        status::stop(self.status.fill.take());
        self.status.tab = None;
        let Some(account) = Account::load() else { return };
        let api = Api::new(&account);
        let ready = Ready::take().filter(|r| r.item == id);
        // The server refuses it when Claude gave up by itself, or when the person took the text back.
        if ready.is_none() {
            let _ = api.give_back(&id, &busy.why(exit));
        }
        self.status.ready = ready;
        let Ok(state) = api.state(None) else { return };
        let Some(item) = state.queue().find(|i| i.id == id) else { return };
        let name = network_name(&item.network);
        if self.status.ready.is_some() && item.status == "approved" {
            notify(
                &format!("Ready to post on {name}"),
                &format!("From {}. Look at it in Rove, then press Enter in Posts.", item.handle),
            );
        } else if let Some(error) = &item.error {
            notify(&format!("Could not fill it in on {name}"), error);
        }
    }
}

/// Opens the thread in the brand's own Rove, in front of the person. Fails before that when another account is signed in.
fn open(rove_command: &[String], item: &Item) -> Result<i64, String> {
    // The address goes to Rove as an argument, so nothing but a page of a network may pass.
    crate::mcp::site(&item.url).ok_or("This page is not on a social network that Posts knows.")?;
    rove::wake(rove_command)?;
    identity::check(&mut Rove::connect(rove_command)?, &item.network, &item.handle)?;
    rove::show(rove_command, &item.url)
}

/// The Rove of a brand, over the Claude login that Rove let in.
fn brand_rove(login: &Login, space: &str) -> Result<Vec<String>, String> {
    rove::of_brand(login.rove.as_deref().unwrap_or_default(), space)
}

/// Opens a page in the brand's own Rove, so nobody answers there by hand from a personal account.
pub fn open_for_brand(space: String, urls: Vec<String>) {
    std::thread::spawn(move || {
        let opened = claude::pick(&Settings::load().login).and_then(|login| {
            let command = brand_rove(&login, &space)?;
            rove::wake(&command)?;
            urls.iter().try_for_each(|url| rove::start(&command, url))
        });
        if let Err(e) = opened {
            notify("Could not open Rove", &e);
        }
    });
}

/// The person looked at the filled-in page and pressed Enter: clicks the button that sends it, once.
pub fn post(api: &Api, ready: &Ready) -> Result<(), String> {
    let login = claude::pick(&Settings::load().login)?;
    let mut rove = Rove::connect(&brand_rove(&login, &ready.space)?)?;
    let button = json!({ "tab": ready.tab, "element": ready.button });
    // The person can sign in as somebody else after the text was filled in.
    if let Err(e) = identity::check(&mut rove, &ready.network, &ready.handle) {
        return api.give_back(&ready.item, &e).map(|_| ()).map_err(|e| e.to_string());
    }
    // Element ids start over on each page, so the same id on another page is another button.
    let same = rove
        .call("snapshot", button.clone())
        .is_ok_and(|page| tab_and_url(page["text"].as_str().unwrap_or_default()).1 == Some(ready.url.as_str()));
    let done = if !same {
        api.give_back(
            &ready.item,
            "The page in Rove changed, so nothing was sent from here. Did you send it there yourself?",
        )
    } else {
        api.post("start-posting", json!({ "itemId": ready.item })).and_then(|_| {
            let mut body = json!({ "itemId": ready.item });
            match rove.call("click", button) {
                Ok(page) => {
                    let url = tab_and_url(page["text"].as_str().unwrap_or_default()).1;
                    let same_site = |u: &str| crate::mcp::site(u) == crate::mcp::site(&ready.url);
                    if let Some(url) = url.filter(|u| *u != ready.url && same_site(u) && is_post(u)) {
                        body["url"] = json!(url);
                    }
                }
                Err(e) => body["error"] = json!(e),
            }
            api.post("finish-posting", body)
        })
    };
    done.map(|_| ()).map_err(|e| e.to_string())
}

/// Some sites go back to the feed. Only the address of a post or a comment is worth keeping.
fn is_post(url: &str) -> bool {
    ["/status/", "/post/", "/posts/", "/p/", "/comments/", "/update/", "item?id=", "story_fbid="]
        .iter()
        .any(|part| url.contains(part))
}

fn stopped(exit: ExitStatus) -> bool {
    use std::os::unix::process::ExitStatusExt;
    exit.signal() == Some(libc::SIGTERM) || exit.code() == Some(128 + libc::SIGTERM)
}

/// The name the web app shows for this computer.
pub fn computer() -> String {
    std::fs::read_to_string("/etc/hostname")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "This computer".into())
}

/// A notice that brings the window to the front on a click.
fn notify(title: &str, body: &str) {
    let mut cmd = Command::new("notify-send");
    cmd.args(["-a", "Posts", "-i", "soroi-posts", "--action=default=Open", title, body])
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    std::thread::spawn(move || {
        if cmd.output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "default") {
            window::raise();
        }
    });
}

/// Asks for a run, like "Look now" on the web.
pub fn look_now() {
    std::thread::spawn(|| {
        if let Some(account) = Account::load()
            && let Err(e) = Api::new(&account).post("look", json!({}))
        {
            eprintln!("soroi-posts: {e}");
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
