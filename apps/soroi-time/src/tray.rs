//! The Linux tray item: a StatusNotifierItem with a com.canonical.dbusmenu menu, over the session bus.
//! Skyline, Waybar, KDE and GNOME's AppIndicator extension show it. A left click opens or closes the popover, a
//! middle click starts or stops the timer, and the menu holds start, stop and the latest work.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use zbus::blocking::Connection;
use zbus::blocking::connection::Builder;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, StructureBuilder, Value};

use crate::account::Account;
use crate::backend::{self, Backend, Cmd, Failure, Job};
use crate::model::State;
use crate::tray_menu::{self, Item};

const ITEM_PATH: &str = "/StatusNotifierItem";
const MENU_PATH: &str = "/MenuBar";
const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const LOCAL_REFRESH: Duration = Duration::from_secs(5);
const SOROI_REFRESH: Duration = Duration::from_secs(30);
/// The menu shows minutes. It changes once a minute while the timer runs.
const TICK: Duration = Duration::from_secs(60);

struct Inner {
    state: Option<State>,
    problem: Option<String>,
    revision: u32,
    jobs: Sender<Job>,
}

type Shared = Arc<Mutex<Inner>>;

/// A StatusNotifierItem pixmap: width, height and ARGB32 bytes.
type Pixmap = (i32, i32, Vec<u8>);

/// A StatusNotifierItem tooltip: icon name, icon pixmaps, title and text.
type ToolTip = (String, Vec<Pixmap>, String, String);

/// ARGB32 in network byte order, as the StatusNotifierItem spec wants.
fn pixmaps(running: bool) -> Vec<Pixmap> {
    crate::icon::tray(running)
        .into_iter()
        .map(|p| {
            let argb = p.rgba.as_chunks::<4>().0.iter().flat_map(|c| [c[3], c[0], c[1], c[2]]).collect();
            (p.width as i32, p.height as i32, argb)
        })
        .collect()
}

fn run_cmd(shared: &Shared, cmd: Cmd) {
    if let Ok(inner) = shared.lock() {
        let _ = inner.jobs.send(Job::Run(cmd));
    }
}

struct TrayItem {
    shared: Shared,
}

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl TrayItem {
    #[zbus(property)]
    fn category(&self) -> &str {
        "ApplicationStatus"
    }

    #[zbus(property)]
    fn id(&self) -> &str {
        "soroi-time"
    }

    #[zbus(property)]
    fn title(&self) -> String {
        let inner = self.shared.lock().ok();
        match tray_menu::title(inner.as_ref().and_then(|i| i.state.as_ref())) {
            Some(t) => format!("Time {t}"),
            None => "Time".into(),
        }
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "Active"
    }

    #[zbus(property)]
    fn window_id(&self) -> i32 {
        0
    }

    #[zbus(property)]
    fn icon_name(&self) -> &str {
        ""
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Vec<Pixmap> {
        let running = self.shared.lock().ok().is_some_and(|i| i.state.as_ref().is_some_and(|s| s.running.is_some()));
        pixmaps(running)
    }

    #[zbus(property)]
    fn tool_tip(&self) -> ToolTip {
        let inner = self.shared.lock().ok();
        let state = inner.as_ref().and_then(|i| i.state.as_ref());
        let text = tray_menu::items(state, inner.as_ref().and_then(|i| i.problem.as_deref()))
            .into_iter()
            .find_map(|i| if let Item::Info(t) = i { Some(t) } else { None })
            .unwrap_or_default();
        (String::new(), Vec::new(), "Time".into(), text)
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn menu(&self) -> OwnedObjectPath {
        OwnedObjectPath::try_from(MENU_PATH).expect("valid object path")
    }

    fn activate(&self, _x: i32, _y: i32) {
        crate::window::toggle();
    }

    fn secondary_activate(&self, _x: i32, _y: i32) {
        let cmd = self.shared.lock().ok().and_then(|i| i.state.as_ref().map(tray_menu::toggle_cmd));
        if let Some(cmd) = cmd {
            run_cmd(&self.shared, cmd);
        }
    }

    fn context_menu(&self, _x: i32, _y: i32) {}

    fn scroll(&self, _delta: i32, _orientation: &str) {}
}

type Layout = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);

fn prop(v: Value<'_>) -> OwnedValue {
    v.try_to_owned().expect("plain values copy")
}

/// GTK-style menus read `_` as an access key, so a real underscore is doubled.
fn menu_label(s: &str) -> String {
    s.replace('_', "__")
}

fn layout(items: &[Item]) -> Layout {
    let children = items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| {
            let mut props = HashMap::new();
            match item {
                Item::Info(text) => {
                    props.insert("label".to_string(), prop(Value::from(menu_label(text))));
                    props.insert("enabled".to_string(), prop(Value::from(false)));
                }
                Item::Action { label, .. } => {
                    props.insert("label".to_string(), prop(Value::from(menu_label(label))));
                }
                Item::Separator => {
                    props.insert("type".to_string(), prop(Value::from("separator")));
                }
            }
            let node = StructureBuilder::new()
                .add_field(i as i32 + 1)
                .add_field(props)
                .add_field(Vec::<OwnedValue>::new())
                .build()
                .ok()?;
            Value::from(node).try_to_owned().ok()
        })
        .collect();
    let mut root = HashMap::new();
    root.insert("children-display".to_string(), prop(Value::from("submenu")));
    (0, root, children)
}

