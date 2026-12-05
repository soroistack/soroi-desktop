//! A small SMTP server that keeps every mail. It takes any login, any sender and any recipient,
//! and never sends anything on. No TLS: it listens on localhost for dev apps.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use crate::store::Store;

/// Mailpit's default limit too.
const MAX_SIZE: usize = 50 * 1024 * 1024;
const MAX_LINE: usize = 64 * 1024;

pub struct Config {
    pub dir: PathBuf,
    pub keep: usize,
}

/// Takes connections until the listener fails. `on_mail` runs after each saved mail.
pub fn serve(listener: TcpListener, cfg: Config, on_mail: impl Fn(&str) + Send + Sync + Clone + 'static) {
    let cfg = std::sync::Arc::new(cfg);
    for conn in listener.incoming() {
        let Ok(conn) = conn else { continue };
        let cfg = cfg.clone();
        let on_mail = on_mail.clone();
        let _ = thread::Builder::new().name("smtp".into()).spawn(move || {
            let _ = conn.set_read_timeout(Some(Duration::from_secs(300)));
            if let Err(e) = session(conn, &cfg, &on_mail) {
                eprintln!("mailroom: smtp: {e}");
            }
        });
    }
}

struct Envelope {
    from: Option<String>,
    to: Vec<String>,
}

fn session(conn: TcpStream, cfg: &Config, on_mail: &dyn Fn(&str)) -> std::io::Result<()> {
    let mut out = conn.try_clone()?;
    let mut input = BufReader::new(conn);
    let store = Store::open(cfg.dir.clone());
    let mut env = Envelope { from: None, to: Vec::new() };
    let mut say = |s: &str| out.write_all(format!("{s}\r\n").as_bytes());
    say("220 mailroom ESMTP ready")?;
    loop {
        let Some(line) = read_line(&mut input)? else { return Ok(()) };
        let line = String::from_utf8_lossy(&line).trim_end().to_string();
        let (verb, arg) = line.split_once(' ').unwrap_or((&line, ""));
        let arg = arg.trim();
        match verb.to_ascii_uppercase().as_str() {
            "HELO" => say("250 mailroom")?,
            "EHLO" => {
                say("250-mailroom")?;
                say(&format!("250-SIZE {MAX_SIZE}"))?;
                say("250-8BITMIME")?;
                say("250-SMTPUTF8")?;
                say("250-PIPELINING")?;
                say("250 AUTH PLAIN LOGIN")?;
            }
            "AUTH" => {
                let mut words = arg.split_whitespace();
                match words.next().map(str::to_ascii_uppercase).as_deref() {
                    Some("PLAIN") => {
                        if words.next().is_none() {
                            say("334 ")?;
                            read_line(&mut input)?;
                        }
                        say("235 2.7.0 Authentication successful")?;
                    }
                    Some("LOGIN") => {
                        if words.next().is_none() {
                            say("334 VXNlcm5hbWU6")?;
                            read_line(&mut input)?;
                        }
                        say("334 UGFzc3dvcmQ6")?;
                        read_line(&mut input)?;
                        say("235 2.7.0 Authentication successful")?;
                    }
                    _ => say("504 5.5.4 Unrecognized authentication type")?,
                }
            }
            "MAIL" => match path_after(arg, "FROM:") {
                Some(from) => {
                    env = Envelope { from: Some(from), to: Vec::new() };
                    say("250 2.1.0 Ok")?;
                }
                None => say("501 5.5.4 Syntax: MAIL FROM:<address>")?,
            },
            "RCPT" => match (path_after(arg, "TO:"), &env.from) {
                (_, None) => say("503 5.5.1 Need MAIL first")?,
                (Some(to), Some(_)) if !to.is_empty() => {
                    env.to.push(to);
                    say("250 2.1.5 Ok")?;
                }
                _ => say("501 5.5.4 Syntax: RCPT TO:<address>")?,
            },
            "DATA" => {
                if env.to.is_empty() {
                    say("503 5.5.1 Need RCPT first")?;
                    continue;
                }
                say("354 End data with <CR><LF>.<CR><LF>")?;
                let Some(body) = read_data(&mut input)? else {
                    say("552 5.3.4 Message too big")?;
                    env = Envelope { from: None, to: Vec::new() };
                    continue;
                };
                let from = env.from.take().unwrap_or_default();
                match store.save(&body, &from, &env.to, cfg.keep) {
                    Ok(id) => {
                        say(&format!("250 2.0.0 Ok: queued as {id}"))?;
                        on_mail(&id);
                    }
                    Err(e) => say(&format!("451 4.3.0 Cannot save: {e}"))?,
                }
                env.to.clear();
            }
            "RSET" => {
                env = Envelope { from: None, to: Vec::new() };
                say("250 2.0.0 Ok")?;
            }
            "NOOP" => say("250 2.0.0 Ok")?,
            "VRFY" => say("252 2.1.5 Cannot verify, but will take it")?,
            "STARTTLS" => say("454 4.7.0 TLS not available")?,
            "QUIT" => {
                say("221 2.0.0 Bye")?;
                return Ok(());
            }
            "" => {}
            _ => say("500 5.5.2 Unknown command")?,
        }
    }
}

