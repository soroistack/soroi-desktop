//! Starts the SMTP and HTTP listeners. When a port is taken, it finds out whether another Mailroom
//! holds it (then the window just reads the shared folder) or some other program.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use crate::{http, smtp};

#[derive(Clone, Debug, PartialEq)]
pub enum Listen {
    /// This process catches mail here.
    Ours(String),
    /// Another Mailroom (a window or `--serve`) holds the port and saves into the same folder.
    Shared(String),
    /// Some other program holds the port, often Mailpit.
    Taken(String),
    Failed(String),
    Off,
}

fn bind(addr: &str) -> Result<TcpListener, std::io::Error> {
    TcpListener::bind(addr)
}

/// Asks the HTTP port whether a Mailroom answers there.
fn is_mailroom(http: &str) -> bool {
    let Some(addr) = http.to_socket_addrs().ok().and_then(|mut a| a.next()) else { return false };
    let Ok(mut c) = TcpStream::connect_timeout(&addr, Duration::from_millis(400)) else { return false };
    let _ = c.set_read_timeout(Some(Duration::from_millis(800)));
    if c.write_all(b"GET /api/v1/info HTTP/1.0\r\nHost: localhost\r\n\r\n").is_err() {
        return false;
    }
    let mut out = String::new();
    let _ = c.take(4096).read_to_string(&mut out);
    out.contains("\"App\":\"mailroom\"")
}

fn taken(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::AddrInUse
}

/// Binds the HTTP port and serves it on a background thread. An empty address turns it off.
pub fn http(addr: &str, dir: PathBuf) -> Listen {
    if addr.is_empty() {
        return Listen::Off;
    }
    match bind(addr) {
        Ok(l) => {
            thread::Builder::new().name("http-accept".into()).spawn(move || http::serve(l, dir)).ok();
            Listen::Ours(addr.to_string())
        }
        Err(e) if taken(&e) && is_mailroom(addr) => Listen::Shared(addr.to_string()),
        Err(e) if taken(&e) => Listen::Taken(addr.to_string()),
        Err(e) => Listen::Failed(format!("{addr}: {e}")),
    }
}

/// Binds the SMTP port and serves it on a background thread. `http` is asked when the port is
/// taken, to tell another Mailroom from another program.
pub fn smtp(
    addr: &str,
    http: &str,
    dir: PathBuf,
    keep: usize,
    on_mail: impl Fn(&str) + Send + Sync + Clone + 'static,
) -> Listen {
    match bind(addr) {
        Ok(l) => {
            let cfg = smtp::Config { dir, keep };
            thread::Builder::new().name("smtp-accept".into()).spawn(move || smtp::serve(l, cfg, on_mail)).ok();
            Listen::Ours(addr.to_string())
        }
        Err(e) if taken(&e) && !http.is_empty() && is_mailroom(http) => Listen::Shared(addr.to_string()),
        Err(e) if taken(&e) => Listen::Taken(addr.to_string()),
        Err(e) => Listen::Failed(format!("{addr}: {e}")),
    }
}

impl Listen {
    /// This process or another Mailroom catches mail here.
    pub fn up(&self) -> bool {
        matches!(self, Listen::Ours(_) | Listen::Shared(_))
    }
}
