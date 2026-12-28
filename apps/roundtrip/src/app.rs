use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant, SystemTime};

use eframe::egui::{self, Align2, Id, Margin, Order, Rect, Sense, Ui, ViewportCommand, vec2};

use crate::http::{Answer, Jar, Request};
use crate::json::View;
use crate::model::{Api, Case, Endpoint, Flow, Server, Step};
use crate::run::{self, Done, Input, Problem, Session};
use crate::settings::Settings;
use crate::store::{Call, Draft, Local, Store};
use crate::theme::parts::{self, Icon};
use crate::theme::{self, Choice, Palette, Theme, W};
use crate::values::{self, Values};
use crate::{demo, drift, openapi, views};

/// Seconds between looks for what agents wrote.
const POLL: f32 = 1.0;
/// Seconds between looks for changed route files.
const DRIFT: f32 = 5.0;
/// Typing is saved this long after the last key.
const SAVE_DELAY: Duration = Duration::from_millis(600);

#[derive(Default)]
pub struct Options {
    pub project: Option<String>,
    pub theme: Option<Choice>,
    pub demo: bool,
}

impl Options {
    pub fn parse(args: &[String]) -> Result<Options, String> {
        let mut o = Options::default();
        let mut it = args.iter();
        while let Some(a) = it.next() {
            match a.as_str() {
                "--theme" => {
                    let v = it.next().ok_or("--theme needs a value")?;
                    o.theme = Some(Choice::from_key(v).ok_or("unknown theme")?);
                }
                "--demo" => o.demo = true,
                s if s.starts_with("--") => return Err(format!("unknown argument {a}")),
                s if o.project.is_none() => o.project = Some(s.into()),
                _ => return Err("give one project".into()),
            }
        }
        Ok(o)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum At {
    Endpoint(String),
    Flow(String),
}

impl At {
    fn text(&self) -> &str {
        match self {
            At::Endpoint(s) | At::Flow(s) => s,
        }
    }
}

pub struct Project {
    pub id: String,
    pub api: Api,
    pub local: Local,
    api_stamp: Option<SystemTime>,
    local_stamp: Option<SystemTime>,
    /// Route files that changed after the description was written.
    pub changed: Vec<String>,
}

/// What came back from a call.
pub struct Shown {
    pub result: Result<(Request, Answer), Problem>,
    pub view: View,
    pub expect: Option<u16>,
    pub saved: Values,
    pub at: i64,
}

impl Shown {
    fn new(r: Result<Done, Problem>, expect: Option<u16>) -> Shown {
        let (saved, view) = match &r {
            Ok(d) => (d.saved.clone(), View::new(&d.answer.body)),
            Err(_) => Default::default(),
        };
        Shown { result: r.map(|d| (d.request, d.answer)), view, expect, saved, at: crate::format::now() }
    }

    /// A call from calls.json.
    fn old(c: &Call) -> Shown {
        let body = c.body.clone().into_bytes();
        let request = Request { url: c.url.clone(), ..Request::default() };
        let answer = Answer { status: c.status, headers: c.headers.clone(), body, ms: c.ms, cut: false };
        Shown {
            view: View::new(&answer.body),
            result: if c.error.is_empty() { Ok((request, answer)) } else { Err(Problem::Send(c.error.clone())) },
            expect: c.expect,
            saved: Values::new(),
            at: c.at,
        }
    }

    pub fn status(&self) -> Option<u16> {
        self.result.as_ref().ok().map(|r| r.1.status)
    }

    pub fn passed(&self) -> bool {
        self.status().is_some_and(|s| run::passes(self.expect, s))
    }
}

/// What the person asked to send.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Send,
    Cases,
    Flow,
}

pub struct Running {
    pub act: Act,
    pub since: Instant,
    /// The endpoint or flow it is for.
    pub at: At,
    /// The step that waits for its answer.
    pub step: usize,
    cancel: Arc<AtomicBool>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Answer,
    Headers,
    Described,
}

pub enum Modal {
    Projects {
        query: String,
        at: usize,
    },
    /// `old` is the server that the fields change. None adds a new one.
    Servers {
        old: Option<String>,
        name: String,
        url: String,
        live: bool,
    },
    UpToDate,
    Live(Act),
    SaveCase {
        name: String,
    },
    Import {
        from: String,
    },
    Forget {
        id: String,
        name: String,
    },
    Keys,
}

struct Toast {
    ok: bool,
    title: String,
    detail: String,
    at: Instant,
}

/// Answers from threads. `epoch` tells which open project and server an answer is for.
enum Msg {
    Done { epoch: u64, key: String, case: String, shown: Box<Shown> },
    Step { epoch: u64, flow: String, i: usize, shown: Option<Box<Shown>> },
    End { epoch: u64, session: Box<Session> },
    Drift { epoch: u64, files: Vec<String> },
    Imported(Result<String, String>),
}

pub struct App {
    pub demo: bool,
    /// The store of the person while the demo is open.
    own_store: Option<Store>,
    pub store: Store,
    pub settings: Settings,
    ctx: egui::Context,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    /// Id and name.
    pub projects: Vec<(String, String)>,
    pub project: Option<Project>,
    /// Why the open project cannot be shown.
    pub broken: Option<String>,
    epoch: u64,
    polled: Instant,
    drifted: Option<Instant>,

