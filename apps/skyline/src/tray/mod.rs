//! The system tray: a StatusNotifierItem host, plus the watcher when no other program runs one.

mod icon;
mod menu;
mod watcher;

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, OnceLock};

use zbus::blocking::fdo::DBusProxy;
use zbus::blocking::{Connection, MessageIterator, Proxy};
use zbus::fdo::RequestNameFlags;
use zbus::proxy::CacheProperties;
use zbus::{MatchRule, Message};

use crate::model::{Icon, Menu, TrayItem, Update};
use crate::sources::Tx;
use watcher::Watcher;

const ITEM: &str = "org.kde.StatusNotifierItem";

/// What a click on a tray icon asks for.
#[derive(Clone, Debug)]
pub enum Action {
    Activate(String),
    Secondary(String),
    Menu(String),
    /// Delta and whether the scroll is horizontal.
    Scroll(String, i32, bool),
    MenuClick(String, i32),
}

enum Event {
    Registered(String),
    Unregistered(String),
    /// An item's NewIcon, NewTitle or NewStatus, by sender and object path.
    Changed(String, String),
    /// A bus name got a new owner. An empty owner means the name is gone.
    Owner(String, String),
    Action(Action),
}

static EVENTS: OnceLock<Sender<Event>> = OnceLock::new();

/// Sends a click to the tray thread. Does nothing when the tray does not run.
pub fn send(a: Action) {
    if let Some(s) = EVENTS.get() {
        let _ = s.send(Event::Action(a));
    }
}

struct Item {
    key: String,
    dest: String,
    path: String,
    owner: String,
    view: TrayItem,
    menu: Option<String>,
}

fn split_key(key: &str) -> (String, String) {
    match key.find('/') {
        Some(i) => (key[..i].to_string(), key[i..].to_string()),
        None => (key.to_string(), "/StatusNotifierItem".to_string()),
    }
}

/// Forwards the signals that match `rule` to the tray thread, on a thread of its own.
fn forward(conn: &Connection, rule: MatchRule<'static>, tx: Sender<Event>, map: fn(&Message) -> Option<Event>) {
    let Ok(iter) = MessageIterator::for_match_rule(rule, conn, Some(256)) else { return };
    std::thread::spawn(move || {
        for msg in iter.flatten() {
            if let Some(e) = map(&msg)
                && tx.send(e).is_err()
            {
                return;
            }
        }
    });
}

