//! The Linux tray item: a StatusNotifierItem with a com.canonical.dbusmenu menu, over the session bus.
//! Skyline, Waybar, KDE and GNOME's AppIndicator extension show it. The tray process also runs the
//! sync engine. A left click opens the window; the menu shows progress, pause and "last synced".

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use zbus::blocking::Connection;
use zbus::blocking::connection::Builder;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, StructureBuilder, Value};

use crate::engine::{self, Control, Shared};
use crate::tray_menu::{self, Glyph, Item};

const ITEM_PATH: &str = "/StatusNotifierItem";
const MENU_PATH: &str = "/MenuBar";
const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const WATCH_EVERY: Duration = Duration::from_secs(30);

/// A StatusNotifierItem pixmap: width, height and ARGB32 bytes.
type Pixmap = (i32, i32, Vec<u8>);

/// A StatusNotifierItem tooltip: icon name, icon pixmaps, title and text.
type ToolTip = (String, Vec<Pixmap>, String, String);

/// ARGB32 in network byte order, as the StatusNotifierItem spec wants.
fn pixmaps(glyph: Glyph) -> Vec<Pixmap> {
    crate::icon::tray(glyph)
        .into_iter()
        .map(|p| {
            let argb = p.rgba.as_chunks::<4>().0.iter().flat_map(|c| [c[3], c[0], c[1], c[2]]).collect();
            (p.width as i32, p.height as i32, argb)
        })
        .collect()
}

#[derive(Clone)]
struct Ctx {
    shared: Shared,
    control: Arc<Control>,
}

impl Ctx {
    fn items(&self) -> Vec<Item> {
        let paused = self.control.paused.load(Ordering::Relaxed);
        match self.shared.lock() {
            Ok(s) => tray_menu::items(&s, paused, crate::now_ms()),
            Err(_) => Vec::new(),
        }
    }

    fn glyph(&self) -> Glyph {
        self.shared.lock().map_or(Glyph::Idle, |s| tray_menu::glyph(&s))
    }
}

struct TrayItem {
    ctx: Ctx,
}

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl TrayItem {
    #[zbus(property)]
    fn category(&self) -> &str {
        "ApplicationStatus"
    }

    #[zbus(property)]
    fn id(&self) -> &str {
        "soroi-photos"
    }

    #[zbus(property)]
    fn title(&self) -> String {
        "Photos".into()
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
        pixmaps(self.ctx.glyph())
    }

    #[zbus(property)]
    fn tool_tip(&self) -> ToolTip {
        let text = self
            .ctx
            .items()
            .into_iter()
            .filter_map(|i| if let Item::Info(t) = i { Some(t) } else { None })
            .take(2)
            .collect::<Vec<_>>()
            .join("\n");
        (String::new(), Vec::new(), "Photos".into(), text)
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
        crate::instance::open_window();
    }

    fn secondary_activate(&self, _x: i32, _y: i32) {
        crate::instance::open_window();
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
    ctx: Ctx,
    revision: Arc<std::sync::atomic::AtomicU32>,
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
        (self.revision.load(Ordering::Relaxed), layout(&self.ctx.items()))
    }

    fn get_group_properties(&self, ids: Vec<i32>, _names: Vec<String>) -> Vec<(i32, HashMap<String, OwnedValue>)> {
        let (_, _, children) = layout(&self.ctx.items());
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
        let items = self.ctx.items();
        if let Some(Item::Action { id: action, .. }) = usize::try_from(id - 1).ok().and_then(|i| items.get(i)) {
            tray_menu::act(&self.ctx.control, action);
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

/// Tells the host that the icon, the tooltip and the menu changed.
fn announce(conn: &Connection, revision: u32) {
    for name in ["NewIcon", "NewToolTip"] {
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
    let (shared, control) = engine::spawn(move || {
        let _ = wake_tx.send(());
    });
    let ctx = Ctx { shared, control: control.clone() };
    let revision = Arc::new(std::sync::atomic::AtomicU32::new(1));
    let name = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
    let conn = Builder::session()
        .and_then(|b| b.name(name.as_str()))
        .and_then(|b| b.serve_at(ITEM_PATH, TrayItem { ctx: ctx.clone() }))
        .and_then(|b| b.serve_at(MENU_PATH, Menu { ctx: ctx.clone(), revision: revision.clone() }))
        .and_then(|b| b.build())
        .map_err(|e| format!("cannot reach the session bus: {e}"))?;
    let mut registered = register(&conn, &name);
    if registered.is_none() {
        eprintln!("soroi-photos: no tray host runs yet. The backup runs anyway; the item shows once a bar with a tray starts.");
    }
    let mut shown = (ctx.items(), ctx.glyph());
    let mut next_watch = Instant::now() + WATCH_EVERY;
    // The menu says "5 min ago", so it changes with the clock too.
    let mut next_minute = Instant::now() + Duration::from_secs(60);
    let mut last_announce = Instant::now();
    while !control.quit.load(Ordering::Relaxed) {
        match wake_rx.recv_timeout(Duration::from_millis(500)) {
            Ok(()) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        let now = (ctx.items(), ctx.glyph());
        // Progress changes twice a second. The bar redraws at most every 2 seconds for it.
        let due = now.1 != shown.1 || (now != shown && last_announce.elapsed() >= Duration::from_secs(2));
        if due || Instant::now() >= next_minute {
            shown = now;
            last_announce = Instant::now();
            next_minute = Instant::now() + Duration::from_secs(60);
            announce(&conn, revision.fetch_add(1, Ordering::Relaxed) + 1);
        }
        if Instant::now() >= next_watch {
            next_watch = Instant::now() + WATCH_EVERY;
            let owner = watcher_owner(&conn);
            if owner.is_some() && owner != registered {
                registered = register(&conn, &name);
            }
        }
    }
    // Lets the engine save its index before the process ends.
    std::thread::sleep(Duration::from_millis(600));
    Ok(())
}
