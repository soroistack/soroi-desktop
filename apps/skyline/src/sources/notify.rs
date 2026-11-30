//! The pause state and waiting count of Tidings or dunst, read over D-Bus. Both signal each change.

use std::time::Duration;

use zbus::MatchRule;
use zbus::blocking::{Connection, MessageIterator, Proxy};

use super::Tx;
use crate::model::{Notify, Update};

const DEST: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
const IFACE: &str = "org.dunstproject.cmd0";

fn read(conn: &Connection) -> Option<Notify> {
    let p = Proxy::new(conn, DEST, PATH, IFACE).ok()?;
    let paused: bool = p.get_property("paused").ok()?;
    let waiting: u32 = p.get_property("waitingLength").ok()?;
    Some(Notify { paused, waiting })
}

pub fn run(tx: Tx) {
    loop {
        let Ok(conn) = Connection::session() else {
            std::thread::sleep(Duration::from_secs(5));
            continue;
        };
        let mut last = read(&conn);
        if tx.send(Update::Notify(last)).is_err() {
            return;
        }
        let rule = MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface("org.freedesktop.DBus.Properties")
            .and_then(|b| b.path(PATH))
            .map(|b| b.build());
        let Ok(rule) = rule else { return };
        let Ok(signals) = MessageIterator::for_match_rule(rule, &conn, Some(16)) else {
            std::thread::sleep(Duration::from_secs(5));
            continue;
        };
        for _ in signals {
            let now = read(&conn);
            if now != last {
                last = now;
                if tx.send(Update::Notify(now)).is_err() {
                    return;
                }
            }
        }
    }
}

pub fn toggle_pause() {
    std::thread::spawn(|| {
        let Ok(conn) = Connection::session() else { return };
        let Ok(p) = Proxy::new(&conn, DEST, PATH, IFACE) else { return };
        if let Ok(paused) = p.get_property::<bool>("paused") {
            let _ = p.set_property("paused", !paused);
        }
    });
}
