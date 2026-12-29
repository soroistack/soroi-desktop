//! The open tabs, and the DevTools session that AI apps use in each of them. All of it lives on the UI thread.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cef::*;
use serde_json::{Value, json};

use crate::{address, browser};

const LOG_SIZE: usize = 500;
/// A request that takes longer is one that stays open, and the page does not need it.
const DATA_TIME: Duration = Duration::from_secs(3);

/// The script world of the app. Pages cannot see it.
const WORLD: &str = "rove";

pub type Reply = Result<Value, String>;

thread_local! {
    static TABS: RefCell<Tabs> = RefCell::default();
}

/// Uses the tabs, and then sends their messages. Chromium can call back into the tabs while it takes a message, so
/// nothing may hold them at that time.
fn change<R>(f: impl FnOnce(&mut Tabs) -> R) -> R {
    let (result, letters) = TABS.with_borrow_mut(|tabs| {
        let result = f(tabs);
        let letters: Vec<_> = tabs.all.values_mut().filter_map(Tab::letters).collect();
        (result, letters)
    });
    for (browser, messages) in letters {
        let Some(host) = browser.host() else { continue };
        for message in messages {
            host.send_dev_tools_message(Some(message.as_bytes()));
        }
    }
    result
}

#[derive(Default)]
struct Tabs {
    all: BTreeMap<i32, Tab>,
    ai_access: bool,
    /// The tab that an AI app used last. It can differ from the tab on the screen.
    current: Option<i32>,
    /// Tabs that an AI app used for the first time. The extension marks them.
    to_mark: Vec<i32>,
}

pub struct Tab {
    browser: Browser,
    /// In a private window. AI apps have no way into it.
    pub private: bool,
    pub title: String,
    /// Set while AI access is on, and after a link of an AI app was opened.
    session: Option<Registration>,
    /// The main frame. Chromium uses the same id for the tab.
    pub main: String,
    /// The script world in each frame.
    worlds: HashMap<String, i64>,
    waiting: HashMap<i64, Sender<Reply>>,
    outbox: Vec<String>,
    next_id: i64,
    used_by_ai: bool,
    /// How many tool calls work in this tab now.
    hands: u32,
    pub error: Option<String>,
    pub dialog: Option<String>,
    /// A dialog that is open now and that nobody answered.
    open_dialog: Option<Value>,
    pub console: Vec<String>,
    pub requests: Vec<Request>,
    /// The request for a new page, until that page is there.
    coming: Option<String>,
    /// The tab that opened this one, until an AI app was told.
    opener: Option<i32>,
}

const PENDING: &str = "pending";

pub struct Request {
    id: String,
    pub method: String,
    pub url: String,
    pub result: String,
    is_data: bool,
    started: Instant,
}

impl Tab {
    pub fn url(&self) -> String {
        self.browser.main_frame().map(|f| text(&f.url())).unwrap_or_default()
    }

    pub fn is_loading(&self) -> bool {
        self.browser.is_loading() == 1
    }

    pub fn page_is_coming(&self) -> bool {
        self.coming.is_some() && self.is_loading()
    }

    /// Scripts and data are on their way.
    pub fn waits_for_data(&self) -> bool {
        self.requests.iter().any(|r| r.is_data && r.result == PENDING && r.started.elapsed() < DATA_TIME)
    }

    pub fn world(&self) -> Option<i64> {
        self.worlds.get(&self.main).copied()
    }

    pub fn browser(&self) -> Browser {
        self.browser.clone()
    }

    fn send(&mut self, method: &str, params: Value) -> Receiver<Reply> {
        let (send, receive) = mpsc::channel();
        self.next_id += 1;
        let message = json!({ "id": self.next_id, "method": method, "params": params }).to_string();
        self.waiting.insert(self.next_id, send);
        self.outbox.push(message);
        receive
    }

    fn letters(&mut self) -> Option<(Browser, Vec<String>)> {
        (!self.outbox.is_empty()).then(|| (self.browser.clone(), std::mem::take(&mut self.outbox)))
    }

    /// Without this, a message gets no answer.
    pub fn listen(&mut self) {
        if self.session.is_none() {
            let host = self.browser.host();
            self.session = host.and_then(|host| host.add_dev_tools_message_observer(Some(&mut Session::new())));
        }
    }

