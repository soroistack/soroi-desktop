//! The web pages of one side. They run in `twofold-web`, a program of its own, and its windows open on the `Desk`.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::desk::{Desk, WEB};
use crate::review::{Auth, Mark, PageSpec, Side};

/// Pages of a phone size get the page rules of a phone.
const PHONE: i32 = 500;
const SERVER_RETRY: Duration = Duration::from_millis(500);

#[derive(Default)]
pub struct Page {
    pub url: String,
    home: String,
    pub loading: bool,
    /// The page is on the screen, and its steps still run.
    pub painted: bool,
    pub ready: bool,
    pub error: Option<String>,
    /// A step of the change that found no element.
    pub missing: Option<String>,
    /// How many elements each selector found. -1 is a selector that is not valid.
    pub found: Vec<i64>,
    /// There is a page to go back or forward to.
    pub back: bool,
    pub forward: bool,
    order: Value,
    auth: Option<Auth>,
    logged_in_again: bool,
    /// The login command runs or the server starts, and what the page shows until then does not count.
    on_hold: bool,
    view: Option<View>,
}

/// The width a page is laid out for, and the room it gets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub width: i32,
    pub room: (i32, i32),
}

/// How the boxes look.
pub struct Style {
    pub show: bool,
    pub color: String,
    pub ink: String,
}

pub enum Event {
    /// The person scrolled: how far down, from 0 to 1, and which part of the page. An empty part is the whole page.
    Scroll { slot: u32, at: f64, part: String },
    /// A letter that the page itself did not use.
    Key { slot: u32, key: String },
}

pub struct Pages {
    child: Child,
    /// Gone when Twofold closes: the program then ends.
    orders: Option<ChildStdin>,
    events: Receiver<Value>,
    pages: HashMap<u32, Page>,
    restarts: (mpsc::Sender<u32>, Receiver<u32>),
    repaint: Arc<dyn Fn() + Send + Sync>,
    visits: u64,
    pub server_due: Option<Instant>,
    /// The engine did not start, or it ended.
    pub failed: Option<String>,
    data: PathBuf,
    /// Nothing stays of the pages of a check, so each one starts the same.
    forget: bool,
    _lock: std::fs::File,
}