struct Menu {
    shared: Shared,
    quit: Arc<AtomicBool>,
}

impl Menu {
    fn items(&self) -> (Vec<Item>, u32) {
        match self.shared.lock() {
            Ok(i) => (tray_menu::items(i.state.as_ref(), i.problem.as_deref()), i.revision),
            Err(_) => (Vec::new(), 0),
        }
    }
}

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl Menu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn text_direction(&self) -> &str {
        "ltr"
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }

    fn get_layout(&self, _parent_id: i32, _depth: i32, _names: Vec<String>) -> (u32, Layout) {
        let (items, revision) = self.items();
        (revision, layout(&items))
    }

    fn get_group_properties(&self, ids: Vec<i32>, _names: Vec<String>) -> Vec<(i32, HashMap<String, OwnedValue>)> {
        let (items, _) = self.items();
        let (_, _, children) = layout(&items);
        ids.into_iter()
            .filter_map(|id| {
                let child = children.get(usize::try_from(id - 1).ok()?)?;
                let (_, props, _): Layout = Layout::try_from(Value::try_from(child).ok()?).ok()?;
                Some((id, props))
            })
            .collect()
    }

    fn get_property(&self, _id: i32, _name: String) -> OwnedValue {
        prop(Value::from(""))
    }

    fn event(&self, id: i32, event_id: String, _data: Value<'_>, _timestamp: u32) {
        if event_id != "clicked" {
            return;
        }
        let (items, _) = self.items();
        let Some(Item::Action { id: action, .. }) = usize::try_from(id - 1).ok().and_then(|i| items.get(i)) else {
            return;
        };
        match *action {
            "open" => crate::window::open(),
            "quit" => self.quit.store(true, Ordering::Relaxed),
            _ => {
                let cmd = self.shared.lock().ok().and_then(|i| tray_menu::command(i.state.as_ref(), action));
                if let Some(cmd) = cmd {
                    run_cmd(&self.shared, cmd);
                }
            }
        }
    }

    fn event_group(&self, events: Vec<(i32, String, OwnedValue, u32)>) -> Vec<i32> {
        for (id, event_id, data, ts) in events {
            if let Ok(v) = Value::try_from(&data) {
                self.event(id, event_id, v, ts);
            }
        }
        Vec::new()
    }

    fn about_to_show(&self, _id: i32) -> bool {
        false
    }

    fn about_to_show_group(&self, _ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (Vec::new(), Vec::new())
    }
}

fn emit(conn: &Connection, path: &str, iface: &str, name: &str) {
    let _ = conn.emit_signal(None::<&str>, path, iface, name, &());
}

/// Tells the host that the icon, the title, the tooltip and the menu changed.
fn announce(conn: &Connection, revision: u32) {
    for name in ["NewIcon", "NewTitle", "NewToolTip"] {
        emit(conn, ITEM_PATH, "org.kde.StatusNotifierItem", name);
    }
    let _ = conn.emit_signal(None::<&str>, MENU_PATH, "com.canonical.dbusmenu", "LayoutUpdated", &(revision, 0i32));
}