    fn connect(&mut self) {
        if self.private {
            return;
        }
        self.listen();
        self.send("Page.enable", json!({}));
        self.send("Page.getFrameTree", json!({}));
        self.send("Network.enable", json!({}));
        self.send("Runtime.enable", json!({}));
        self.add_script(&include_str!("page/agent.js").replace("ROVE_SIGNAL", browser::signal()));
    }

    fn disconnect(&mut self) {
        if self.session.is_none() {
            return;
        }
        for domain in ["Page", "Network", "Runtime"] {
            self.send(&format!("{domain}.disable"), json!({}));
        }
        self.session = None;
        self.worlds.clear();
        self.waiting.clear();
        self.console.clear();
        self.requests.clear();
        self.used_by_ai = false;
    }

    fn add_script(&mut self, source: &str) {
        let script = json!({ "source": source, "worldName": WORLD, "runImmediately": true });
        self.send("Page.addScriptToEvaluateOnNewDocument", script);
    }

    fn receive(&mut self, message: &Value) {
        if let Some(id) = message["id"].as_i64() {
            // Only the answer to Page.getFrameTree has a frame tree.
            if let Some(frame) = message["result"]["frameTree"]["frame"]["id"].as_str() {
                self.main = frame.into();
            }
            if let Some(waiting) = self.waiting.remove(&id) {
                let error = message["error"]["message"].as_str();
                let _ = waiting.send(error.map_or_else(|| Ok(message["result"].clone()), |e| Err(e.into())));
            }
            return;
        }
        let params = &message["params"];
        let string = |value: &Value| value.as_str().unwrap_or_default().to_string();
        match message["method"].as_str().unwrap_or_default() {
            "Runtime.executionContextCreated" if params["context"]["name"] == WORLD => {
                let frame = string(&params["context"]["auxData"]["frameId"]);
                self.worlds.insert(frame, params["context"]["id"].as_i64().unwrap_or_default());
            }
            "Runtime.executionContextDestroyed" => {
                self.worlds.retain(|_, id| Some(*id) != params["executionContextId"].as_i64());
            }
            "Runtime.executionContextsCleared" => self.worlds.clear(),
            "Runtime.consoleAPICalled" => {
                let parts: Vec<String> = params["args"].as_array().into_iter().flatten().map(printed).collect();
                push(&mut self.console, format!("{}: {}", string(&params["type"]), parts.join(" ")));
            }
            "Runtime.exceptionThrown" => {
                let details = &params["exceptionDetails"];
                let text =
                    details["exception"]["description"].as_str().or(details["text"].as_str()).unwrap_or_default();
                push(&mut self.console, format!("error: {text}"));
            }
            "Page.frameNavigated" if params["frame"]["parentId"].is_null() => {
                self.main = string(&params["frame"]["id"]);
                self.console.clear();
                self.coming = None;
            }
            "Page.javascriptDialogOpening" => {
                self.open_dialog = Some(params.clone());
                if self.hands > 0 {
                    self.answer_dialog();
                }
            }
            "Page.javascriptDialogClosed" => self.open_dialog = None,
            "Network.requestWillBeSent" => {
                let id = string(&params["requestId"]);
                if params["type"] == "Document" && params["frameId"] == self.main.as_str() {
                    self.requests.clear();
                    self.coming = Some(id.clone());
                }
                if string(&params["request"]["url"]).starts_with("data:") {
                    return;
                }
                let request = Request {
                    id,
                    method: string(&params["request"]["method"]),
                    url: address::without_secrets(&string(&params["request"]["url"])),
                    result: PENDING.into(),
                    is_data: ["Script", "XHR", "Fetch"].contains(&params["type"].as_str().unwrap_or_default()),
                    started: Instant::now(),
                };
                push(&mut self.requests, request);
            }
            "Network.responseReceived" => {
                let response = &params["response"];
                let result = format!("{} {}", response["status"], string(&response["mimeType"]));
                self.finish(&params["requestId"], result);
            }
            "Network.loadingFailed" => {
                let error = string(&params["errorText"]);
                let blocked = error == "net::ERR_BLOCKED_BY_CLIENT";
                self.coming.take_if(|id| params["requestId"] == id.as_str());
                self.finish(&params["requestId"], if blocked { "BLOCKED".into() } else { format!("failed ({error})") });
            }
            _ => {}
        }
    }

