//! The D-Bus side: the notification spec, the parts of dunst's interface that bars and `dunstctl` use, and Tidings'
//! own interface for its window.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use smithay_client_toolkit::reexports::calloop::channel::Sender;
use zbus::blocking::Connection;
use zbus::blocking::connection::Builder;
use zbus::fdo::RequestNameFlags;
use zbus::zvariant::{OwnedValue, Value};
use zbus::{fdo, interface};

use super::core::{Core, Incoming, Out, Reason};
use super::icon::{self, Icon};
use crate::client;
use crate::model::Urgency;
use crate::{archive, format, rules};

pub const FDN: &str = "org.freedesktop.Notifications";
pub const FDN_PATH: &str = "/org/freedesktop/Notifications";
const DUNST: &str = "org.dunstproject.cmd0";

/// Tells the Wayland loop that the core changed.
pub struct Wake;

#[derive(Clone)]
pub struct Shared {
    core: Arc<Mutex<Core>>,
    wake: Sender<Wake>,
}

impl Shared {
    pub fn new(wake: Sender<Wake>) -> Shared {
        Shared { core: Arc::new(Mutex::new(Core::default())), wake }
    }

    pub fn lock(&self) -> MutexGuard<'_, Core> {
        self.core.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Runs `f` on the core, then wakes the loop. Archive writes run inside `f`, so they never overlap.
    fn with<R>(&self, f: impl FnOnce(&mut Core) -> R) -> R {
        let r = f(&mut self.lock());
        let _ = self.wake.send(Wake);
        r
    }
}

fn failed(e: String) -> fdo::Error {
    fdo::Error::Failed(e)
}

type Hints = HashMap<String, OwnedValue>;

fn hint_str(h: &Hints, key: &str) -> String {
    match h.get(key).map(|v| &**v) {
        Some(Value::Str(s)) => s.to_string(),
        _ => String::new(),
    }
}

fn hint_bool(h: &Hints, key: &str) -> bool {
    match h.get(key).map(|v| &**v) {
        Some(Value::Bool(b)) => *b,
        Some(v) => int(v) == Some(1),
        None => false,
    }
}

/// Any integer type. Apps send the urgency and the progress value in all of them.
fn int(v: &Value) -> Option<i64> {
    Some(match v {
        Value::U8(n) => (*n).into(),
        Value::I16(n) => (*n).into(),
        Value::U16(n) => (*n).into(),
        Value::I32(n) => (*n).into(),
        Value::U32(n) => (*n).into(),
        Value::I64(n) => *n,
        Value::U64(n) => i64::try_from(*n).ok()?,
        _ => return None,
    })
}

fn image_data(v: &Value) -> Option<Icon> {
    let Value::Structure(s) = v else { return None };
    let [
        Value::I32(w),
        Value::I32(h),
        Value::I32(stride),
        Value::Bool(alpha),
        Value::I32(bits),
        Value::I32(ch),
        Value::Array(data),
    ] = s.fields()
    else {
        return None;
    };
    let bytes: Vec<u8> = data.iter().filter_map(|b| if let Value::U8(b) = b { Some(*b) } else { None }).collect();
    icon::from_image_data(*w, *h, *stride, *alpha, *bits, *ch, &bytes)
}

/// The image in the order of the spec, then the app's own icon.
fn pick_icon(h: &Hints, app_icon: &str) -> (Option<Arc<Icon>>, String) {
    for key in ["image-data", "image_data"] {
        if let Some(i) = h.get(key).and_then(|v| image_data(v)) {
            return (Some(Arc::new(i)), app_icon.to_string());
        }
    }
    for name in [hint_str(h, "image-path"), hint_str(h, "image_path"), app_icon.to_string()] {
        if let Some(i) = icon::find(&name).and_then(|p| icon::load(&p)) {
            return (Some(Arc::new(i)), name);
        }
    }
    if let Some(i) = h.get("icon_data").and_then(|v| image_data(v)) {
        return (Some(Arc::new(i)), app_icon.to_string());
    }
    let desktop = hint_str(h, "desktop-entry");
    let name = icon::for_desktop_entry(&desktop).unwrap_or_default();
    (icon::find(&name).and_then(|p| icon::load(&p)).map(Arc::new), name)
}