    pub at: Option<At>,
    pub input: Input,
    /// The case whose input is in the form. None after a change.
    pub case: Option<String>,
    /// The values of the current server.
    pub values: Values,
    jars: HashMap<String, Jar>,
    dirty: Option<Instant>,

    /// By endpoint and case. The case is empty for an input that the person typed.
    answers: HashMap<(String, String), Rc<Shown>>,
    pub flows: HashMap<String, Vec<Option<Rc<Shown>>>>,
    pub step: usize,
    pub running: Option<Running>,
    pub tab: Tab,

    pub query: String,
    pub focus_search: bool,
    pub list_open: bool,
    /// Scrolls the selected row of the list into view once.
    pub reveal: bool,
    pub modal: Option<Modal>,
    pub theme_menu: bool,
    pub theme_button: Rect,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    pub bug: soroi_desktop_report::BugDialog,
    toast: Option<Toast>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        theme::install(&cc.egui_ctx);
        let mut settings = if opts.demo { Settings::default() } else { Settings::load() };
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        let (tx, rx) = mpsc::channel();
        let mut app = App {
            demo: false,
            own_store: None,
            store: Store::open().unwrap_or(Store { root: PathBuf::from("roundtrip") }),
            settings,
            ctx: cc.egui_ctx.clone(),
            tx,
            rx,
            projects: Vec::new(),
            project: None,
            broken: None,
            epoch: 0,
            polled: Instant::now(),
            drifted: None,
            at: None,
            input: Input::default(),
            case: None,
            values: Values::new(),
            jars: HashMap::new(),
            dirty: None,
            answers: HashMap::new(),
            flows: HashMap::new(),
            step: 0,
            running: None,
            tab: Tab::Answer,
            query: String::new(),
            focus_search: false,
            list_open: false,
            reveal: false,
            modal: None,
            theme_menu: false,
            theme_button: Rect::NOTHING,
            system_palette: theme::detect_system(),
            applied: None,
            bug: Default::default(),
            toast: None,
        };
        if opts.demo {
            app.open_demo();
        } else {
            app.list_projects();
            let want = opts.project.map_or(app.settings.project.clone(), |p| crate::store::slug(&p));
            let id = app.projects.iter().find(|p| p.0 == want).or(app.projects.first()).map(|p| p.0.clone());
            if let Some(id) = id {
                app.open(&id);
            }
        }
        app
    }

    pub fn open_demo(&mut self) {
        match demo::start() {
            Ok(store) => {
                self.own_store = Some(std::mem::replace(&mut self.store, store));
                self.demo = true;
                self.list_projects();
                self.open(demo::ID);
            }
            Err(e) => self.toast(false, "The demo does not start", &e),
        }
    }

    pub fn leave_demo(&mut self) {
        let Some(own) = self.own_store.take() else { return };
        let _ = std::fs::remove_dir_all(&self.store.root);
        self.store = own;
        self.demo = false;
        self.close();
        self.list_projects();
        if let Some(id) = self.projects.first().map(|p| p.0.clone()) {
            self.open(&id);
        }
    }

    // Projects

    fn list_projects(&mut self) {
        let name = |id: String| {
            let name = self.store.api(&id).map_or(id.clone(), |a| a.name);
            (id, name)
        };
        self.projects = self.store.ids().into_iter().map(name).collect();
    }

    /// Nothing is open. What runs has no place to answer to.
    fn close(&mut self) {
        self.flush();
        self.stop();
        self.epoch += 1;
        self.project = None;
        self.broken = None;
        self.at = None;
        self.answers.clear();
        self.flows.clear();
        self.jars.clear();
        self.values.clear();
        self.query.clear();
        self.drifted = None;
    }