impl Pages {
    pub fn start(side: Side, desk: &Desk, forget: bool, repaint: Arc<dyn Fn() + Send + Sync>) -> Result<Pages, String> {
        let (data, lock) = data_dir(side, forget)?;
        let program = std::env::current_exe().unwrap_or_default().with_file_name("twofold-web");
        let mut command = Command::new(if program.exists() { program } else { "twofold-web".into() });
        command.arg(&data).env("WAYLAND_DISPLAY", desk.open(WEB)?).env_remove("WAYLAND_SOCKET").env_remove("DISPLAY");
        command.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut child = command.spawn().map_err(|e| format!("cannot start twofold-web: {e}"))?;
        let (Some(orders), Some(out)) = (child.stdin.take(), child.stdout.take()) else {
            return Err("no pipes".into());
        };
        let (send, events) = mpsc::channel();
        let wake = repaint.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if let Ok(event) = serde_json::from_str(&line) {
                    let _ = send.send(event);
                    wake();
                }
            }
            let _ = send.send(json!({ "failed": "The web engine stopped." }));
            wake();
        });
        Ok(Pages {
            child,
            orders: Some(orders),
            events,
            pages: HashMap::new(),
            restarts: mpsc::channel(),
            repaint,
            visits: 0,
            server_due: None,
            failed: None,
            data,
            forget,
            _lock: lock,
        })
    }

    pub fn get(&self, slot: u32) -> Option<&Page> {
        self.pages.get(&slot)
    }

    pub fn has_left_home(&self, slot: u32) -> bool {
        self.get(slot).is_some_and(|page| page.ready && page.url != page.home)
    }

    pub fn open(&mut self, slot: u32, spec: &PageSpec, marks: &[Mark], title: &str, style: &Style, view: Option<View>) {
        self.visits += 1;
        let boxes = marks.iter().filter_map(|m| match m {
            Mark::Css { css, label } => Some(json!({ "css": css, "label": label })),
            Mark::Area { .. } => None,
        });
        let after_host =
            spec.url.split("://").nth(1).and_then(|rest| rest.find('/').map(|at| &rest[at..])).unwrap_or("/");
        let setup = json!({
            "boxes": boxes.collect::<Vec<_>>(),
            "title": title,
            "steps": spec.steps,
            "storage": spec.storage,
            "visit": format!("{}-{}", std::process::id(), self.visits),
            "loggedOut": spec.auth.as_ref().map(|a| &a.logged_out),
            "path": after_host.split(['?', '#']).next(),
            "show": style.show,
            "color": style.color,
            "ink": style.ink,
            "zoom": view.map_or(1.0, View::zoom),
        });
        let order = json!({
            "do": "open",
            "slot": slot,
            "url": spec.url,
            "script": include_str!("web/page.js").replace("/*SETUP*/", &setup.to_string()),
            "scheme": spec.scheme,
        });
        let page =
            Page { url: spec.url.clone(), loading: true, order, view, auth: spec.auth.clone(), ..Default::default() };
        self.pages.insert(slot, page);
        self.start_page(slot);
    }

    /// Cookies are read each time, because the login command writes new ones.
    fn start_page(&mut self, slot: u32) {
        let Some(page) = self.pages.get_mut(&slot) else { return };
        (page.on_hold, page.painted) = (false, false);
        let cookies = page.auth.as_ref().and_then(|a| std::fs::read_to_string(&a.cookies).ok());
        page.order["cookies"] = cookies.map(|text| read_cookies(&text)).unwrap_or_default().into();
        page.order["view"] = page.view.map_or(Value::Null, View::order);
        let order = page.order.clone();
        self.send(&order);
    }

    /// Lays the page out for this width, and draws it in this room.
    pub fn view(&mut self, slot: u32, view: Option<View>) {
        let Some(page) = self.pages.get_mut(&slot) else { return };
        if page.view != view {
            page.view = view;
            self.send(&json!({ "do": "view", "slot": slot, "view": view.map_or(Value::Null, View::order) }));
            self.run(slot, &format!("window.__twofold?.zoom({})", view.map_or(1.0, View::zoom)));
        }
    }

    pub fn close(&mut self, slot: u32) {
        if self.pages.remove(&slot).is_some() {
            self.send(&json!({ "do": "close", "slot": slot }));
        }
    }

    pub fn show_boxes(&mut self, show: bool) {
        let slots: Vec<u32> = self.pages.keys().copied().collect();
        for slot in slots {
            self.run(slot, &format!("window.__twofold?.show({show})"));
        }
    }

    pub fn scroll(&mut self, slot: u32, at: f64, part: &str) {
        self.run(slot, &format!("window.__twofold?.scroll({at}, {})", json!(part)));
    }

    /// -1 is one page back, 1 is one forward.
    pub fn turn(&mut self, slot: u32, by: i32) {
        self.run(slot, &format!("history.go({by})"));
    }

    fn run(&mut self, slot: u32, code: &str) {
        self.send(&json!({ "do": "run", "slot": slot, "code": code }));
    }

    fn send(&mut self, order: &Value) {
        if let Some(orders) = &mut self.orders {
            let _ = writeln!(orders, "{order}");
        }
    }

    /// Reads what happened in the pages since the last frame.
    pub fn poll(&mut self) -> Vec<Event> {
        let mut out = Vec::new();
        while let Ok(slot) = self.restarts.1.try_recv() {
            self.send(&json!({ "do": "close", "slot": slot }));
            self.start_page(slot);
        }
        while let Ok(event) = self.events.try_recv() {
            if let Some(text) = event["failed"].as_str() {
                self.failed.get_or_insert(text.into());
                continue;
            }
            let slot = event["slot"].as_u64().unwrap_or_default() as u32;
            let Some(page) = self.pages.get_mut(&slot).filter(|p| !p.on_hold) else { continue };
            if let Some(loading) = event["loading"].as_bool() {
                page.loading = loading;
                if loading {
                    (page.error, page.missing) = (None, None);
                }
            }
            if let Some(url) = event["url"].as_str() {
                page.url = url.into();
            }
            if let Some(error) = event["error"].as_str() {
                if error.contains("CONNECTION_") && self.server_due.is_some_and(|due| Instant::now() < due) {
                    (page.on_hold, page.painted) = (true, false);
                    let (send, repaint) = (self.restarts.0.clone(), self.repaint.clone());
                    std::thread::spawn(move || {
                        std::thread::sleep(SERVER_RETRY);
                        let _ = send.send(slot);
                        repaint();
                    });
                    continue;
                }
                page.error = Some(error.into());
            }
            if let Some(css) = event["missing"].as_str() {
                page.missing = Some(css.into());
            }
            if let Some(found) = event["found"].as_array() {
                page.found = found.iter().filter_map(Value::as_i64).collect();
            }
            if let (Some(back), Some(forward)) = (event["back"].as_bool(), event["forward"].as_bool()) {
                (page.back, page.forward) = (back, forward);
            }
            page.painted |= event["painted"] == json!(true);
            if event["ready"] == json!(true) && !page.ready {
                page.ready = true;
                page.home = page.url.clone();
            }
            if let Some(at) = event["scroll"]["at"].as_f64() {
                let part = event["scroll"]["in"].as_str().unwrap_or_default().into();
                out.push(Event::Scroll { slot, at, part });
            }
            if let Some(key) = event["key"].as_str() {
                out.push(Event::Key { slot, key: key.into() });
            }
            if event["loggedOut"] == json!(true) && !page.logged_in_again {
                page.logged_in_again = true;
                if let Some(Auth { cookies, refresh: Some(refresh), .. }) = page.auth.clone() {
                    (page.on_hold, page.painted) = (true, false);
                    let (send, repaint) = (self.restarts.0.clone(), self.repaint.clone());
                    std::thread::spawn(move || {
                        let status = Command::new("sh")
                            .arg("-c")
                            .arg(&refresh)
                            .env("BA_JAR", cookies)
                            .stdout(Stdio::null())
                            .status();
                        if !status.is_ok_and(|s| s.success()) {
                            eprintln!("twofold: the login command failed: {refresh}");
                        }
                        let _ = send.send(slot);
                        repaint();
                    });
                }
            }
        }
        out
    }
}

