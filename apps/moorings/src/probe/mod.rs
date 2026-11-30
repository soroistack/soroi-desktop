//! Asks a port for its page: `GET /` with a short timeout, the title, and the favicon.

mod http;
mod icon;

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::model::{Health, Image, Probe};
use http::Response;
pub use icon::decode as decode_icon;

const CONNECT: Duration = Duration::from_millis(700);
/// A dev server may build the page on the first request.
const ANSWER: Duration = Duration::from_secs(15);
const HOPS: usize = 3;
const MAX_BODY: usize = 256 * 1024;

/// A TLS 1.2 ClientHello with one cipher suite. Any TLS server answers it with a handshake or an alert record.
const CLIENT_HELLO: &[u8] = &[
    0x16, 3, 1, 0, 45, 1, 0, 0, 41, 3, 3, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21,
    22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 0, 0, 2, 0xc0, 0x2f, 1, 0,
];

pub fn probe(host: &str, port: u16) -> Probe {
    let started = Instant::now();
    let mut p = Probe {
        health: Health::Silent,
        status: 0,
        reason: String::new(),
        title: String::new(),
        server: String::new(),
        redirect: String::new(),
        host: None,
        incomplete: false,
        millis: 0,
        icon: None,
        at: Instant::now(),
    };
    match get(host, host, port, "/") {
        Ok(Some(r)) => {
            p.millis = started.elapsed().as_millis() as u32;
            p.status = r.status;
            p.reason = r.reason.clone();
            p.server = [r.header("x-powered-by"), r.header("server")].into_iter().flatten().next().unwrap_or("").into();
            p.redirect = r.header("location").unwrap_or_default().to_string();
            p.health = if r.status >= 400 { Health::Error } else { Health::Up };
            // nginx says so when the port wants TLS.
            if r.status == 400 && r.text().contains("HTTPS port") {
                p.health = Health::Tls;
            }
            // The page behind the redirects names the app better than the redirect.
            let mut page = r;
            let mut name = host.to_string();
            for _ in 0..HOPS {
                let to = page.header("location").filter(|_| (300..400).contains(&page.status));
                let Some((h, path)) = to.and_then(|l| http::same_port(l, &name, port)) else { break };
                if h != name && !is_local(&h) {
                    break;
                }
                name = h;
                let Ok(Some(next)) = get(host, &name, port, &path) else {
                    p.incomplete = true;
                    break;
                };
                page = next;
            }
            if p.health == Health::Up {
                (p.status, p.reason) = (page.status, page.reason.clone());
                p.health = if page.status >= 400 { Health::Error } else { Health::Up };
            }
            p.title = http::title(&page.text());
            p.host = (name != host).then(|| name.clone());
            p.icon = favicon(host, &name, port, &page).map(Arc::new);
        }
        Ok(None) if is_tls(host, port) => p.health = Health::Tls,
        Ok(None) => p.health = Health::NotHttp,
        Err(_) => {}
    }
    p.at = Instant::now();
    p
}