    pub fn open(&mut self, id: &str) {
        self.close();
        self.settings.project = id.into();
        if !self.demo {
            self.settings.save();
        }
        let api_stamp = self.store.stamp(id, "api.json");
        let api = match self.store.api(id) {
            Ok(a) => a,
            Err(e) => {
                self.broken = Some(e);
                Api::default()
            }
        };
        let local_stamp = self.store.stamp(id, "local.json");
        let local = self.store.local(id);
        self.ctx.send_viewport_cmd(ViewportCommand::Title(format!("{} \u{b7} Roundtrip", api.name)));
        let at = local.at.clone();
        self.project = Some(Project { id: id.into(), api, local, api_stamp, local_stamp, changed: Vec::new() });
        self.load_values();
        self.load_answers();
        let api = &self.api();
        let first = || api.flows.first().map(|f| At::Flow(f.id.clone()));
        let first = || first().or(api.endpoints.first().map(|e| At::Endpoint(e.key())));
        let last = [At::Endpoint(at.clone()), At::Flow(at)].into_iter().find(|a| has(api, a));
        if let Some(a) = last.or_else(first) {
            self.select(a);
        }
        self.reveal = true;
    }

    pub fn api(&self) -> Api {
        self.project.as_ref().map(|p| p.api.clone()).unwrap_or_default()
    }

    pub fn server(&self) -> Option<Server> {
        self.project.as_ref().and_then(|p| p.local.current(&p.api))
    }

    fn load_values(&mut self) {
        let Some(p) = &self.project else { return };
        self.values = self.server().map(|s| p.local.values_of(&s.name)).unwrap_or_default();
    }

    /// The answers from the last time on this server.
    fn load_answers(&mut self) {
        self.answers.clear();
        let (Some(p), Some(s)) = (&self.project, self.server()) else { return };
        for c in self.store.calls(&p.id).iter().rev().filter(|c| c.server == s.name) {
            let known = p.api.endpoint(&c.key).is_some_and(|e| self.cases(e).iter().any(|x| x.0.name == c.part_of));
            let case = if known { c.part_of.clone() } else { String::new() };
            self.answers.insert((c.key.clone(), case), Rc::new(Shown::old(c)));
        }
    }

    /// The answer to the input in the form.
    pub fn answer(&self) -> Option<Rc<Shown>> {
        let Some(At::Endpoint(k)) = &self.at else { return None };
        self.answers.get(&(k.clone(), self.case.clone().unwrap_or_default())).cloned()
    }

    /// Whether a case did what it should. None when nobody sent it.
    pub fn passed(&self, key: &str, case: &str) -> Option<bool> {
        self.answers.get(&(key.to_string(), case.to_string())).map(|a| a.passed())
    }

    /// The same for all cases of an endpoint.
    pub fn all_passed(&self, key: &str) -> Option<bool> {
        let mut all = self.answers.iter().filter(|(k, _)| k.0 == key).map(|(_, a)| a.passed()).peekable();
        all.peek()?;
        Some(all.all(|ok| ok))
    }

    pub fn use_server(&mut self, name: &str) {
        self.flush();
        self.stop();
        self.epoch += 1;
        self.change_local(|l| l.server = name.into());
        self.load_values();
        self.load_answers();
        self.flows.clear();
    }

    pub fn change_local(&mut self, f: impl FnOnce(&mut Local)) {
        let Some(p) = &mut self.project else { return };
        match self.store.change_local(&p.id, f) {
            Ok(l) => {
                p.local = l;
                p.local_stamp = self.store.stamp(&p.id, "local.json");
            }
            Err(e) => self.toast(false, "Cannot save", &e),
        }
    }

    pub fn forget(&mut self, id: &str) {
        self.dirty = None;
        self.close();
        if let Err(e) = self.store.remove(id) {
            self.toast(false, "Cannot forget it", &e);
        }
        self.list_projects();
        if let Some(id) = self.projects.first().map(|p| p.0.clone()) {
            self.open(&id);
        }
    }

    /// Shows what agents wrote since the last look.
    fn poll(&mut self) {
        self.ctx.request_repaint_after(Duration::from_secs_f32(POLL));
        if self.polled.elapsed().as_secs_f32() < POLL {
            return;
        }
        self.polled = Instant::now();
        if self.store.ids() != self.projects.iter().map(|p| p.0.clone()).collect::<Vec<_>>() {
            let old: Vec<String> = self.projects.iter().map(|p| p.0.clone()).collect();
            self.list_projects();
            let new = self.projects.iter().find(|p| !old.contains(&p.0)).cloned();
            let open = self.project.as_ref().is_some_and(|p| self.projects.iter().any(|x| x.0 == p.id));
            match new {
                Some((id, _)) if !open => self.open(&id),
                Some((_, name)) => self.toast(true, &format!("New project: {name}"), "Ctrl O opens it"),
                None if !open => self.close(),
                None => {}
            }
        }
        let Some(p) = &mut self.project else { return };
        let api_stamp = self.store.stamp(&p.id, "api.json");
        if api_stamp != p.api_stamp {
            p.api_stamp = api_stamp;
            match self.store.api(&p.id) {
                Ok(api) => {
                    self.broken = None;
                    self.drifted = None;
                    let news = news(&p.api, &api);
                    p.api = api;
                    self.follow();
                    if !news.is_empty() {
                        self.toast(true, "Updated by your agent", &news);
                    }
                }
                Err(e) => self.broken = Some(e),
            }
        }
        if self.dirty.is_none()
            && self.running.is_none()
            && let Some(p) = &mut self.project
        {
            let stamp = self.store.stamp(&p.id, "local.json");
            if stamp != p.local_stamp {
                p.local_stamp = stamp;
                p.local = self.store.local(&p.id);
                self.load_values();
            }
        }
        if self.drifted.is_none_or(|d| d.elapsed().as_secs_f32() > DRIFT)
            && let Some(p) = &self.project
        {
            self.drifted = Some(Instant::now());
            let (api, epoch) = (p.api.clone(), self.epoch);
            self.thread(move || Msg::Drift { epoch, files: drift::changed(&api, Path::new(&api.folder)) });
        }
    }