    fn finish(&mut self, id: &Value, result: String) {
        // A redirect uses the same id again.
        if let Some(request) = self.requests.iter_mut().rev().find(|r| id == r.id.as_str()) {
            request.result = result;
        }
    }

    /// An open dialog stops the page, and an AI app cannot see it.
    fn answer_dialog(&mut self) {
        let Some(params) = self.open_dialog.take() else { return };
        let kind = params["type"].as_str().unwrap_or_default();
        let leaves = kind == "beforeunload";
        if !leaves {
            let answer = if kind == "alert" { "closed" } else { "answered with Cancel" };
            let message = params["message"].as_str().unwrap_or_default();
            self.dialog = Some(format!("The page showed a dialog, it was {answer}: {message}"));
        }
        self.send("Page.handleJavaScriptDialog", json!({ "accept": leaves }));
    }
}

fn push<T>(log: &mut Vec<T>, item: T) {
    if log.len() == LOG_SIZE {
        log.remove(0);
    }
    log.push(item);
}

/// A value from the console as text.
fn printed(value: &Value) -> String {
    if let Some(fields) = value["preview"]["properties"].as_array() {
        let field = |f: &Value| {
            let value = f["value"].as_str().unwrap_or_default();
            format!("{}: {value}", f["name"].as_str().unwrap_or_default())
        };
        return format!("{{{}}}", fields.iter().map(field).collect::<Vec<_>>().join(", "));
    }
    match &value["value"] {
        Value::String(text) => text.clone(),
        Value::Null => value["description"].as_str().or(value["type"].as_str()).unwrap_or_default().into(),
        other => other.to_string(),
    }
}

pub fn text(value: &CefStringUserfree) -> String {
    CefString::from(value).to_string()
}

pub fn added(browser: &Browser) {
    let context = browser.host().and_then(|host| host.request_context());
    change(|tabs| {
        let mut tab = Tab {
            browser: browser.clone(),
            // Only a private window keeps its data in memory.
            private: context.is_some_and(|c| text(&c.cache_path()).is_empty()),
            title: String::new(),
            session: None,
            main: String::new(),
            worlds: HashMap::new(),
            waiting: HashMap::new(),
            outbox: Vec::new(),
            next_id: 0,
            used_by_ai: false,
            hands: 0,
            error: None,
            dialog: None,
            open_dialog: None,
            console: Vec::new(),
            requests: Vec::new(),
            coming: None,
            opener: browser.host().map(|host| host.opener_identifier()).filter(|id| *id > 0),
        };
        if tabs.ai_access {
            tab.connect();
        }
        tabs.all.insert(browser.identifier(), tab);
    });
}

/// True: this was the last tab.
pub fn removed(id: i32) -> bool {
    let (_tab, last) = change(|tabs| (tabs.all.remove(&id), tabs.all.is_empty()));
    last
}

pub fn set_ai_access(on: bool) {
    change(|tabs| {
        if tabs.ai_access == on {
            return;
        }
        tabs.ai_access = on;
        tabs.current = None;
        for tab in tabs.all.values_mut() {
            if on { tab.connect() } else { tab.disconnect() }
        }
    });
}

/// Uses one tab, on the UI thread.
pub fn with<R>(id: i32, f: impl FnOnce(&mut Tab) -> R) -> Option<R> {
    change(|tabs| tabs.all.get_mut(&id).map(f))
}

/// The tabs that the extension has to mark, each of them once.
pub fn take_new_ai_tabs() -> Vec<String> {
    change(|tabs| {
        let new = std::mem::take(&mut tabs.to_mark).into_iter();
        new.filter_map(|id| tabs.all.get(&id)).map(|tab| tab.main.clone()).collect()
    })
}

/// Runs on the UI thread, from any other thread, and waits for the result.
pub fn on_ui<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> Result<R, String> {
    let (send, receive) = mpsc::channel();
    post(move || drop(send.send(f())));
    receive.recv().map_err(|_| "Rove is closing.".into())
}