fn connect(host: &str, port: u16) -> std::io::Result<TcpStream> {
    let host = host.trim_matches(['[', ']']);
    let mut addrs: Vec<SocketAddr> = (host, port).to_socket_addrs()?.collect();
    if host == "localhost" {
        // The hosts file may list only one of them.
        addrs = vec![SocketAddr::from(([127, 0, 0, 1], port)), SocketAddr::from(([0, 0, 0, 0, 0, 0, 0, 1], port))];
    }
    let mut last = std::io::Error::other("no address");
    for a in addrs {
        match TcpStream::connect_timeout(&a, CONNECT) {
            Ok(s) => {
                s.set_read_timeout(Some(ANSWER))?;
                s.set_write_timeout(Some(CONNECT))?;
                return Ok(s);
            }
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// True for a virtual host name that points at this computer.
fn is_local(name: &str) -> bool {
    // Both endings are reserved, so they never name a host on the internet.
    if name.ends_with(".localhost") || name.ends_with(".test") {
        return true;
    }
    let mut addrs = (name, 80).to_socket_addrs().into_iter().flatten().peekable();
    addrs.peek().is_some() && addrs.all(|a| a.ip().is_loopback())
}

/// `name` goes into the Host header. `Ok(None)` means the server answered or hung up, but not with HTTP.
fn get(host: &str, name: &str, port: u16, path: &str) -> std::io::Result<Option<Response>> {
    let mut s = connect(host, port)?;
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {name}:{port}\r\nAccept: text/html,*/*\r\nUser-Agent: moorings\r\nConnection: close\r\n\r\n"
    );
    s.write_all(req.as_bytes())?;
    let end = Instant::now() + ANSWER;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    while buf.len() < MAX_BODY && Instant::now() < end {
        match s.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(e) if buf.is_empty() && e.kind() != std::io::ErrorKind::ConnectionReset => return Err(e),
            Err(_) => break,
        }
        if http::complete(&buf) {
            break;
        }
    }
    Ok(http::parse(&buf))
}

fn is_tls(host: &str, port: u16) -> bool {
    let Ok(mut s) = connect(host, port) else { return false };
    let mut first = [0u8; 1];
    s.set_read_timeout(Some(CONNECT)).is_ok()
        && s.write_all(CLIENT_HELLO).is_ok()
        && s.read_exact(&mut first).is_ok()
        && matches!(first[0], 0x15 | 0x16)
}

fn favicon(host: &str, name: &str, port: u16, page: &Response) -> Option<Image> {
    if page.status >= 400 || !page.header("content-type").is_some_and(|c| c.contains("html")) {
        return None;
    }
    let linked = http::icon_link(&page.text())
        .and_then(|h| http::same_port(&h, name, port).filter(|(h, _)| h == name).map(|(_, p)| p));
    let tries = [linked, Some("/favicon.ico".into())];
    tries.into_iter().flatten().find_map(|path| {
        let r = get(host, name, port, &path).ok()??;
        if r.status == 200 { icon::decode(&r.body) } else { None }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// Answers each connection with the next reply, then stops.
    fn serve(replies: Vec<&'static [u8]>) -> u16 {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for r in replies {
                let Ok((mut s, _)) = l.accept() else { return };
                let mut b = [0u8; 2048];
                let _ = s.read(&mut b);
                let _ = s.write_all(r);
            }
        });
        port
    }

    #[test]
    fn reads_a_page() {
        let p = serve(vec![
            b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nX-Powered-By: Test\r\n\r\n<title>A &amp; B</title>",
        ]);
        let r = probe("localhost", p);
        assert_eq!((r.health, r.status, r.title.as_str(), r.server.as_str()), (Health::Up, 200, "A & B", "Test"));
    }

    #[test]
    fn follows_one_local_redirect() {
        let p = serve(vec![
            b"HTTP/1.1 302 Found\r\nLocation: /login\r\nContent-Length: 0\r\n\r\n",
            b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\n\r\n<title>Log in</title>",
        ]);
        let r = probe("localhost", p);
        assert_eq!((r.status, r.title.as_str(), r.redirect.as_str()), (200, "Log in", "/login"));
    }

    #[test]
    fn takes_the_virtual_host_of_a_redirect() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for i in 0..2 {
                let (mut s, _) = l.accept().unwrap();
                let mut b = [0u8; 2048];
                let n = s.read(&mut b).unwrap();
                let reply = if i == 0 {
                    format!(
                        "HTTP/1.1 301 Moved\r\nLocation: http://shop.localhost:{port}/\r\nContent-Length: 0\r\n\r\n"
                    )
                } else {
                    assert!(String::from_utf8_lossy(&b[..n]).contains(&format!("Host: shop.localhost:{port}")));
                    "HTTP/1.1 200 OK\r\nContent-Length: 19\r\n\r\n<title>Shop</title>".to_string()
                };
                s.write_all(reply.as_bytes()).unwrap();
            }
        });
        let r = probe("localhost", port);
        assert_eq!((r.host.as_deref(), r.title.as_str()), (Some("shop.localhost"), "Shop"));
    }

    #[test]
    fn tells_other_protocols_apart() {
        let not_http = serve(vec![b"-ERR unknown command\r\n", b"-ERR"]);
        assert_eq!(probe("localhost", not_http).health, Health::NotHttp);
        let tls = serve(vec![&[0x15, 3, 1, 0, 2, 2, 70], &[0x16, 3, 3, 0, 1]]);
        assert_eq!(probe("localhost", tls).health, Health::Tls);
        assert_eq!(CLIENT_HELLO.len(), 50);
    }
}