#[allow(clippy::too_many_arguments)]
fn incoming(
    app: &str,
    replaces: u32,
    app_icon: &str,
    summary: &str,
    body: &str,
    actions: Vec<String>,
    h: &Hints,
    expire: i32,
) -> Incoming {
    let (icon, icon_name) = pick_icon(h, app_icon);
    let sync = hint_str(h, "x-canonical-private-synchronous");
    let tags = [hint_str(h, "x-dunst-stack-tag"), sync.clone(), hint_str(h, "private-synchronous")];
    let app = if app.trim().is_empty() { hint_str(h, "desktop-entry") } else { app.trim().to_string() };
    Incoming {
        app,
        summary: format::plain(summary),
        body: format::plain(body),
        icon,
        icon_name,
        actions: actions.as_chunks::<2>().0.iter().map(|[k, l]| (k.clone(), l.clone())).collect(),
        urgency: h.get("urgency").and_then(|v| int(v)).map(|u| match u {
            0 => Urgency::Low,
            2 => Urgency::Critical,
            _ => Urgency::Normal,
        }),
        category: hint_str(h, "category"),
        value: h.get("value").and_then(|v| int(v)).map(|v| v.clamp(0, 100) as i32),
        tag: tags.into_iter().find(|t| !t.is_empty()).unwrap_or_default(),
        transient: hint_bool(h, "transient"),
        resident: hint_bool(h, "resident"),
        osd: !sync.is_empty(),
        replaces,
        expire,
    }
}

struct Notifications(Shared);

#[interface(name = "org.freedesktop.Notifications")]
impl Notifications {
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        app_name: &str,
        replaces_id: u32,
        app_icon: &str,
        summary: &str,
        body: &str,
        actions: Vec<String>,
        hints: Hints,
        expire_timeout: i32,
    ) -> u32 {
        let n = incoming(app_name, replaces_id, app_icon, summary, body, actions, &hints, expire_timeout);
        let rule = rules::rule_of(&n.app);
        let at_ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        self.0.with(|c| {
            let (id, save) = c.notify(n, rule, Instant::now(), at_ms);
            if let Some(note) = save
                && let Err(e) = archive::append(&[note])
            {
                eprintln!("tidings: cannot save history: {e}");
            }
            id
        })
    }

    fn close_notification(&self, id: u32) {
        self.0.with(|c| c.close(id, Reason::Closed, Instant::now()));
    }

    fn get_capabilities(&self) -> Vec<&str> {
        vec![
            "actions",
            "body",
            "body-markup",
            "icon-static",
            "persistence",
            "x-dunst-stack-tag",
            "x-canonical-private-synchronous",
        ]
    }

    fn get_server_information(&self) -> (&str, &str, &str, &str) {
        ("Tidings", "Soroi", env!("CARGO_PKG_VERSION"), "1.2")
    }
}

/// What bars and scripts made for dunst read and set.
struct DunstCompat(Shared);

#[interface(name = "org.dunstproject.cmd0")]
impl DunstCompat {
    #[zbus(property, name = "paused")]
    fn paused(&self) -> bool {
        self.0.lock().paused
    }

    #[zbus(property, name = "paused")]
    fn set_paused(&self, on: bool) {
        self.0.with(|c| c.set_paused(on, Instant::now()));
    }

    #[zbus(property, name = "pauseLevel")]
    fn pause_level(&self) -> u32 {
        if self.0.lock().paused { 100 } else { 0 }
    }

    #[zbus(property, name = "pauseLevel")]
    fn set_pause_level(&self, level: u32) {
        self.0.with(|c| c.set_paused(level > 0, Instant::now()));
    }

