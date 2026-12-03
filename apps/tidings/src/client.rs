//! Talks to the Tidings daemon from the window and the command line.

use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;

use zbus::MatchRule;
use zbus::blocking::fdo::DBusProxy;
use zbus::blocking::{Connection, MessageIterator, Proxy, connection};
use zbus::names::BusName;
use zbus::proxy::CacheProperties;

use crate::model::Daemon;
use crate::poller::Cmd;

pub const NAME: &str = "dev.soroi.Tidings";
pub const PATH: &str = "/dev/soroi/Tidings";
pub const IFACE: &str = "dev.soroi.Tidings1";
const FDN: &str = "org.freedesktop.Notifications";

fn connect() -> zbus::Result<Connection> {
    connection::Builder::session()?.method_timeout(Duration::from_secs(3)).build()
}

fn owned(conn: &Connection, name: &'static str) -> bool {
    let name = BusName::from_static_str(name).expect("valid bus name");
    DBusProxy::new(conn).and_then(|p| Ok(p.name_has_owner(name)?)).unwrap_or(false)
}

fn proxy(conn: &Connection) -> zbus::Result<Proxy<'static>> {
    zbus::blocking::proxy::Builder::new(conn)
        .destination(NAME)?
        .path(PATH)?
        .interface(IFACE)?
        .cache_properties(CacheProperties::No)
        .build()
}

/// The daemon that owns the notification name. Asks only when it has an owner, so nothing starts by itself.
fn server_name(conn: &Connection) -> Option<String> {
    if !owned(conn, FDN) {
        return None;
    }
    let p = Proxy::new(conn, FDN, "/org/freedesktop/Notifications", FDN).ok()?;
    let (name, ..): (String, String, String, String) = p.call("GetServerInformation", &()).ok()?;
    Some(name)
}

pub fn other_daemon() -> Option<String> {
    server_name(&connect().ok()?)
}

pub fn status() -> Daemon {
    let Ok(conn) = connect() else { return Daemon::default() };
    if !owned(&conn, NAME) {
        return Daemon { other: server_name(&conn).unwrap_or_default(), ..Daemon::default() };
    }
    let Ok(p) = proxy(&conn) else { return Daemon::default() };
    Daemon {
        running: true,
        other: String::new(),
        paused: p.get_property("Paused").unwrap_or(false),
        shown: p.get_property("Shown").unwrap_or(0),
        waiting: p.get_property("Waiting").unwrap_or(0),
    }
}

/// Runs a call on the daemon. `None` when it does not run.
fn call(f: impl FnOnce(&Proxy<'static>) -> zbus::Result<()>) -> Option<Result<(), String>> {
    let conn = connect().ok()?;
    if !owned(&conn, NAME) {
        return None;
    }
    Some(proxy(&conn).and_then(|p| f(&p)).map_err(|e| e.to_string()))
}

fn need(r: Option<Result<(), String>>) -> Result<(), String> {
    r.unwrap_or(Err("The Tidings daemon does not run".into()))
}

pub fn set_paused(on: bool) -> Result<(), String> {
    need(call(|p| p.set_property("Paused", on).map_err(Into::into)))
}

pub fn show_again(key: &str) -> Result<(), String> {
    need(call(|p| p.call("ShowAgain", &(key,))))
}

pub fn close_all() -> Result<(), String> {
    need(call(|p| p.call("CloseAll", &())))
}

/// The daemon owns the history file while it runs.
pub fn delete(keys: &[String]) -> Option<Result<(), String>> {
    call(|p| p.call("Delete", &(keys,)))
}

pub fn clear() -> Option<Result<(), String>> {
    call(|p| p.call("Clear", &()))
}

/// `tidings send` on Linux hands the notice to notify-send, which any daemon receives.
pub fn send(app: &str, summary: &str, body: &str, urgency: &str) -> Result<(), String> {
    let status = std::process::Command::new("notify-send")
        .args(["-a", app, "-u", urgency, summary, body])
        .status()
        .map_err(|e| format!("notify-send: {e}"))?;
    if status.success() { Ok(()) } else { Err("notify-send failed".into()) }
}

/// Sends `Changed` when the daemon signals a change, starts or stops.
pub fn watch(tx: Sender<Cmd>) {
    for rule in [
        format!("type='signal',path='{PATH}'"),
        "type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg0='dev.soroi.Tidings'".to_string(),
        format!("type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg0='{FDN}'"),
    ] {
        let tx = tx.clone();
        thread::spawn(move || {
            loop {
                if let Ok(conn) = Connection::session()
                    && let Ok(rule) = MatchRule::try_from(rule.as_str())
                    && let Ok(signals) = MessageIterator::for_match_rule(rule, &conn, Some(32))
                {
                    for _ in signals {
                        if tx.send(Cmd::Changed).is_err() {
                            return;
                        }
                    }
                }
                thread::sleep(Duration::from_secs(5));
            }
        });
    }
}