impl Drop for Pages {
    fn drop(&mut self) {
        // It ends when nobody can give it orders any more, and saves its cookies first.
        self.orders = None;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(2) {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        if self.forget {
            let _ = std::fs::remove_dir_all(&self.data);
        }
    }
}

impl View {
    pub fn zoom(self) -> f64 {
        f64::from(self.room.0) / f64::from(self.width)
    }

    /// What Chromium's device emulation takes.
    fn order(self) -> Value {
        let scale = self.zoom();
        json!({
            "width": self.width,
            "height": (f64::from(self.room.1) / scale).round(),
            "deviceScaleFactor": 0,
            "mobile": self.width <= PHONE,
            "scale": scale,
        })
    }
}

/// Logins stay between reviews. A second Twofold at the same time gets a folder of its own.
fn data_dir(side: Side, forget: bool) -> Result<(PathBuf, std::fs::File), String> {
    use std::os::fd::AsRawFd;
    let root = dirs::data_dir().ok_or("there is no home folder")?.join("twofold").join("web");
    for at in 1..100 {
        let name = if forget {
            format!("{}-check-{}", side.key(), std::process::id())
        } else if at == 1 {
            side.key().into()
        } else {
            format!("{}-{at}", side.key())
        };
        let dir = root.join(name);
        let fail = |e| format!("cannot use {}: {e}", dir.display());
        std::fs::create_dir_all(&dir).map_err(fail)?;
        let lock = std::fs::File::create(dir.join("in-use")).map_err(fail)?;
        // SAFETY: the file is open.
        if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
            return Ok((dir, lock));
        }
    }
    Err("too many Twofold windows are open".into())
}

/// Reads the cookie file of curl.
fn read_cookies(text: &str) -> Vec<Value> {
    let cookie = |line: &str| {
        let (line, http_only) = line.strip_prefix("#HttpOnly_").map_or((line, false), |l| (l, true));
        if line.starts_with('#') {
            return None;
        }
        let mut parts = line.split('\t');
        let (domain, all_hosts, path, secure) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
        let expires: f64 = parts.next()?.parse().ok()?;
        let (name, value) = (parts.next()?, parts.next().unwrap_or_default());
        let host = domain.trim_start_matches('.');
        let mut cookie =
            json!({ "name": name, "value": value, "path": path, "secure": secure == "TRUE", "httpOnly": http_only });
        if all_hosts == "TRUE" {
            cookie["domain"] = format!(".{host}").into();
        } else {
            cookie["url"] = format!("{}://{host}{path}", if secure == "TRUE" { "https" } else { "http" }).into();
        }
        if expires > 0.0 {
            cookie["expires"] = expires.into();
        }
        Some(cookie)
    };
    text.lines().filter_map(cookie).collect()
}

/// `file://` and `http://` say nothing new in a pane.
pub fn short(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    match url.strip_prefix("file://") {
        Some(file) => Path::new(file).file_name().and_then(|n| n.to_str()).unwrap_or(file),
        None => rest.trim_end_matches('/'),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_cookies_of_curl() {
        let text = "# Netscape HTTP Cookie File\n\n#HttpOnly_shop.test\tFALSE\t/\tFALSE\t0\tsession\tabc=1\n.shop.test\tTRUE\t/a\tTRUE\t1900000000\tlang\tet\n";
        assert_eq!(
            read_cookies(text),
            [
                json!({ "name": "session", "value": "abc=1", "path": "/", "secure": false, "httpOnly": true, "url": "http://shop.test/" }),
                json!({ "name": "lang", "value": "et", "path": "/a", "secure": true, "httpOnly": false, "domain": ".shop.test", "expires": 1900000000.0 }),
            ]
        );
    }

    #[test]
    fn a_wide_page_is_drawn_smaller_in_its_pane() {
        let order = View { width: 1280, room: (640, 400) }.order();
        assert_eq!(
            (order["scale"].as_f64(), order["height"].as_f64(), &order["mobile"]),
            (Some(0.5), Some(800.0), &json!(false))
        );
    }
}