    /// Keeps the open page in step with a new description.
    fn follow(&mut self) {
        let api = self.api();
        match self.at.clone() {
            Some(a) if has(&api, &a) => {
                // The form keeps what the person typed.
                if let At::Endpoint(k) = &a
                    && let Some(e) = api.endpoint(k)
                    && self.case.is_some()
                {
                    let c = e.cases.iter().find(|c| Some(&c.name) == self.case.as_ref()).cloned();
                    self.fill_in(e, c);
                }
                if let At::Flow(id) = &a {
                    self.flows.remove(id);
                    self.step = 0;
                }
            }
            _ => {
                self.at = None;
                let first = api.flows.first().map(|f| At::Flow(f.id.clone()));
                if let Some(a) = first.or(api.endpoints.first().map(|e| At::Endpoint(e.key()))) {
                    self.select(a);
                }
            }
        }
    }

    // The open page

    pub fn select(&mut self, at: At) {
        if self.at.as_ref() == Some(&at) {
            return;
        }
        self.flush();
        self.step = 0;
        self.tab = Tab::Answer;
        if let Some(p) = &self.project
            && let At::Endpoint(k) = &at
            && let Some(e) = p.api.endpoint(k).cloned()
        {
            match p.local.drafts.get(k) {
                Some(d) => {
                    self.input = Input::from(d);
                    self.case = None;
                }
                None => {
                    let first = e.cases.first().cloned();
                    self.fill_in(&e, first);
                }
            }
        }
        self.at = Some(at);
        self.dirty = Some(Instant::now());
    }

    fn fill_in(&mut self, e: &Endpoint, c: Option<Case>) {
        self.input = c.as_ref().map_or_else(|| Input::of(e), |c| Input::case(e, c));
        self.case = c.map(|c| c.name);
    }

    pub fn endpoint(&self) -> Option<Endpoint> {
        match (&self.project, &self.at) {
            (Some(p), Some(At::Endpoint(k))) => p.api.endpoint(k).cloned(),
            _ => None,
        }
    }

    pub fn flow(&self) -> Option<Flow> {
        match (&self.project, &self.at) {
            (Some(p), Some(At::Flow(id))) => p.api.flow(id).cloned(),
            _ => None,
        }
    }

    /// The described cases, then the person's own. The flag marks the own ones.
    pub fn cases(&self, e: &Endpoint) -> Vec<(Case, bool)> {
        let own = self.project.as_ref().and_then(|p| p.local.cases.get(&e.key())).cloned().unwrap_or_default();
        e.cases.iter().cloned().map(|c| (c, false)).chain(own.into_iter().map(|c| (c, true))).collect()
    }

    pub fn pick_case(&mut self, name: &str) {
        let Some(e) = self.endpoint() else { return };
        let c = self.cases(&e).into_iter().map(|c| c.0).find(|c| c.name == name);
        self.fill_in(&e, c);
        let key = e.key();
        self.dirty = None;
        self.change_local(|l| {
            l.drafts.remove(&key);
        });
    }

    pub fn move_case(&mut self, step: isize) {
        let Some(e) = self.endpoint() else { return };
        let all: Vec<String> = self.cases(&e).into_iter().map(|c| c.0.name).collect();
        if all.is_empty() {
            return;
        }
        let at = self.case.as_ref().and_then(|c| all.iter().position(|n| n == c));
        let next = at.map_or(0, |i| (i as isize + step).rem_euclid(all.len() as isize) as usize);
        self.pick_case(&all[next]);
    }

