use std::collections::HashMap;

use latch::auth;
use smithay_client_toolkit::reexports::calloop::channel::Sender;
use zbus::blocking::{Connection, MessageIterator};
use zbus::message::{Message, Type};
use zbus::zvariant::{OwnedValue, Value};

use crate::helper;

const POLKIT: &str = "org.freedesktop.PolicyKit1";
const AUTHORITY_PATH: &str = "/org/freedesktop/PolicyKit1/Authority";
const AUTHORITY: &str = "org.freedesktop.PolicyKit1.Authority";
const AGENT: &str = "org.freedesktop.PolicyKit1.AuthenticationAgent";
const AGENT_PATH: &str = "/dev/soroi/Latch/Agent";
const CANCELLED: &str = "org.freedesktop.PolicyKit1.Error.Cancelled";
const FAILED: &str = "org.freedesktop.PolicyKit1.Error.Failed";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ask {
    pub message: String,
    pub what: String,
    pub asker: Option<String>,
    pub user: String,
    pub own_password: bool,
}

pub struct Request {
    pub ask: Ask,
    pub cookie: String,
    call: Message,
}

pub enum Wake {
    Begin(Request),
    Cancel(String),
    PolkitGone,
    Helper(u64, helper::Event),
}

pub struct Bus(Connection);

impl Bus {
    pub fn serve(tx: Sender<Wake>) -> Result<Bus, String> {
        let session = std::env::var("XDG_SESSION_ID").map_err(|_| "XDG_SESSION_ID is not set, so this is no login session")?;
        let conn = Connection::system().map_err(|e| format!("no system bus: {e}"))?;
        let messages = MessageIterator::from(&conn);
        let rule = format!("type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg0='{POLKIT}'");
        let dbus = "org.freedesktop.DBus";
        conn.call_method(Some(dbus), "/org/freedesktop/DBus", Some(dbus), "AddMatch", &rule).map_err(|e| e.to_string())?;
        register(&conn, &session).map_err(|e| format!("polkit did not take this agent: {e}"))?;
        let bus = conn.clone();
        std::thread::spawn(move || {
            for message in messages.flatten() {
                if let Some(wake) = read(&bus, &session, message)
                    && tx.send(wake).is_err()
                {
                    return;
                }
            }
            std::process::exit(1);
        });
        Ok(Bus(conn))
    }

    pub fn passed(&self, r: &Request) {
        let _ = self.0.reply(&r.call.header(), &());
    }

    pub fn cancelled(&self, r: &Request) {
        let _ = self.0.reply_error(&r.call.header(), CANCELLED, &"The password window was closed");
    }
}

fn register(conn: &Connection, session: &str) -> zbus::Result<()> {
    let subject = ("unix-session", HashMap::from([("session-id", Value::from(session))]));
    let locale = std::env::var("LC_ALL").or_else(|_| std::env::var("LANG")).unwrap_or_else(|_| "C".into());
    let body = (subject, locale, AGENT_PATH);
    conn.call_method(Some(POLKIT), AUTHORITY_PATH, Some(AUTHORITY), "RegisterAuthenticationAgent", &body).map(|_| ())
}

fn read(conn: &Connection, session: &str, message: Message) -> Option<Wake> {
    let header = message.header();
    let member = header.member()?.as_str();
    if message.message_type() == Type::Signal {
        let (name, _, owner): (String, String, String) = message.body().deserialize().ok()?;
        if member != "NameOwnerChanged" || name != POLKIT {
            return None;
        }
        if !owner.is_empty()
            && let Err(e) = register(conn, session)
        {
            eprintln!("latch-agent: polkit restarted and did not take this agent: {e}");
        }
        return Some(Wake::PolkitGone);
    }
    if message.message_type() != Type::MethodCall || header.interface()?.as_str() != AGENT {
        return None;
    }
    match member {
        "BeginAuthentication" => {
            let request = parse(&message);
            if request.is_none() {
                let _ = conn.reply_error(&header, FAILED, &"No user can give this permission");
            }
            request.map(Wake::Begin)
        }
        "CancelAuthentication" => {
            let cookie: String = message.body().deserialize().ok()?;
            let _ = conn.reply(&header, &());
            Some(Wake::Cancel(cookie))
        }
        _ => None,
    }
}

type Identity = (String, HashMap<String, OwnedValue>);
type Begin = (String, String, String, HashMap<String, String>, String, Vec<Identity>);

fn parse(call: &Message) -> Option<Request> {
    let (action, message, _icon, details, cookie, identities): Begin = call.body().deserialize().ok()?;
    let uids: Vec<u32> = identities
        .iter()
        .filter(|(kind, _)| kind == "unix-user")
        .filter_map(|(_, d)| d.get("uid").and_then(|v| v.downcast_ref::<u32>().ok()))
        .collect();
    let me = unsafe { libc::getuid() };
    let uid = pick(&uids, me)?;
    let ask = Ask {
        message,
        what: details.get("command_line").or(details.get("program")).cloned().unwrap_or(action),
        asker: details.get("polkit.subject-pid").and_then(|pid| program(pid)),
        user: auth::user_name(uid)?,
        own_password: uid == me,
    };
    Some(Request { ask, cookie, call: call.clone() })
}

fn pick(uids: &[u32], me: u32) -> Option<u32> {
    uids.iter().find(|u| **u == me).or(uids.first()).copied()
}

fn program(pid: &str) -> Option<String> {
    let exe = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;
    Some(exe.file_name()?.to_string_lossy().trim_end_matches(" (deleted)").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_for_your_own_password_when_it_counts() {
        assert_eq!(pick(&[0, 1001, 1000], 1000), Some(1000));
        assert_eq!(pick(&[0, 1001], 1000), Some(0));
        assert_eq!(pick(&[], 1000), None);
    }
}