pub fn post(f: impl FnOnce() + Send + 'static) {
    post_task(ThreadId::UI, Some(&mut Job::new(Arc::new(Mutex::new(Some(Box::new(f)))))));
}

/// Also the tabs in private windows, so not for AI apps.
pub fn all_ids() -> Result<Vec<i32>, String> {
    on_ui(|| TABS.with_borrow(|tabs| tabs.all.keys().copied().collect()))
}

/// The tabs that AI apps can use.
pub fn ids() -> Result<Vec<i32>, String> {
    on_ui(|| TABS.with_borrow(|tabs| tabs.all.iter().filter(|(_, tab)| !tab.private).map(|(id, _)| *id).collect()))
}

pub fn current() -> Result<Option<i32>, String> {
    on_ui(|| TABS.with_borrow(|tabs| tabs.current.filter(|id| tabs.all.contains_key(id))))
}

/// The tab that a click in this tab opened, once.
pub fn opened_by(opener: i32) -> Result<Option<i32>, String> {
    on_ui(move || {
        change(|tabs| {
            let new = tabs.all.iter_mut().find(|(_, tab)| tab.opener == Some(opener) && !tab.private);
            new.map(|(id, tab)| {
                tab.opener = None;
                *id
            })
        })
    })
}

pub fn send(id: i32, method: &'static str, params: Value) -> Result<Receiver<Reply>, String> {
    on_ui(move || with(id, |tab| tab.send(method, params)))?.ok_or_else(|| "The tab was closed.".into())
}

/// For work of the browser that any page can start.
pub fn send_to_any(method: &str, params: Value) {
    change(|tabs| {
        if let Some(tab) = tabs.all.values_mut().next() {
            tab.send(method, params);
        }
    });
}

/// An AI app works in this tab until the tool call ends.
pub struct Hands(pub i32);

impl Hands {
    pub fn on(id: i32) -> Result<Hands, String> {
        let work = move || {
            change(|tabs| {
                let tab = tabs.all.get_mut(&id).filter(|tab| !tab.private)?;
                tab.hands += 1;
                tab.answer_dialog();
                if !std::mem::replace(&mut tab.used_by_ai, true) {
                    tabs.to_mark.push(id);
                    // Without a page there is no script yet. The extension then hears of the first load.
                    if let Some(world) = tab.world() {
                        let code = format!("document.dispatchEvent(new Event('{}-ai'))", browser::signal());
                        tab.send("Runtime.evaluate", json!({ "expression": code, "contextId": world }));
                    }
                }
                tabs.current = Some(id);
                Some(())
            })
        };
        on_ui(work)?.map(|()| Hands(id)).ok_or(format!("There is no tab {id}. Call tabs for the list."))
    }
}

impl Drop for Hands {
    fn drop(&mut self) {
        let id = self.0;
        post(move || {
            with(id, |tab| tab.hands -= 1);
        });
    }
}

/// Also true for a new tab that a click of the AI app opened.
pub fn ai_works_in(browser: Option<&mut Browser>) -> bool {
    let Some(browser) = browser else { return false };
    let opener = browser.host().map(|host| host.opener_identifier());
    [Some(browser.identifier()), opener].into_iter().flatten().any(|id| with(id, |tab| tab.hands > 0) == Some(true))
}

type Work = Arc<Mutex<Option<Box<dyn FnOnce() + Send>>>>;

wrap_task! {
    struct Job { work: Work }

    impl Task {
        fn execute(&self) {
            let work = self.work.lock().ok().and_then(|mut work| work.take());
            if let Some(work) = work {
                work();
            }
        }
    }
}

wrap_dev_tools_message_observer! {
    struct Session {}

    impl DevToolsMessageObserver {
        fn on_dev_tools_message(&self, browser: Option<&mut Browser>, message: Option<&[u8]>) -> i32 {
            if let (Some(browser), Some(message)) = (browser, message)
                && let Ok(message) = serde_json::from_slice(message)
            {
                let id = browser.identifier();
                // Chromium can answer while a message is being sent, and the tabs are in use then.
                post(move || {
                    with(id, |tab| tab.receive(&message));
                });
            }
            1
        }
    }
}
