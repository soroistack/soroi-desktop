//! Desktop notifications, and what the person clicks on them.

use std::sync::mpsc::Sender;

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

/// A notification on screen: the bus name of the program that shows it, and its number there.
/// Numbers start again when that program restarts, so the number alone is not enough.
pub type Shown = (String, u32);

// macOS shows no buttons, so it uses only a part.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Debug)]
pub enum Event {
    /// A button or a click. The token lets the opened window take the focus.
    Action {
        on: Shown,
        key: String,
        token: Option<String>,
    },
}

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
        // A timeout of 0 keeps the reminder on screen until the person closes it.
        let args = (
            n.app,
            0u32,
            n.icon,
            n.title.as_str(),
            n.body.as_str(),
            actions,
            hints,
            0i32,
        );
        let reply = session()?
            .call_method(Some(NAME), PATH, Some(NAME), "Notify", &args)
            .map_err(|e| e.to_string())?;
        let sender = reply.header().sender().map(|s| s.to_string());
        let id: u32 = reply.body().deserialize().map_err(|e| e.to_string())?;
        Ok((sender.unwrap_or_default(), id))
    }

    /// Passes clicks on until `tx` closes.
    pub fn listen(tx: Sender<Event>) {
        thread::spawn(move || {
            loop {
                if let Err(e) = pass_on(&tx) {
                    eprintln!("dayglass: notification signals: {e}");
                }
                thread::sleep(Duration::from_secs(5));
            }
        });
    }

    fn pass_on(tx: &Sender<Event>) -> zbus::Result<()> {
        let conn = Connection::session()?;
        let rule = format!("type='signal',interface='{NAME}'");
        let rule = MatchRule::try_from(rule.as_str())?;
        let mut tokens: HashMap<Shown, String> = HashMap::new();
        for msg in MessageIterator::for_match_rule(rule, &conn, Some(64))? {
            let msg = msg?;
            let header = msg.header();
            let Some(sender) = header.sender().map(|s| s.to_string()) else {
                continue;
            };
            match header.member().map(|m| m.as_str()) {
                Some("ActivationToken") => {
                    if let Ok((id, token)) = msg.body().deserialize::<(u32, String)>() {
                        tokens.insert((sender, id), token);
                    }
                }
                Some("ActionInvoked") => {
                    if let Ok((id, key)) = msg.body().deserialize::<(u32, String)>() {
                        let on = (sender, id);
                        let token = tokens.remove(&on);
                        if tx.send(Event::Action { on, key, token }).is_err() {
                            return Ok(());
                        }
                    }
                }
                Some("NotificationClosed") => {
                    if let Ok((id, _)) = msg.body().deserialize::<(u32, u32)>() {
                        tokens.remove(&(sender, id));
                    }
                }
                _ => {}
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
        let script = [
            "on run a",
            "display notification (item 2 of a) with title (item 1 of a)",
            "end run",
        ];
        let mut cmd = std::process::Command::new("osascript");
        for line in script {
            cmd.args(["-e", line]);
        }
        let status = cmd
            .args(["--", &n.title, &n.body])
            .status()
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(format!("osascript ended with {status}"));
        }
        Ok((String::new(), 0))
    }

    pub fn listen(tx: Sender<Event>) {
        // Keeps the channel open. Without buttons no event ever comes.
        std::mem::forget(tx);
    }
}

pub use imp::{listen, send};