    #[zbus(property, name = "displayedLength")]
    fn displayed_length(&self) -> u32 {
        self.0.lock().popups.len() as u32
    }

    #[zbus(property, name = "waitingLength")]
    fn waiting_length(&self) -> u32 {
        self.0.lock().waiting.len() as u32
    }

    #[zbus(property, name = "historyLength")]
    fn history_length(&self) -> u32 {
        archive::load().len() as u32
    }

    fn ping(&self) {}

    fn notification_close_last(&self) {
        self.0.with(|c| {
            if let Some(id) = c.popups.first().map(|p| p.id) {
                c.close(id, Reason::Dismissed, Instant::now());
            }
        });
    }

    fn notification_close_all(&self) {
        self.0.with(|c| c.close_all(Instant::now()));
    }

    fn notification_show(&self) -> fdo::Result<()> {
        let note = archive::load().pop().ok_or_else(|| failed("the history is empty".into()))?;
        show_again(&self.0, note);
        Ok(())
    }

    fn notification_action(&self, index: u32) {
        self.0.with(|c| {
            let hit = c.popups.get(index as usize).and_then(|p| {
                let key = p.default_action().or(p.actions.first().map(|a| a.0.as_str()))?;
                Some((p.id, key.to_string()))
            });
            if let Some((id, key)) = hit {
                c.invoke(id, &key, Instant::now());
            }
        });
    }
}

fn show_again(s: &Shared, note: crate::model::Note) {
    let icon = icon::find(&note.icon).and_then(|p| icon::load(&p)).map(Arc::new);
    s.with(|c| c.show_again(note, icon, Instant::now()));
}

/// What the Tidings window and `tidings dnd` call.
struct Control(Shared);

#[interface(name = "dev.soroi.Tidings1")]
impl Control {
    #[zbus(property)]
    fn paused(&self) -> bool {
        self.0.lock().paused
    }

    #[zbus(property)]
    fn set_paused(&self, on: bool) {
        self.0.with(|c| c.set_paused(on, Instant::now()));
    }

    #[zbus(property)]
    fn shown(&self) -> u32 {
        self.0.lock().popups.len() as u32
    }

    #[zbus(property)]
    fn waiting(&self) -> u32 {
        self.0.lock().waiting.len() as u32
    }

    fn delete(&self, keys: Vec<String>) -> fdo::Result<()> {
        let keys: HashSet<String> = keys.into_iter().collect();
        self.0.with(|_| archive::remove(&keys)).map_err(failed)
    }

    fn clear(&self) -> fdo::Result<()> {
        self.0.with(|_| archive::clear()).map_err(failed)
    }

    fn show_again(&self, key: &str) -> fdo::Result<()> {
        let note = archive::load().into_iter().find(|n| n.key == key);
        show_again(&self.0, note.ok_or_else(|| failed("it is no longer in the history".into()))?);
        Ok(())
    }

    fn close_all(&self) {
        self.0.with(|c| c.close_all(Instant::now()));
    }
}

/// Takes the bus names and starts to answer calls.
pub fn serve(shared: &Shared) -> Result<Connection, String> {
    let taken = |e: zbus::Error| match e {
        zbus::Error::NameTaken => match client::other_daemon() {
            Some(name) => format!("{name} already shows the notifications. Stop it first, then start this again."),
            None => "another program already shows the notifications".into(),
        },
        e => format!("D-Bus: {e}"),
    };
    // Without DoNotQueue the bus would put a second daemon in line and report success.
    Builder::session()
        .and_then(|b| b.serve_at(FDN_PATH, Notifications(shared.clone())))
        .and_then(|b| b.serve_at(FDN_PATH, DunstCompat(shared.clone())))
        .and_then(|b| b.serve_at(client::PATH, Control(shared.clone())))
        .and_then(|b| b.build())
        .and_then(|conn| {
            for name in [FDN, client::NAME] {
                conn.request_name_with_flags(name, RequestNameFlags::DoNotQueue.into())?;
            }
            Ok(conn)
        })
        .map_err(taken)
}