    pub fn save_case(&mut self, name: &str) {
        let Some(e) = self.endpoint() else { return };
        let status = self.answer().and_then(|a| a.status()).unwrap_or(200);
        let text = &self.input.body;
        let body = serde_json::from_str(text).unwrap_or_else(|_| text.as_str().into());
        // An empty param says "not sent", also when the param has an example.
        let param = |p: &crate::model::Param| {
            let v = self.input.params.get(&p.name).filter(|v| !v.is_empty());
            (p.name.clone(), v.map_or(serde_json::Value::Null, |v| v.as_str().into()))
        };
        let case = Case {
            name: name.into(),
            params: e.params.iter().map(param).collect(),
            body: e.body.is_some().then_some(body),
            auth: (self.input.auth != e.auth).then_some(self.input.auth),
            expect: status,
            ..Case::default()
        };
        let key = e.key();
        self.dirty = None;
        self.change_local(|l| {
            l.drafts.remove(&key);
            let own = l.cases.entry(key).or_default();
            own.retain(|c| c.name != case.name);
            own.push(case);
        });
        self.case = Some(name.into());
    }

    pub fn remove_case(&mut self, name: &str) {
        let Some(e) = self.endpoint() else { return };
        self.change_local(|l| {
            if let Some(own) = l.cases.get_mut(&e.key()) {
                own.retain(|c| c.name != name);
            }
        });
        if self.case.as_deref() == Some(name) {
            self.case = None;
        }
    }

    /// The person typed in the form.
    pub fn edited(&mut self) {
        // The last answer stays on the screen until the next one.
        if let (Some(a), Some(At::Endpoint(k))) = (self.answer().filter(|_| self.case.is_some()), &self.at) {
            self.answers.insert((k.clone(), String::new()), a);
        }
        self.case = None;
        self.dirty = Some(Instant::now());
    }

    pub fn set_value(&mut self, name: &str, text: &str) {
        // A number stays a number in JSON. "0551" is a text.
        let v = match text.parse::<i64>() {
            Ok(n) if n.to_string() == text => n.into(),
            _ => text.into(),
        };
        self.values.insert(name.into(), v);
        self.dirty = Some(Instant::now());
    }

    /// Writes what was typed.
    fn flush(&mut self) {
        if self.dirty.take().is_none() {
            return;
        }
        let server = self.server().map(|s| s.name);
        let (values, at) = (self.values.clone(), self.at.clone());
        let draft = self.case.is_none().then(|| Draft::from(&self.input));
        let plain = self.endpoint().map(|e| Draft::from(&Input::of(&e)));
        self.change_local(|l| {
            if let Some(At::Endpoint(k)) = &at
                && let Some(d) = draft.filter(|d| Some(d) != plain.as_ref())
            {
                l.drafts.insert(k.clone(), d);
            }
            if let Some(a) = &at {
                l.at = a.text().into();
            }
            if let Some(s) = server {
                l.values.insert(s, values);
            }
        });
    }

    // Sending

    /// Asks first when the call changes data on a live server.
    pub fn ask(&mut self, act: Act) {
        if self.running.is_some() {
            return;
        }
        let Some(s) = self.server() else {
            self.modal = Some(Modal::Servers { old: None, name: "Local".into(), url: String::new(), live: false });
            return;
        };
        let writes = match (&act, self.endpoint(), self.flow()) {
            (Act::Flow, _, Some(f)) => {
                let api = self.api();
                f.steps.iter().any(|x| api.endpoint(&x.call).is_some_and(|e| !e.reads()))
            }
            (_, Some(e), _) => !e.reads(),
            _ => return,
        };
        if s.live && writes {
            self.modal = Some(Modal::Live(act));
        } else {
            self.go(act);
        }
    }