fn signal_rule(iface: &'static str) -> Option<MatchRule<'static>> {
    Some(MatchRule::builder().msg_type(zbus::message::Type::Signal).interface(iface).ok()?.build())
}

pub fn run(tx: Tx) {
    if let Err(e) = try_run(tx) {
        eprintln!("skyline: tray: {e}");
    }
}

fn try_run(tx: Tx) -> zbus::Result<()> {
    let conn = Connection::session()?;
    let (etx, erx) = mpsc::channel();
    let _ = EVENTS.set(etx.clone());

    let watcher = Watcher::default();
    conn.object_server().at(watcher::PATH, watcher.clone())?;
    // Without DoNotQueue, the name comes to Skyline when the current watcher (another bar) exits.
    let _ = conn.request_name_with_flags(watcher::NAME, RequestNameFlags::AllowReplacement.into());
    let host = format!("org.kde.StatusNotifierHost-{}", std::process::id());
    let _ = conn.request_name(host.as_str());

    if let Some(rule) = signal_rule("org.kde.StatusNotifierWatcher") {
        forward(&conn, rule, etx.clone(), |m| {
            let h = m.header();
            let member = h.member()?.to_string();
            let key: String = m.body().deserialize().ok()?;
            match member.as_str() {
                "StatusNotifierItemRegistered" => Some(Event::Registered(key)),
                "StatusNotifierItemUnregistered" => Some(Event::Unregistered(key)),
                _ => None,
            }
        });
    }
    if let Some(rule) = signal_rule(ITEM) {
        forward(&conn, rule, etx.clone(), |m| {
            let h = m.header();
            Some(Event::Changed(h.sender()?.to_string(), h.path()?.to_string()))
        });
    }
    let owner_rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender("org.freedesktop.DBus")?
        .interface("org.freedesktop.DBus")?
        .member("NameOwnerChanged")?
        .build();
    forward(&conn, owner_rule, etx.clone(), |m| {
        let (name, _old, new): (String, String, String) = m.body().deserialize().ok()?;
        Some(Event::Owner(name, new))
    });

    let mut host = Host { conn, tx, watcher, items: Vec::new(), icons: HashMap::new(), host_name: host };
    host.connect_watcher();
    host.publish();
    host.serve(erx);
    Ok(())
}

struct Host {
    conn: Connection,
    tx: Tx,
    watcher: Watcher,
    items: Vec<Item>,
    icons: HashMap<String, Option<Arc<Icon>>>,
    host_name: String,
}

impl Host {
    fn serve(&mut self, rx: Receiver<Event>) {
        while let Ok(e) = rx.recv() {
            let changed = match e {
                Event::Registered(key) => self.add(&key),
                Event::Unregistered(key) => self.remove(|i| i.key == key),
                Event::Changed(sender, path) => {
                    let keys: Vec<String> = self
                        .items
                        .iter()
                        .filter(|i| i.owner == sender && i.path == path)
                        .map(|i| i.key.clone())
                        .collect();
                    let mut any = false;
                    for k in keys {
                        any |= self.refresh(&k);
                    }
                    any
                }
                Event::Owner(name, new) if name == watcher::NAME => {
                    self.connect_watcher();
                    let _ = new;
                    true
                }
                Event::Owner(name, new) if new.is_empty() => {
                    let gone = self.remove(|i| i.dest == name || i.owner == name);
                    self.watcher.items.lock().unwrap().retain(|k| split_key(k).0 != name);
                    gone
                }
                Event::Owner(..) => false,
                Event::Action(a) => {
                    self.act(a);
                    false
                }
            };
            if changed && !self.publish() {
                return;
            }
        }
    }

    /// Registers as a host with whoever owns the watcher name, and loads its items.
    fn connect_watcher(&mut self) {
        let Ok(p) = Proxy::new(&self.conn, watcher::NAME, watcher::PATH, watcher::NAME) else { return };
        let _: Result<(), _> = p.call("RegisterStatusNotifierHost", &(self.host_name.as_str(),));
        let keys: Vec<String> = p.get_property("RegisteredStatusNotifierItems").unwrap_or_default();
        for k in keys {
            self.add(&k);
        }
        // When Skyline is the watcher now, it must list the items it already shows for other hosts.
        let me = self.conn.unique_name().map(|n| n.to_string());
        let owner = DBusProxy::new(&self.conn).ok().and_then(|d| d.get_name_owner(watcher::NAME.try_into().ok()?).ok());
        if me.is_some() && owner.map(|o| o.to_string()) == me {
            let mut list = self.watcher.items.lock().unwrap();
            for i in &self.items {
                if !list.contains(&i.key) {
                    list.push(i.key.clone());
                }
            }
        }
    }

    fn publish(&self) -> bool {
        self.tx.send(Update::Tray(self.items.iter().map(|i| i.view.clone()).collect())).is_ok()
    }

    fn remove(&mut self, f: impl Fn(&Item) -> bool) -> bool {
        let n = self.items.len();
        self.items.retain(|i| !f(i));
        n != self.items.len()
    }

    fn add(&mut self, key: &str) -> bool {
        if self.items.iter().any(|i| i.key == key) {
            return false;
        }
        let (dest, path) = split_key(key);
        let owner = DBusProxy::new(&self.conn)
            .ok()
            .and_then(|d| d.get_name_owner(dest.as_str().try_into().ok()?).ok())
            .map(|o| o.to_string());
        let Some(owner) = owner else { return false };
        let view = TrayItem {
            key: key.to_string(),
            title: String::new(),
            icon: None,
            needs_attention: false,
            has_menu: false,
            is_menu: false,
        };
        self.items.push(Item { key: key.to_string(), dest, path, owner, view, menu: None });
        self.refresh(key);
        true
    }

    fn proxy(&self, dest: &str, path: &str) -> Option<Proxy<'static>> {
        zbus::blocking::proxy::Builder::new(&self.conn)
            .destination(dest.to_string())
            .ok()?
            .path(path.to_string())
            .ok()?
            .interface(ITEM)
            .ok()?
            .cache_properties(CacheProperties::No)
            .build()
            .ok()
    }

    /// Reads an item's properties again. Each read may fail on its own: apps leave some out.
    fn refresh(&mut self, key: &str) -> bool {
        let Some(idx) = self.items.iter().position(|i| i.key == key) else { return false };
        let Some(p) = self.proxy(&self.items[idx].dest, &self.items[idx].path) else { return false };
        let s = |n: &str| p.get_property::<String>(n).unwrap_or_default();
        let status = s("Status");
        let attention = status == "NeedsAttention";
        let pix = |n: &str| p.get_property::<Vec<(i32, i32, Vec<u8>)>>(n).unwrap_or_default();
        let mut icon = None;
        if attention {
            icon = icon::from_pixmaps(&pix("AttentionIconPixmap")).map(Arc::new);
            if icon.is_none() {
                icon = self.named(&s("AttentionIconName"), &s("IconThemePath"));
            }
        }
        if icon.is_none() {
            icon = self.named(&s("IconName"), &s("IconThemePath"));
        }
        if icon.is_none() {
            icon = icon::from_pixmaps(&pix("IconPixmap")).map(Arc::new);
        }
        let mut title = s("Title");
        if title.is_empty()
            && let Ok((_, _, t, _)) = p.get_property::<(String, Vec<(i32, i32, Vec<u8>)>, String, String)>("ToolTip")
        {
            title = t;
        }
        if title.is_empty() {
            title = s("Id");
        }
        let menu: Option<String> = p
            .get_property::<zbus::zvariant::OwnedObjectPath>("Menu")
            .ok()
            .map(|o| o.to_string())
            .filter(|m| m != "/" && !m.is_empty());
        let is_menu = p.get_property::<bool>("ItemIsMenu").unwrap_or(false);
        let item = &mut self.items[idx];
        let view = TrayItem {
            key: item.key.clone(),
            title,
            icon,
            needs_attention: attention,
            has_menu: menu.is_some(),
            is_menu,
        };
        item.menu = menu;
        let changed = item.view != view;
        item.view = view;
        changed
    }

    /// Named icons come from the theme. The lookup walks many folders, so results are cached.
    fn named(&mut self, name: &str, theme_path: &str) -> Option<Arc<Icon>> {
        if name.is_empty() {
            return None;
        }
        let cache_key = format!("{theme_path}|{name}");
        self.icons
            .entry(cache_key)
            .or_insert_with(|| icon::find(name, theme_path).and_then(|f| icon::load(&f)).map(Arc::new))
            .clone()
    }

    fn act(&mut self, a: Action) {
        let key = match &a {
            Action::Activate(k)
            | Action::Secondary(k)
            | Action::Menu(k)
            | Action::Scroll(k, ..)
            | Action::MenuClick(k, _) => k.clone(),
        };
        let Some(item) = self.items.iter().find(|i| i.key == key) else { return };
        let Some(p) = self.proxy(&item.dest, &item.path) else { return };
        let (dest, menu_path, is_menu) = (item.dest.clone(), item.menu.clone(), item.view.is_menu);
        match a {
            Action::Activate(_) => {
                let ok = !is_menu && p.call::<_, _, ()>("Activate", &(0i32, 0i32)).is_ok();
                if !ok {
                    self.open_menu(&key, &dest, menu_path.as_deref(), &p);
                }
            }
            Action::Secondary(_) => {
                let _: Result<(), _> = p.call("SecondaryActivate", &(0i32, 0i32));
            }
            Action::Menu(_) => self.open_menu(&key, &dest, menu_path.as_deref(), &p),
            Action::Scroll(_, delta, horizontal) => {
                let dir = if horizontal { "horizontal" } else { "vertical" };
                let _: Result<(), _> = p.call("Scroll", &(delta, dir));
            }
            Action::MenuClick(_, id) => {
                if let Some(m) = menu_path {
                    menu::click(&self.conn, &dest, &m, id);
                }
            }
        }
    }

    /// Sends the item's dbusmenu to the bar. Items without one draw their own menu.
    fn open_menu(&self, key: &str, dest: &str, menu_path: Option<&str>, p: &Proxy) {
        if let Some(entries) = menu_path.and_then(|m| menu::fetch(&self.conn, dest, m))
            && !entries.is_empty()
        {
            let _ = self.tx.send(Update::Menu(Menu { item: key.to_string(), entries }));
            return;
        }
        let _: Result<(), _> = p.call("ContextMenu", &(0i32, 0i32));
    }
}

