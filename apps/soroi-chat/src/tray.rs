use std::collections::HashMap;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use zbus::blocking::Connection;
use zbus::blocking::connection::Builder;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, StructureBuilder, Value};

use crate::account::Account;
use crate::api::{Api, ApiError};
use crate::instance;
use crate::live::Signal;
use crate::model::Space;
use crate::notify::{self, Note, Target};
use crate::settings::Settings;
use crate::watch::{self, Event};

const ITEM_PATH: &str = "/StatusNotifierItem";
const MENU_PATH: &str = "/MenuBar";
const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const WATCH: Duration = Duration::from_secs(30);
const FILES: Duration = Duration::from_secs(2);

#[derive(Default)]
struct Shared {
    spaces: Vec<Space>,
    offline: bool,
}

impl Shared {
    fn unread(&self) -> u32 {
        self.spaces.iter().map(|s| s.unread).sum()
    }

    fn line(&self) -> String {
        match self.unread() {
            _ if self.offline => "No connection".into(),
            0 => "Nothing new".into(),
            1 => "1 chat with new messages".into(),
            n => format!("{n} chats with new messages"),
        }
    }
}

enum Item {
    Info(String),
    Space(Space),
    Open,
    Separator,
    Quit,
}

fn items(s: &Shared) -> Vec<Item> {
    let mut list = vec![Item::Info(s.line()), Item::Separator];
    list.extend(s.spaces.iter().cloned().map(Item::Space));
    list.extend([Item::Separator, Item::Open, Item::Quit]);
    list
}

struct Inner {
    shared: Mutex<Shared>,
    revision: AtomicU32,
}

impl Inner {
    fn shared(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }
}

type Pixmap = (i32, i32, Vec<u8>);

type ToolTip = (String, Vec<Pixmap>, String, String);

fn pixmaps(waiting: bool) -> Vec<Pixmap> {
    let files: [&[u8]; 2] = if waiting {
        [
            include_bytes!("../assets/icons/tray-waiting-32.png"),
            include_bytes!("../assets/icons/tray-waiting-64.png"),
        ]
    } else {
        [
            include_bytes!("../assets/icons/tray-idle-32.png"),
            include_bytes!("../assets/icons/tray-idle-64.png"),
        ]
    };
    files
        .iter()
        .filter_map(|b| image::load_from_memory(b).ok())
        .map(|img| {
            let argb = img.to_rgba8().pixels().flat_map(|p| [p[3], p[0], p[1], p[2]]).collect();
            (img.width() as i32, img.height() as i32, argb)
        })
        .collect()
}

fn program() -> std::io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let path = exe.to_string_lossy();
    let path_after_update = path.strip_suffix(" (deleted)").map(PathBuf::from);
    Ok(path_after_update.unwrap_or(exe))
}

fn child(args: &[&str]) {
    let run = program().and_then(|exe| Command::new(exe).args(args).process_group(0).spawn());
    match run {
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
        }
        Err(e) => eprintln!("soroi-chat: cannot start {args:?}: {e}"),
    }
}

fn open(target: Option<&Target>) {
    if instance::wake(target) {
        return;
    }
    match target {
        Some(t) => child(&["--open", &t.space, &t.room, t.thread.as_deref().unwrap_or_default()]),
        None => child(&[]),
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
        "soroi-chat"
    }

    #[zbus(property)]
    fn title(&self) -> String {
        "Chat".into()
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
        pixmaps(self.0.shared().unread() > 0)
    }

    #[zbus(property)]
    fn tool_tip(&self) -> ToolTip {
        (String::new(), Vec::new(), "Chat".into(), self.0.shared().line())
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
        open(None);
    }

    fn secondary_activate(&self, _x: i32, _y: i32) {}

    fn context_menu(&self, _x: i32, _y: i32) {}

    fn scroll(&self, _delta: i32, _orientation: &str) {}
}

type Layout = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);

fn prop(v: Value<'_>) -> OwnedValue {
    v.try_to_owned().expect("plain values copy")
}

fn menu_label(s: &str) -> String {
    s.replace('_', "__")
}

