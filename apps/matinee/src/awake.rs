//! Keeps the screen awake while a video plays. Linux asks the session's ScreenSaver service, which
//! hypridle, KDE and others honour, and falls back to the desktop portal. macOS runs `caffeinate`.

use std::sync::mpsc::{Sender, channel};

pub struct Awake {
    tx: Option<Sender<bool>>,
    on: bool,
}

impl Awake {
    pub fn new() -> Awake {
        let (tx, rx) = channel::<bool>();
        let ok = std::thread::Builder::new()
            .name("awake".into())
            .spawn(move || {
                let mut held = imp::Held::default();
                for on in rx {
                    if on { held.take() } else { held.release() }
                }
                held.release();
            })
            .is_ok();
        Awake { tx: ok.then_some(tx), on: false }
    }

    pub fn set(&mut self, on: bool) {
        if on != self.on {
            self.on = on;
            if let Some(tx) = &self.tx {
                let _ = tx.send(on);
            }
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use std::collections::HashMap;

    use zbus::blocking::Connection;
    use zbus::zvariant::{OwnedObjectPath, Value};

    enum Lock {
        Cookie(u32),
        Portal(OwnedObjectPath),
    }

    #[derive(Default)]
    pub struct Held {
        conn: Option<Connection>,
        lock: Option<Lock>,
    }

    impl Held {
        fn conn(&mut self) -> Option<&Connection> {
            if self.conn.is_none() {
                self.conn = Connection::session().ok();
            }
            self.conn.as_ref()
        }

        pub fn take(&mut self) {
            if self.lock.is_some() {
                return;
            }
            let Some(c) = self.conn() else { return };
            let saver = c
                .call_method(
                    Some("org.freedesktop.ScreenSaver"),
                    "/org/freedesktop/ScreenSaver",
                    Some("org.freedesktop.ScreenSaver"),
                    "Inhibit",
                    &("matinee", "Playing a video"),
                )
                .and_then(|m| m.body().deserialize::<u32>());
            let lock = match saver {
                Ok(cookie) => Some(Lock::Cookie(cookie)),
                Err(_) => {
                    let mut opts: HashMap<&str, Value> = HashMap::new();
                    opts.insert("reason", Value::from("Playing a video"));
                    // 8 is "idle": the session must not blank or lock.
                    c.call_method(
                        Some("org.freedesktop.portal.Desktop"),
                        "/org/freedesktop/portal/desktop",
                        Some("org.freedesktop.portal.Inhibit"),
                        "Inhibit",
                        &("", 8u32, opts),
                    )
                    .and_then(|m| m.body().deserialize::<OwnedObjectPath>())
                    .ok()
                    .map(Lock::Portal)
                }
            };
            self.lock = lock;
        }

        pub fn release(&mut self) {
            let Some(lock) = self.lock.take() else { return };
            let Some(c) = self.conn() else { return };
            let _ = match lock {
                Lock::Cookie(cookie) => c.call_method(
                    Some("org.freedesktop.ScreenSaver"),
                    "/org/freedesktop/ScreenSaver",
                    Some("org.freedesktop.ScreenSaver"),
                    "UnInhibit",
                    &(cookie,),
                ),
                Lock::Portal(path) => c.call_method(
                    Some("org.freedesktop.portal.Desktop"),
                    path.as_str(),
                    Some("org.freedesktop.portal.Request"),
                    "Close",
                    &(),
                ),
            };
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use std::process::{Child, Command};

    #[derive(Default)]
    pub struct Held {
        child: Option<Child>,
    }

    impl Held {
        pub fn take(&mut self) {
            if self.child.is_none() {
                let pid = std::process::id().to_string();
                self.child = Command::new("caffeinate").args(["-d", "-i", "-w", &pid]).spawn().ok();
            }
        }

        pub fn release(&mut self) {
            if let Some(mut c) = self.child.take() {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
    }
}