    pub fn go(&mut self, act: Act) {
        let (Some(p), Some(s), Some(at)) = (&self.project, self.server(), self.at.clone()) else { return };
        let (api, id, store) = (p.api.clone(), p.id.clone(), self.store.clone());
        let cancel = Arc::new(AtomicBool::new(false));
        let mut session = Session {
            values: self.values.clone(),
            jar: self.jars.get(&s.name).cloned().unwrap_or_default(),
            sign_in: true,
        };
        session.values.insert(values::RANDOM.into(), values::random());
        let (tx, ctx, epoch, stop) = (self.tx.clone(), self.ctx.clone(), self.epoch, cancel.clone());
        let tell = move |m: Msg| {
            let _ = tx.send(m);
            ctx.request_repaint();
        };
        let keep = move |c: Call, values: &Values, api: &Api| {
            if let Err(e) = store.add_call(&id, api, values, c) {
                eprintln!("roundtrip: {e}");
            }
        };
        self.tab = Tab::Answer;
        match &act {
            Act::Send => {
                let Some(e) = self.endpoint() else { return };
                let (input, key) = (self.input.clone(), e.key());
                let case = self.case.clone().unwrap_or_default();
                let expect = self.cases(&e).iter().find(|c| c.0.name == case).map(|c| c.0.expect);
                std::thread::spawn(move || {
                    let r = run::call(&api, &e, &input, &s.url, &BTreeMap::new(), &mut session);
                    keep(Call::new(&key, &s.name, &case, expect, &r), &session.values, &api);
                    let shown = Box::new(Shown::new(r, expect));
                    tell(Msg::Done { epoch, key, case, shown });
                    tell(Msg::End { epoch, session: Box::new(session) });
                });
            }
            Act::Cases => {
                let Some(e) = self.endpoint() else { return };
                let (cases, key) = (self.cases(&e), e.key());
                std::thread::spawn(move || {
                    for (c, _) in cases {
                        if stop.load(Ordering::Relaxed) {
                            break;
                        }
                        session.values.insert(values::RANDOM.into(), values::random());
                        let r = run::call(&api, &e, &Input::case(&e, &c), &s.url, &BTreeMap::new(), &mut session);
                        keep(Call::new(&key, &s.name, &c.name, Some(c.expect), &r), &session.values, &api);
                        let shown = Box::new(Shown::new(r, Some(c.expect)));
                        tell(Msg::Done { epoch, key: key.clone(), case: c.name, shown });
                    }
                    tell(Msg::End { epoch, session: Box::new(session) });
                });
            }
            Act::Flow => {
                let Some(f) = self.flow() else { return };
                self.flows.insert(f.id.clone(), f.steps.iter().map(|_| None).collect());
                self.step = 0;
                std::thread::spawn(move || {
                    let mut calls = Vec::new();
                    run::flow(&api, &f, &s.url, &mut session, &stop, |i, r| {
                        let step: &Step = &f.steps[i];
                        if let Some(r) = r {
                            calls.push(Call::new(&step.call, &s.name, &f.name, step.expect, r));
                        }
                        let shown = r.map(|r| Box::new(Shown::new(r.clone(), step.expect)));
                        tell(Msg::Step { epoch, flow: f.id.clone(), i, shown });
                    });
                    for c in calls {
                        keep(c, &session.values, &api);
                    }
                    tell(Msg::End { epoch, session: Box::new(session) });
                });
            }
        }
        self.running = Some(Running { act, since: Instant::now(), at, step: 0, cancel });
    }

    pub fn can_sign_in(&self, e: &Endpoint) -> bool {
        let api = self.api();
        self.input.auth && api.header_values().iter().any(|n| api.filler(n, &e.key()).is_some())
    }

    /// Forgets who is signed in and sends again. The call then signs in first.
    pub fn sign_in_again(&mut self) {
        for n in self.api().header_values() {
            self.values.remove(&n);
        }
        self.ask(Act::Send);
    }

    pub fn stop(&mut self) {
        if let Some(r) = self.running.take() {
            r.cancel.store(true, Ordering::Relaxed);
            // The call on its way cannot be called back. Its answer belongs to the old epoch.
            self.epoch += 1;
        }
    }

    /// The call of the open endpoint for a terminal, with the real values in it.
    pub fn copy_curl(&mut self) {
        let (Some(e), Some(s)) = (self.endpoint(), self.server()) else { return };
        match run::build(&self.api(), &e, &self.input, &s.url, &self.values) {
            Ok(r) => {
                self.ctx.copy_text(run::curl(&r));
                self.toast(true, "Copied as curl", "");
            }
            Err(e) => self.toast(false, "Not ready to send", &e.to_string()),
        }
    }

    /// The call and its answer with a question, for the person's agent. Secret values are left out.
    pub fn agent_text(&self, e: &Endpoint, s: &Shown) -> String {
        let Some(p) = &self.project else { return String::new() };
        let r = s.result.clone().map(|(request, answer)| Done { request, answer, saved: Values::new() });
        let server = self.server().map(|s| s.name).unwrap_or_default();
        let mut c = Call::new(&e.key(), &server, "", s.expect, &r);
        c.hide(&p.api, &self.values);
        let source = if e.source.is_empty() { String::new() } else { format!("\nThe code: {}", e.source) };
        format!(
            "This call did not go as expected in Roundtrip ({}). Find out why. Fix the code, or the case when the case \
             is wrong.\n\n{}{source}",
            p.api.name,
            crate::cli::describe(&c)
        )
    }

    pub fn copy(&mut self, text: &str, what: &str) {
        self.ctx.copy_text(text.to_string());
        self.toast(true, &format!("Copied {what}"), "");
    }

