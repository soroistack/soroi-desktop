//! Desktop notifications, and what the person clicks on them.

use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};

// macOS shows no buttons, so it uses only a part.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Debug)]
pub struct Note {
    pub app: &'static str,
    pub icon: &'static str,
    pub title: String,
    pub body: String,
    /// Key and label. The key "default" is a click on the notification itself.
    pub actions: Vec<(&'static str, &'static str)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Target {
    pub space: String,
    pub room: String,
    pub thread: Option<String>,
}

/// A notification on screen: the bus name of the program that shows it, and its number there.
/// Numbers start again when that program restarts, so the number alone is not enough.
pub type Shown = (String, u32);

#[cfg(target_os = "linux")]
mod imp {
    use std::collections::HashMap;
    use std::sync::OnceLock;
    use std::thread;
    use std::time::Duration;

    use zbus::MatchRule;
    use zbus::blocking::{Connection, MessageIterator};
    use zbus::zvariant::Value;

    use super::*;

    const NAME: &str = "org.freedesktop.Notifications";
    const PATH: &str = "/org/freedesktop/Notifications";

    fn session() -> Result<&'static Connection, String> {
        static CONN: OnceLock<Connection> = OnceLock::new();
        if let Some(c) = CONN.get() {
            return Ok(c);
        }
        let c = Connection::session().map_err(|e| e.to_string())?;
        Ok(CONN.get_or_init(|| c))
    }

    pub fn send(n: &Note) -> Result<Shown, String> {
        let actions: Vec<&str> = n.actions.iter().flat_map(|(k, l)| [*k, *l]).collect();
        let mut hints: HashMap<&str, Value> = HashMap::new();
        hints.insert("desktop-entry", Value::from(n.icon));
        hints.insert("urgency", Value::from(1u8));
        // A timeout of -1 lets the desktop decide how long it stays.
        // The body is markup, so text that other people wrote must not become tags or links.
        let body = n.body.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let args = (n.app, 0u32, n.icon, n.title.as_str(), body.as_str(), actions, hints, -1i32);
        let reply = session()?
            .call_method(Some(NAME), PATH, Some(NAME), "Notify", &args)
            .map_err(|e| e.to_string())?;
        let sender = reply.header().sender().map(|s| s.to_string());
        let id: u32 = reply.body().deserialize().map_err(|e| e.to_string())?;
        Ok((sender.unwrap_or_default(), id))
    }

    /// Passes clicks on until `tx` closes.
    pub fn listen(tx: Sender<Shown>) {
        thread::spawn(move || {
            loop {
                if let Err(e) = pass_on(&tx) {
                    eprintln!("soroi-chat: notification signals: {e}");
                }
                thread::sleep(Duration::from_secs(5));
            }
        });
    }

    fn pass_on(tx: &Sender<Shown>) -> zbus::Result<()> {
        let conn = Connection::session()?;
        let rule = format!("type='signal',interface='{NAME}'");
        let rule = MatchRule::try_from(rule.as_str())?;
        for msg in MessageIterator::for_match_rule(rule, &conn, Some(64))? {
            let msg = msg?;
            let header = msg.header();
            let Some(sender) = header.sender().map(|s| s.to_string()) else {
                continue;
            };
            if header.member().is_some_and(|m| m.as_str() == "ActionInvoked")
                && let Ok((id, _)) = msg.body().deserialize::<(u32, String)>()
                && tx.send((sender, id)).is_err()
            {
                return Ok(());
            }
        }
        Ok(())
    }
}

#[cfg(not(target_os = "linux"))]
mod imp {
    use super::*;

    /// macOS shows the text. Buttons need a signed app bundle, so there are none.
    pub fn send(n: &Note) -> Result<Shown, String> {
        let script = ["on run a", "display notification (item 2 of a) with title (item 1 of a)", "end run"];
        let mut cmd = std::process::Command::new("osascript");
        for line in script {
            cmd.args(["-e", line]);
        }
        let status = cmd.args(["--", &n.title, &n.body]).status().map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(format!("osascript ended with {status}"));
        }
        Ok((String::new(), 0))
    }

    pub fn listen(tx: Sender<Shown>) {
        // Keeps the channel open. Without buttons no event ever comes.
        std::mem::forget(tx);
    }
}

pub fn poster(clicked: impl Fn(Target) + Send + 'static) -> Sender<(Note, Target)> {
    let (tx, rx) = channel::<(Note, Target)>();
    std::thread::spawn(move || {
        // The listener starts with the first notification.
        let Ok(first) = rx.recv() else { return };
        let shown = Arc::new(Mutex::new(Vec::<(Shown, Target)>::new()));
        let (clicks, on) = channel();
        imp::listen(clicks);
        let list = shown.clone();
        std::thread::spawn(move || {
            for id in on {
                let mut list = list.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(i) = list.iter().position(|(s, _)| *s == id) {
                    clicked(list.remove(i).1);
                }
            }
        });
        for (note, target) in std::iter::once(first).chain(rx) {
            match imp::send(&note) {
                Ok(s) => {
                    let mut list = shown.lock().unwrap_or_else(|e| e.into_inner());
                    list.push((s, target));
                    if list.len() > 50 {
                        list.remove(0);
                    }
                }
                Err(e) => eprintln!("soroi-chat: no notification: {e}"),
            }
        }
    });
    tx
}