/// The address in `FROM:<a@b> SIZE=1`. An empty `<>` sender is allowed.
fn path_after(arg: &str, key: &str) -> Option<String> {
    let rest = arg.get(..key.len()).filter(|p| p.eq_ignore_ascii_case(key)).map(|_| arg[key.len()..].trim_start())?;
    let addr = match rest.strip_prefix('<') {
        Some(r) => r.split_once('>')?.0,
        None => rest.split_whitespace().next().unwrap_or(""),
    };
    Some(addr.trim().to_string())
}

/// One line with its ending, or None at the end of the stream. Overlong lines are cut.
fn read_line(input: &mut impl BufRead) -> std::io::Result<Option<Vec<u8>>> {
    let mut buf = Vec::new();
    let n = Read::take(&mut *input, MAX_LINE as u64).read_until(b'\n', &mut buf)?;
    Ok((n > 0).then_some(buf))
}

/// The message up to the lone dot, with dot-stuffing undone. None when it is too big; the rest is
/// still read, so the session goes on.
fn read_data(input: &mut impl BufRead) -> std::io::Result<Option<Vec<u8>>> {
    let mut body = Vec::new();
    let mut big = false;
    loop {
        let Some(line) = read_line(input)? else {
            return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "connection closed in DATA"));
        };
        if line == b".\r\n" || line == b".\n" || line == b"." {
            return Ok((!big).then_some(body));
        }
        let line = if line.starts_with(b".") { &line[1..] } else { &line[..] };
        if body.len() + line.len() > MAX_SIZE {
            big = true;
            body.clear();
        }
        if !big {
            body.extend_from_slice(line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::net::TcpListener;

    #[test]
    fn paths() {
        assert_eq!(path_after("FROM:<a@b.c> SIZE=12", "FROM:").as_deref(), Some("a@b.c"));
        assert_eq!(path_after("from: <a@b.c>", "FROM:").as_deref(), Some("a@b.c"));
        assert_eq!(path_after("FROM:<>", "FROM:").as_deref(), Some(""));
        assert_eq!(path_after("TO:x@y.z", "TO:").as_deref(), Some("x@y.z"));
        assert_eq!(path_after("bogus", "TO:"), None);
    }

    #[test]
    fn whole_session() {
        let dir = std::env::temp_dir().join(format!("mailroom-smtp-{}", std::process::id()));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let cfg = Config { dir: dir.clone(), keep: 0 };
        thread::spawn(move || serve(listener, cfg, |_| {}));
        let mut c = TcpStream::connect(addr).unwrap();
        let script = "EHLO test\r\nAUTH LOGIN\r\ndXNlcg==\r\ncGFzcw==\r\nMAIL FROM:<app@x.test>\r\nRCPT TO:<ann@x.test>\r\nDATA\r\nSubject: Hi\r\n\r\n..dot line\r\nbody\r\n.\r\nQUIT\r\n";
        c.write_all(script.as_bytes()).unwrap();
        let mut reply = String::new();
        c.read_to_string(&mut reply).unwrap();
        assert!(reply.contains("235 2.7.0"), "{reply}");
        assert!(reply.contains("250 2.0.0 Ok: queued as"), "{reply}");
        assert!(reply.trim_end().ends_with("221 2.0.0 Bye"), "{reply}");
        let mut st = Store::open(dir.clone());
        let list = st.list();
        assert_eq!(list.len(), 1);
        let m = st.load(&list[0].id).unwrap();
        assert!(m.text.starts_with(".dot line") && m.text.contains("body"), "{:?}", m.text);
        assert_eq!(m.return_path, "app@x.test");
        let _ = std::fs::remove_dir_all(dir);
    }
}