    pub fn import(&mut self, from: &str) {
        let (store, from) = (self.store.clone(), from.trim().to_string());
        self.thread(move || {
            let all = || {
                let doc = openapi::load(&from)?;
                let name = doc["info"]["title"].as_str().unwrap_or("API");
                let id = crate::store::slug(name);
                let old = store.api(&id).unwrap_or_default();
                let mut api = old.clone();
                api.merge(openapi::patch(&doc, &old, &from)?).map_err(|bad| bad.join(", "))?;
                store.save_api(&id, &api)?;
                Ok(id)
            };
            Msg::Imported(all())
        });
    }

    fn thread(&self, f: impl FnOnce() -> Msg + Send + 'static) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(f());
            ctx.request_repaint();
        });
    }

    fn take_messages(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Done { epoch, key, case, shown } if epoch == self.epoch => {
                    self.answers.insert((key, case), Rc::from(shown));
                }
                Msg::Step { epoch, flow, i, shown } if epoch == self.epoch => {
                    self.step = i;
                    self.reveal = true;
                    if let Some(r) = &mut self.running {
                        r.step = i;
                    }
                    if let Some(list) = self.flows.get_mut(&flow)
                        && let Some(at) = list.get_mut(i)
                    {
                        *at = shown.map(Rc::from);
                    }
                }
                Msg::End { epoch, session } if epoch == self.epoch => {
                    let act = self.running.take().map(|r| r.act);
                    if act == Some(Act::Cases) {
                        self.show_failed();
                    }
                    self.values = session.values;
                    self.values.remove(values::RANDOM);
                    if let Some(s) = self.server() {
                        self.jars.insert(s.name, session.jar);
                    }
                    self.dirty = Some(Instant::now());
                }
                Msg::Drift { epoch, files } if epoch == self.epoch => {
                    if let Some(p) = &mut self.project {
                        p.changed = files;
                    }
                }
                Msg::Imported(Ok(id)) => {
                    self.list_projects();
                    self.open(&id);
                    self.toast(true, "Imported", "Ask your agent for cases and flows");
                }
                Msg::Imported(Err(e)) => self.toast(false, "Cannot import it", &e),
                _ => {}
            }
        }
    }

    /// After all cases ran, the first one that failed comes into the form.
    fn show_failed(&mut self) {
        let Some(e) = self.endpoint().filter(|_| self.case.is_some()) else { return };
        let failed = |c: &(Case, bool)| self.passed(&e.key(), &c.0.name) == Some(false);
        if let Some((c, _)) = self.cases(&e).into_iter().find(failed) {
            self.pick_case(&c.name);
        }
    }

    // The list

    /// The rows of the list from top to bottom: flows, then endpoints by group.
    pub fn groups(&self) -> Vec<(String, Vec<At>)> {
        let Some(p) = &self.project else { return Vec::new() };
        let q = self.query.trim().to_lowercase();
        let fits = |s: &[&str]| q.split_whitespace().all(|w| s.iter().any(|s| s.to_lowercase().contains(w)));
        let flows = p.api.flows.iter().filter(|f| fits(&[&f.name, &f.about, "flow"]));
        let mut all: Vec<(String, Vec<At>)> = vec![("Flows".into(), flows.map(|f| At::Flow(f.id.clone())).collect())];
        for e in p.api.endpoints.iter().filter(|e| fits(&[&e.method, &e.path, &e.name, &e.group])) {
            let name = if e.group.is_empty() { "Endpoints" } else { &e.group };
            match all.iter_mut().skip(1).find(|g| g.0 == name) {
                Some(g) => g.1.push(At::Endpoint(e.key())),
                None => all.push((name.into(), vec![At::Endpoint(e.key())])),
            }
        }
        all.retain(|g| !g.1.is_empty());
        all
    }

    pub fn move_row(&mut self, step: isize) {
        let rows: Vec<At> = self.groups().into_iter().flat_map(|g| g.1).collect();
        if rows.is_empty() {
            return;
        }
        let at = self.at.as_ref().and_then(|a| rows.iter().position(|r| r == a));
        let next = at.map_or(0, |i| (i as isize).saturating_add(step).clamp(0, rows.len() as isize - 1) as usize);
        self.select(rows[next].clone());
        self.reveal = true;
    }

    pub fn move_step(&mut self, step: isize) {
        let n = self.flow().map_or(0, |f| f.steps.len()) as isize;
        if n > 0 && self.running.is_none() {
            self.step = (self.step as isize + step).clamp(0, n - 1) as usize;
            self.reveal = true;
        }
    }

    // Look

    pub fn toast(&mut self, ok: bool, title: &str, detail: &str) {
        self.toast = Some(Toast { ok, title: title.into(), detail: detail.into(), at: Instant::now() });
    }

    pub fn system_palette(&self, ctx: &egui::Context) -> Palette {
        self.system_palette.unwrap_or_else(|| match ctx.system_theme() {
            Some(egui::Theme::Light) => Palette::RosePineDawn,
            _ => Palette::RosePine,
        })
    }

    pub fn system_detected(&self) -> bool {
        self.system_palette.is_some()
    }

    pub fn set_theme(&mut self, c: Choice) {
        self.settings.theme = c;
        self.save_settings();
    }

    pub fn set_crash_reports(&mut self, on: bool) {
        self.settings.crash_reports = on;
        self.save_settings();
    }

    fn save_settings(&self) {
        if !self.demo {
            self.settings.save();
        }
    }

    fn show_toast(&mut self, ctx: &egui::Context, t: &Theme) {
        let Some(toast) = &self.toast else { return };
        let age = toast.at.elapsed().as_secs_f32();
        let life = if toast.ok { 3.0 } else { 6.0 };
        if age > life {
            self.toast = None;
            return;
        }
        if age < 0.12 || age > life - 0.3 {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        let enter = 1.0 - (1.0 - (age / 0.12).clamp(0.0, 1.0)).powi(3);
        let alpha = ((life - age) / 0.3).clamp(0.0, 1.0) * enter;
        egui::Area::new(Id::unique("toast"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -44.0 + 8.0 * (1.0 - enter)))
            .interactable(false)
            .show(ctx, |ui| {
                ui.set_opacity(alpha);
                parts::float_frame(t).inner_margin(Margin { left: 14, right: 16, top: 10, bottom: 10 }).show(
                    ui,
                    |ui| {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                            let (ic, c) = if toast.ok { (Icon::Check, t.foam) } else { (Icon::X, t.love) };
                            parts::icon(ui.painter(), r.center(), ic, 15.0, c);
                            let title = egui::RichText::new(&toast.title).font(theme::font(W::SemiBold, 13.0));
                            ui.label(title.color(t.text));
                            if !toast.detail.is_empty() {
                                let d = egui::RichText::new(&toast.detail).font(theme::font(W::Medium, 12.0));
                                ui.label(d.color(t.subtle));
                            }
                        });
                    },
                );
            });
    }
}