/// Registers with the watcher. Returns the watcher's owner, to register again when the bar restarts.
fn register(conn: &Connection, name: &str) -> Option<String> {
    let owner = watcher_owner(conn)?;
    conn.call_method(Some(WATCHER), "/StatusNotifierWatcher", Some(WATCHER), "RegisterStatusNotifierItem", &(name,)).ok()?;
    Some(owner)
}

fn watcher_owner(conn: &Connection) -> Option<String> {
    conn.call_method(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", Some("org.freedesktop.DBus"), "GetNameOwner", &(WATCHER,))
        .ok()?
        .body()
        .deserialize()
        .ok()
}

pub fn run() -> Result<(), String> {
    let (wake_tx, wake_rx) = channel::<()>();
    let mut account = Account::load();
    let (jobs, replies) = backend::spawn(Backend::from_saved()?, move || {
        let _ = wake_tx.send(());
    });
    let shared: Shared = Arc::new(Mutex::new(Inner { state: None, problem: None, revision: 1, jobs: jobs.clone() }));
    let quit = Arc::new(AtomicBool::new(false));
    let name = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
    let conn = Builder::session()
        .and_then(|b| b.name(name.as_str()))
        .and_then(|b| b.serve_at(ITEM_PATH, TrayItem { shared: shared.clone() }))
        .and_then(|b| b.serve_at(MENU_PATH, Menu { shared: shared.clone(), quit: quit.clone() }))
        .and_then(|b| b.build())
        .map_err(|e| format!("cannot reach the session bus: {e}"))?;
    let mut registered = register(&conn, &name);
    if registered.is_none() {
        eprintln!("soroi-time: no tray host runs yet. The item shows once a bar with a tray starts.");
    }
    let _ = jobs.send(Job::Run(Cmd::Refresh));
    let mut soroi = account.is_some();
    let mut next_refresh = Instant::now() + LOCAL_REFRESH;
    let mut next_tick = Instant::now() + TICK;
    let mut next_watch = Instant::now() + SOROI_REFRESH;
    while !quit.load(Ordering::Relaxed) {
        match wake_rx.recv_timeout(Duration::from_millis(500)) {
            Ok(()) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        let mut changed = false;
        while let Ok(reply) = replies.try_recv() {
            soroi = reply.soroi;
            if let Ok(mut inner) = shared.lock() {
                match reply.result {
                    Ok(state) => {
                        changed |= inner.state.as_ref() != Some(&state) || inner.problem.is_some();
                        inner.state = Some(state);
                        inner.problem = None;
                    }
                    Err(f) => {
                        let text = match f {
                            Failure::SignedOut => "Connect again in Time's Settings".to_string(),
                            Failure::Other(e) => e,
                        };
                        changed |= inner.problem.as_ref() != Some(&text);
                        inner.problem = Some(text);
                    }
                }
            }
        }
        let now = Instant::now();
        if now >= next_refresh {
            // The window may have connected or disconnected Soroi.
            let saved = Account::load();
            if saved != account {
                account = saved;
                if let Ok(b) = Backend::from_saved() {
                    let _ = jobs.send(Job::Switch(b));
                }
            } else {
                let _ = jobs.send(Job::Run(Cmd::Refresh));
            }
            next_refresh = now + if soroi { SOROI_REFRESH } else { LOCAL_REFRESH };
        }
        if now >= next_tick {
            next_tick = now + TICK;
            changed |= shared.lock().ok().is_some_and(|i| i.state.as_ref().is_some_and(|s| s.running.is_some()));
        }
        if now >= next_watch {
            next_watch = now + SOROI_REFRESH;
            let owner = watcher_owner(&conn);
            if owner.is_some() && owner != registered {
                registered = register(&conn, &name);
            }
        }
        if changed {
            let revision = shared.lock().map(|mut i| {
                i.revision += 1;
                i.revision
            });
            if let Ok(r) = revision {
                announce(&conn, r);
            }
        }
    }
    Ok(())
}
