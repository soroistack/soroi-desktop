//! The Linux tray item: a StatusNotifierItem with a com.canonical.dbusmenu menu, over the session bus.
//! Skyline, Waybar, KDE and GNOME's AppIndicator extension show it. A left click opens or closes the window.
//! The process behind it does the work (worker.rs), also when no bar shows the item.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use zbus::blocking::Connection;
use zbus::blocking::connection::Builder;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, StructureBuilder, Value};

use crate::tray_menu::{self, Item};
use crate::worker::Shared;

const ITEM_PATH: &str = "/StatusNotifierItem";
const MENU_PATH: &str = "/MenuBar";
const WATCHER: &str = "org.kde.StatusNotifierWatcher";
/// How often it looks for a bar that started again.
const WATCH: Duration = Duration::from_secs(30);

struct Inner {
    shared: Arc<Mutex<Shared>>,
    revision: AtomicU32,
}

/// A StatusNotifierItem pixmap: width, height and ARGB32 bytes.
type Pixmap = (i32, i32, Vec<u8>);

/// A StatusNotifierItem tooltip: icon name, icon pixmaps, title and text.
type ToolTip = (String, Vec<Pixmap>, String, String);

/// ARGB32 in network byte order, as the StatusNotifierItem spec wants.
fn pixmaps(waiting: bool) -> Vec<Pixmap> {
    crate::icon::tray(waiting)
        .into_iter()
        .map(|p| {
            let argb = p.rgba.as_chunks::<4>().0.iter().flat_map(|c| [c[3], c[0], c[1], c[2]]).collect();
            (p.width as i32, p.height as i32, argb)
        })
        .collect()
}

impl Inner {
    fn read<T: Default>(&self, f: impl FnOnce(&Shared) -> T) -> T {
        self.shared.lock().map(|s| f(&s)).unwrap_or_default()
    }
}

struct TrayItem(Arc<Inner>);

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl TrayItem {
    #[zbus(property)]
    fn category(&self) -> &str {
        "ApplicationStatus"
    }

    #[zbus(property)]
    fn id(&self) -> &str {
        "soroi-posts"
    }

    #[zbus(property)]
    fn title(&self) -> String {
        "Posts".into()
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
        pixmaps(self.0.read(|s| s.state.as_ref().is_some_and(|s| !s.waiting.is_empty())))
    }

    #[zbus(property)]
    fn tool_tip(&self) -> ToolTip {
        (String::new(), Vec::new(), "Posts".into(), self.0.read(tray_menu::line))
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

    fn secondary_activate(&self, _x: i32, _y: i32) {}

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
    inner: Arc<Inner>,
    quit: Arc<AtomicBool>,
}

impl Menu {
    fn items(&self) -> (Vec<Item>, u32) {
        (self.inner.read(tray_menu::items), self.inner.revision.load(Ordering::Relaxed))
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
            "stop" => crate::status::Status::load().stop_look(),
            _ => crate::worker::look_now(),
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
    conn.call_method(Some(WATCHER), "/StatusNotifierWatcher", Some(WATCHER), "RegisterStatusNotifierItem", &(name,))
        .ok()?;
    Some(owner)
}

fn watcher_owner(conn: &Connection) -> Option<String> {
    conn.call_method(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus"),
        "GetNameOwner",
        &(WATCHER,),
    )
    .ok()?
    .body()
    .deserialize()
    .ok()
}

pub fn run() -> Result<(), String> {
    let Some(_lock) = crate::status::lock() else { return Ok(()) };
    let shared = Arc::new(Mutex::new(Shared::default()));
    let (wake_tx, wake_rx) = channel::<()>();
    let work = shared.clone();
    std::thread::spawn(move || {
        crate::worker::run(work, move || {
            let _ = wake_tx.send(());
        })
    });
    let inner = Arc::new(Inner { shared, revision: AtomicU32::new(1) });
    let quit = Arc::new(AtomicBool::new(false));
    let name = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
    let conn = Builder::session()
        .and_then(|b| b.name(name.as_str()))
        .and_then(|b| b.serve_at(ITEM_PATH, TrayItem(inner.clone())))
        .and_then(|b| b.serve_at(MENU_PATH, Menu { inner: inner.clone(), quit: quit.clone() }))
        .and_then(|b| b.build())
        .map_err(|e| format!("cannot reach the session bus: {e}"))?;
    let mut registered = register(&conn, &name);
    let mut next_watch = Instant::now() + WATCH;
    while !quit.load(Ordering::Relaxed) {
        if wake_rx.recv_timeout(Duration::from_millis(500)).is_ok() {
            announce(&conn, inner.revision.fetch_add(1, Ordering::Relaxed) + 1);
        }
        if Instant::now() >= next_watch {
            next_watch = Instant::now() + WATCH;
            let owner = watcher_owner(&conn);
            if owner.is_some() && owner != registered {
                registered = register(&conn, &name);
            }
        }
    }
    Ok(())
}