/// The numbers that other programs watch.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counts {
    paused: bool,
    shown: u32,
    waiting: u32,
}

impl Counts {
    pub fn of(c: &Core) -> Counts {
        Counts { paused: c.paused, shown: c.popups.len() as u32, waiting: c.waiting.len() as u32 }
    }
}

/// `token` lets the app that gets an action raise its window on Wayland.
pub fn send(conn: &Connection, out: &Out, token: Option<&str>) {
    let emit = |r: zbus::Result<()>| {
        if let Err(e) = r {
            eprintln!("tidings: D-Bus: {e}");
        }
    };
    match out {
        Out::Closed(id, why) => {
            emit(conn.emit_signal(None::<&str>, FDN_PATH, FDN, "NotificationClosed", &(*id, *why as u32)));
        }
        Out::Action(id, key) => {
            if let Some(t) = token {
                emit(conn.emit_signal(None::<&str>, FDN_PATH, FDN, "ActivationToken", &(*id, t)));
            }
            emit(conn.emit_signal(None::<&str>, FDN_PATH, FDN, "ActionInvoked", &(*id, key.as_str())));
        }
    }
}

/// Tells bars and the Tidings window that the state or the history changed.
pub fn announce(conn: &Connection, c: Counts) {
    let level: u32 = if c.paused { 100 } else { 0 };
    let dunst: HashMap<&str, Value> = HashMap::from([
        ("paused", c.paused.into()),
        ("pauseLevel", level.into()),
        ("displayedLength", c.shown.into()),
        ("waitingLength", c.waiting.into()),
    ]);
    let own: HashMap<&str, Value> =
        HashMap::from([("Paused", c.paused.into()), ("Shown", c.shown.into()), ("Waiting", c.waiting.into())]);
    let none: Vec<&str> = Vec::new();
    let props = "org.freedesktop.DBus.Properties";
    let _ = conn.emit_signal(None::<&str>, FDN_PATH, props, "PropertiesChanged", &(DUNST, dunst, &none));
    let _ = conn.emit_signal(None::<&str>, client::PATH, props, "PropertiesChanged", &(client::IFACE, own, &none));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own(v: Value) -> OwnedValue {
        OwnedValue::try_from(v).unwrap()
    }

    #[test]
    fn reads_hints() {
        let h: Hints = HashMap::from([
            ("urgency".to_string(), own(Value::U8(2))),
            ("value".to_string(), own(Value::I32(140))),
            ("transient".to_string(), own(Value::Bool(true))),
            ("x-canonical-private-synchronous".to_string(), own(Value::from("volume"))),
            ("desktop-entry".to_string(), own(Value::from("org.x.Y"))),
        ]);
        let acts = vec!["default".into(), "Open".into(), "odd".into()];
        let n = incoming("", 7, "", "a &amp; b", "<b>x</b><br>y", acts, &h, -1);
        assert_eq!(n.app, "org.x.Y");
        assert_eq!(n.summary, "a & b");
        assert_eq!(n.body, "x\ny");
        assert_eq!(n.urgency, Some(Urgency::Critical));
        assert_eq!(n.value, Some(100));
        assert_eq!(n.tag, "volume");
        assert!(n.transient && n.osd && !n.resident);
        assert_eq!(n.actions, vec![("default".to_string(), "Open".to_string())]);
        assert_eq!(n.replaces, 7);
    }

    #[test]
    fn reads_image_data() {
        let v = Value::from((1i32, 1i32, 3i32, false, 8i32, 3i32, vec![1u8, 2, 3]));
        assert_eq!(image_data(&v).unwrap().rgba, vec![1, 2, 3, 255]);
        assert!(image_data(&Value::from("x")).is_none());
    }
}
