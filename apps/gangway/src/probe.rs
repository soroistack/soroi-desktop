//! Checks that a host answers on its SSH port, and reads the server's banner. It never logs in.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use crate::model::{Probe, Reach};

const CONNECT: Duration = Duration::from_secs(4);
const BANNER: Duration = Duration::from_secs(3);

pub fn probe(host: &str, port: u16) -> Probe {
    let down = |why: &str| Probe {
        reach: Reach::Down(why.into()),
        ms: 0,
        software: String::new(),
        os: String::new(),
        addr: String::new(),
    };
    let addrs: Vec<_> = match (host, port).to_socket_addrs() {
        Ok(a) => a.collect(),
        Err(_) => return down("Unknown host"),
    };
    let mut why = "No answer";
    for addr in addrs {
        let start = Instant::now();
        let mut s = match TcpStream::connect_timeout(&addr, CONNECT) {
            Ok(s) => s,
            Err(e) => {
                if e.kind() == std::io::ErrorKind::ConnectionRefused {
                    why = "Refused";
                }
                continue;
            }
        };
        let ms = start.elapsed().as_millis() as u32;
        let _ = s.set_read_timeout(Some(BANNER));
        let line = read_banner(&mut s);
        // Our own banner first, so the server logs a plain closed connection, not a broken identification.
        if line.is_some() {
            let _ = s.write_all(format!("SSH-2.0-Gangway_{}\r\n", env!("CARGO_PKG_VERSION")).as_bytes());
        }
        let _ = s.shutdown(Shutdown::Both);
        let addr = addr.ip().to_string();
        return match line {
            Some(l) => {
                let (software, os) = parse_banner(&l);
                Probe { reach: Reach::Up, ms, software, os, addr }
            }
            None => Probe { reach: Reach::NotSsh, ms, software: String::new(), os: String::new(), addr },
        };
    }
    down(why)
}

/// The first line that starts with "SSH-". Servers may send other lines before it.
fn read_banner(s: &mut TcpStream) -> Option<String> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 256];
    while buf.len() < 2048 {
        let n = s.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        let text = String::from_utf8_lossy(&buf);
        let mut lines = text.split('\n');
        let done: Vec<&str> = lines.by_ref().collect();
        for l in &done[..done.len() - 1] {
            if l.starts_with("SSH-") {
                return Some(l.trim_end().to_string());
            }
        }
    }
    None
}

/// "SSH-2.0-OpenSSH_9.6p1 Ubuntu-3ubuntu13" gives ("OpenSSH 9.6p1", "Ubuntu").
pub fn parse_banner(line: &str) -> (String, String) {
    let rest = line.splitn(3, '-').nth(2).unwrap_or_default();
    let (soft, comment) = rest.split_once(' ').unwrap_or((rest, ""));
    let soft = soft.replacen('_', " ", 1);
    let os = comment.split(['-', ' ']).next().unwrap_or_default().to_string();
    (soft, os)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn banners() {
        assert_eq!(parse_banner("SSH-2.0-OpenSSH_9.6p1 Ubuntu-3ubuntu13.5"), ("OpenSSH 9.6p1".into(), "Ubuntu".into()));
        assert_eq!(parse_banner("SSH-2.0-OpenSSH_8.4p1 Debian-5+deb11u3"), ("OpenSSH 8.4p1".into(), "Debian".into()));
        assert_eq!(parse_banner("SSH-2.0-dropbear_2022.83"), ("dropbear 2022.83".into(), String::new()));
        assert_eq!(parse_banner("SSH-2.0-Go"), ("Go".into(), String::new()));
    }

    #[test]
    fn reads_a_local_banner() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let t = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            s.write_all(b"hello\r\nSSH-2.0-OpenSSH_9.9 Arch\r\n").unwrap();
            let mut got = Vec::new();
            let _ = s.read_to_end(&mut got);
            String::from_utf8(got).unwrap()
        });
        let p = probe("127.0.0.1", port);
        assert_eq!(p.reach, Reach::Up);
        assert_eq!(p.software, "OpenSSH 9.9");
        assert!(t.join().unwrap().starts_with("SSH-2.0-Gangway_"));
    }

    #[test]
    fn closed_port_is_refused() {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        assert_eq!(probe("127.0.0.1", port).reach, Reach::Down("Refused".into()));
    }
}