fn layout(items: &[Item]) -> Layout {
    let children = items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| {
            let label = |s: &str| ("label".to_string(), prop(Value::from(menu_label(s))));
            let props = HashMap::from([match item {
                Item::Info(text) => label(text),
                Item::Space(s) if s.unread > 0 => label(&format!("{} ({})", s.name, s.unread)),
                Item::Space(s) => label(&s.name),
                Item::Open => label("Open Chat"),
                Item::Quit => label("Quit"),
                Item::Separator => ("type".to_string(), prop(Value::from("separator"))),
            }]);
            let mut props: HashMap<String, OwnedValue> = props;
            if let Item::Info(_) = item {
                props.insert("enabled".to_string(), prop(Value::from(false)));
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
        (items(&self.inner.shared()), self.inner.revision.load(Ordering::Relaxed))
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
        match usize::try_from(id - 1).ok().and_then(|i| items.get(i)) {
            Some(Item::Open) => open(None),
            Some(Item::Space(s)) => open(Some(&Target {
                space: s.id.clone(),
                ..Default::default()
            })),
            Some(Item::Quit) => {
                instance::quit();
                self.quit.store(true, Ordering::Relaxed);
            }
            _ => {}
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

fn announce(conn: &Connection, revision: u32) {
    for name in ["NewIcon", "NewTitle", "NewToolTip"] {
        emit(conn, ITEM_PATH, "org.kde.StatusNotifierItem", name);
    }
    let _ = conn.emit_signal(
        None::<&str>,
        MENU_PATH,
        "com.canonical.dbusmenu",
        "LayoutUpdated",
        &(revision, 0i32),
    );
}

fn register(conn: &Connection, name: &str) -> Option<String> {
    let owner = watcher_owner(conn)?;
    conn.call_method(
        Some(WATCHER),
        "/StatusNotifierWatcher",
        Some(WATCHER),
        "RegisterStatusNotifierItem",
        &(name,),
    )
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

fn lock_path() -> Option<PathBuf> {
    Some(dirs::runtime_dir().or_else(dirs::cache_dir)?.join("soroi-chat-tray.lock"))
}

fn lock() -> Option<std::fs::File> {
    let file = std::fs::File::create(lock_path()?).ok()?;
    file.try_lock().ok()?;
    Some(file)
}

pub fn running() -> bool {
    lock().is_none()
}

fn autostart() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("autostart").join("soroi-chat-tray.desktop"))
}

pub fn keep() {
    if let (Some(path), Ok(exe)) = (autostart(), program()) {
        let text = format!(
            "[Desktop Entry]\nType=Application\nName=Chat tray\nComment=Notifies about messages while the Chat window is closed\nExec={} --tray\nIcon=soroi-chat\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
            exe.display()
        );
        let written = std::fs::read_to_string(&path).is_ok_and(|old| old == text);
        let write = || {
            path.parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&path, text))
        };
        if !written && let Err(e) = write() {
            eprintln!("soroi-chat: cannot start the tray at login: {e}");
        }
    }
    if !running() {
        child(&["--tray"]);
    }
}

pub fn stop() {
    if let Some(path) = autostart() {
        let _ = std::fs::remove_file(path);
    }
}

fn connect(a: &Account) -> Receiver<Event> {
    let (tx, rx) = channel();
    let hub = Arc::new(Api::new(&a.server, &a.token));
    watch::spawn(hub, a.user.clone(), move |e| tx.send(e).is_ok());
    rx
}

pub fn run() -> Result<(), String> {
    let Some(_lock) = lock() else { return Ok(()) };
    let Some(mut account) = Account::load() else { return Ok(()) };
    let inner = Arc::new(Inner {
        shared: Mutex::new(Shared::default()),
        revision: AtomicU32::new(1),
    });
    let quit = Arc::new(AtomicBool::new(false));
    let name = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
    let menu = Menu {
        inner: inner.clone(),
        quit: quit.clone(),
    };
    let conn = Builder::session()
        .and_then(|b| b.name(name.as_str()))
        .and_then(|b| b.serve_at(ITEM_PATH, TrayItem(inner.clone())))
        .and_then(|b| b.serve_at(MENU_PATH, menu))
        .and_then(|b| b.build())
        .map_err(|e| format!("cannot reach the session bus: {e}"))?;
    let notes = notify::poster(|target| open(Some(&target)));
    let mut settings = Settings::load();
    let mut events = connect(&account);
    let mut registered = register(&conn, &name);
    let (mut next_watch, mut next_files) = (Instant::now() + WATCH, Instant::now() + FILES);
    while !quit.load(Ordering::Relaxed) {
        let mut ended = false;
        match events.recv_timeout(Duration::from_millis(500)) {
            Ok(Event::Notes(list)) if settings.notifications => {
                let reading = instance::reading();
                let seen = |t: &Target| reading.as_ref().is_some_and(|(s, r)| *s == t.space && *r == t.room);
                for (note, target) in list.into_iter().filter(|(_, t)| !seen(t)) {
                    let _ = notes.send((note, target));
                }
            }
            Ok(Event::Spaces(Err(ApiError::Unauthorized)) | Event::Signal(_, Signal::Unauthorized)) => ended = true,
            Ok(Event::Spaces(list)) => {
                let mut s = inner.shared();
                s.offline = list.is_err();
                s.spaces = list.unwrap_or_else(|_| std::mem::take(&mut s.spaces));
                drop(s);
                announce(&conn, inner.revision.fetch_add(1, Ordering::Relaxed) + 1);
            }
            Ok(Event::Signal(_, signal @ (Signal::Online | Signal::Offline))) => {
                inner.shared().offline = signal == Signal::Offline;
                announce(&conn, inner.revision.fetch_add(1, Ordering::Relaxed) + 1);
            }
            _ => {}
        }
        if ended || Instant::now() >= next_files {
            next_files = Instant::now() + FILES;
            settings = Settings::load();
            let Some(now) = Account::load().filter(|_| settings.background) else {
                return Ok(());
            };
            if (&now.server, &now.token) != (&account.server, &account.token) {
                account = now;
                events = connect(&account);
            } else if ended {
                let note = Note {
                    app: "Chat",
                    icon: "soroi-chat",
                    title: "Your Soroi sign-in ended".into(),
                    body: "Open Chat and connect again to get your messages.".into(),
                    actions: Vec::new(),
                };
                let _ = notes.send((note, Target::default()));
                std::thread::sleep(Duration::from_secs(1));
                return Ok(());
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_lists_the_spaces_with_what_is_new() {
        let space = |name: &str, unread: u32| Space {
            id: name.into(),
            name: name.into(),
            unread,
        };
        let s = Shared {
            spaces: vec![space("Personal", 0), space("North_light", 3)],
            offline: false,
        };
        assert_eq!(s.line(), "3 chats with new messages");
        let (_, _, children) = layout(&items(&s));
        let label = |i: usize| {
            let (_, props, _): Layout = Layout::try_from(Value::try_from(&children[i]).unwrap()).unwrap();
            String::try_from(props["label"].try_clone().unwrap()).unwrap()
        };
        assert_eq!([label(2), label(3)], ["Personal", "North__light (3)"]);
    }
}