/// Prints every tray item with its menu, for `skyline --tray`. Reads only; clicks nothing.
pub fn dump() -> zbus::Result<()> {
    let conn = Connection::session()?;
    let (tx, _rx) = smithay_client_toolkit::reexports::calloop::channel::channel::<Update>();
    let mut host = Host {
        conn: conn.clone(),
        tx,
        watcher: Watcher::default(),
        items: Vec::new(),
        icons: HashMap::new(),
        host_name: String::new(),
    };
    let p = Proxy::new(&conn, watcher::NAME, watcher::PATH, watcher::NAME)?;
    let keys: Vec<String> = p.get_property("RegisteredStatusNotifierItems")?;
    for k in &keys {
        host.add(k);
    }
    let mut out = String::new();
    for i in &host.items {
        let icon = i.view.icon.as_ref().map_or("no icon".into(), |ic| format!("icon {}x{}", ic.width, ic.height));
        out += &format!(
            "{}  \"{}\"  {icon}{}\n",
            i.key,
            i.view.title,
            if i.view.needs_attention { "  needs attention" } else { "" }
        );
        let entries = i.menu.as_deref().and_then(|m| menu::fetch(&conn, &i.dest, m)).unwrap_or_default();
        for e in entries {
            match e {
                crate::model::MenuEntry::Item { label, enabled, check, depth, .. } => out += &format!(
                    "    {}{}{}{}\n",
                    "  ".repeat(depth as usize),
                    match check {
                        Some(true) => "[x] ",
                        Some(false) => "[ ] ",
                        None => "",
                    },
                    label,
                    if enabled { "" } else { " (disabled)" }
                ),
                crate::model::MenuEntry::Heading { label, depth } => {
                    out += &format!("    {}{label}:\n", "  ".repeat(depth as usize))
                }
                crate::model::MenuEntry::Separator => out += "    ----\n",
            }
        }
    }
    crate::print_out(out.trim_end());
    Ok(())
}