fn has(api: &Api, at: &At) -> bool {
    match at {
        At::Endpoint(k) => api.endpoint(k).is_some(),
        At::Flow(id) => api.flow(id).is_some(),
    }
}

/// "2 new endpoints, 1 changed" between two versions of a description.
fn news(old: &Api, new: &Api) -> String {
    let added = |n: usize, word: &str| (n > 0).then(|| crate::format::count(n, word));
    let endpoints = new.endpoints.iter().filter(|e| old.endpoint(&e.key()).is_none()).count();
    let flows = new.flows.iter().filter(|f| old.flow(&f.id).is_none()).count();
    let changed = new.endpoints.iter().filter(|e| old.endpoint(&e.key()).is_some_and(|o| o != *e)).count()
        + new.flows.iter().filter(|f| old.flow(&f.id).is_some_and(|o| o != *f)).count();
    let gone = old.endpoints.iter().filter(|e| new.endpoint(&e.key()).is_none()).count();
    let all = [
        added(endpoints, "new endpoint"),
        added(flows, "new flow"),
        (changed > 0).then(|| format!("{changed} changed")),
        (gone > 0).then(|| format!("{gone} removed")),
    ];
    all.into_iter().flatten().collect::<Vec<_>>().join(", ")
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let palette = match self.settings.theme {
            Choice::Fixed(p) => p,
            Choice::System => self.system_palette(&ctx),
        };
        let t = palette.theme();
        if self.applied != Some(t) {
            let v = t.visuals();
            ctx.set_visuals_of(egui::Theme::Dark, v.clone());
            ctx.set_visuals_of(egui::Theme::Light, v);
            self.applied = Some(t);
        }
        crate::theme::window::title_bar(ui, &t, "Roundtrip");
        self.take_messages();
        self.poll();
        if let Some(d) = self.dirty {
            match SAVE_DELAY.checked_sub(d.elapsed()) {
                Some(left) => ctx.request_repaint_after(left),
                None => self.flush(),
            }
        }
        let dropped = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()));
        if let Some(p) = dropped.filter(|p| !p.as_os_str().is_empty()) {
            self.import(&p.display().to_string());
        }
        self.keys(&ctx);
        egui::Frame::NONE.fill(t.base).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            views::show(ui, &t, self);
        });
        views::modal::show(&ctx, &t, self);
        if self.theme_menu {
            views::theme_menu::show(&ctx, &t, self);
        }
        self.bug.show(&ctx, &t);
        self.show_toast(&ctx, &t);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.flush();
        if self.demo {
            let _ = std::fs::remove_dir_all(&self.store.root);
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.applied.unwrap_or(Theme::MAIN).base.to_normalized_gamma_f32()
    }
}
