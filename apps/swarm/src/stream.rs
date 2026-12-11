//! A small HTTP server on 127.0.0.1 that serves torrent files while they download.
//! The player asks for byte ranges; librqbit fetches the pieces at the read position first.

use std::io::SeekFrom;
use std::sync::Arc;

use std::str::FromStr;

use librqbit::Session;
use librqbit::api::TorrentIdOrHash;
use librqbit::dht::Id20;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::fmt;

/// The port Swarm tries first. A fixed port keeps stream links the same after a restart,
/// so the player can resume them.
const PORT: u16 = 47613;

/// A random path part, kept in the data folder. Other local users and web pages cannot guess the
/// stream links, and the links stay the same after a restart.
pub fn token(dir: &std::path::Path) -> String {
    let path = dir.join("stream-token");
    if let Ok(t) = std::fs::read_to_string(&path)
        && t.trim().len() == 32
    {
        return t.trim().to_string();
    }
    let t = random();
    let _ = std::fs::write(&path, &t);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    t
}

fn random() -> String {
    let mut b = [0u8; 16];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        let _ = std::io::Read::read_exact(&mut f, &mut b);
    }
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    b.iter().enumerate().map(|(i, x)| format!("{:02x}", x ^ (seed >> (i % 8 * 8)) as u8)).collect()
}

/// Starts the server and returns its port.
pub async fn serve(session: Arc<Session>, token: String) -> std::io::Result<u16> {
    let listener = match TcpListener::bind(("127.0.0.1", PORT)).await {
        Ok(l) => l,
        Err(_) => TcpListener::bind(("127.0.0.1", 0)).await?,
    };
    let port = listener.local_addr()?.port();
    tokio::spawn(async move {
        loop {
            let Ok((sock, _)) = listener.accept().await else { continue };
            let (s, t) = (session.clone(), token.clone());
            tokio::spawn(async move {
                let _ = conn(sock, s, &t).await;
            });
        }
    });
    Ok(port)
}

struct Request {
    head: bool,
    path: String,
    range: Option<(u64, Option<u64>)>,
}

fn parse(text: &str) -> Option<Request> {
    let mut lines = text.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let head = match first.next()? {
        "GET" => false,
        "HEAD" => true,
        _ => return None,
    };
    let path = first.next()?.to_string();
    let range = lines
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case("range"))
        .and_then(|(_, v)| {
            v.trim().strip_prefix("bytes=")?.split_once('-').map(|(a, b)| (a.to_string(), b.to_string()))
        })
        .and_then(|(a, b)| Some((a.trim().parse().ok()?, b.trim().parse().ok())));
    Some(Request { head, path, range })
}

async fn reply(sock: &mut TcpStream, status: &str) -> std::io::Result<()> {
    sock.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()).await
}

async fn conn(mut sock: TcpStream, session: Arc<Session>, token: &str) -> anyhow::Result<()> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = sock.read(&mut chunk).await?;
        if n == 0 || buf.len() > 16 * 1024 {
            return Ok(());
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let Some(req) = parse(&String::from_utf8_lossy(&buf)) else {
        return Ok(reply(&mut sock, "400 Bad Request").await?);
    };
    // /<token>/<info hash>/<file index>/<file name>
    let parts: Vec<&str> = req.path.trim_start_matches('/').splitn(4, '/').collect();
    let found = match parts.as_slice() {
        [t, hash, file, ..] if *t == token => Id20::from_str(hash).ok().zip(file.parse::<usize>().ok()),
        _ => None,
    };
    let Some((hash, file)) = found else {
        return Ok(reply(&mut sock, "404 Not Found").await?);
    };
    let Some(handle) = session.get(TorrentIdOrHash::Hash(hash)) else {
        return Ok(reply(&mut sock, "404 Not Found").await?);
    };
    let name = parts.get(3).map(|n| fmt::decode(n)).unwrap_or_default();
    let mut stream = handle.stream(file).await?;
    let len = stream.len();
    let (status, start, end) = match req.range {
        None => ("200 OK", 0, len),
        Some((start, end)) => {
            let end = end.map_or(len, |e| e.saturating_add(1));
            if start >= len || end <= start || end > len {
                let head = format!(
                    "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{len}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                sock.write_all(head.as_bytes()).await?;
                return Ok(());
            }
            ("206 Partial Content", start, end)
        }
    };
    let mut head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {}\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nConnection: close\r\n",
        fmt::mime(&name),
        end - start
    );
    if req.range.is_some() {
        head.push_str(&format!("Content-Range: bytes {start}-{}/{len}\r\n", end - 1));
    }
    head.push_str("\r\n");
    sock.write_all(head.as_bytes()).await?;
    if req.head {
        return Ok(());
    }
    stream.seek(SeekFrom::Start(start)).await?;
    let mut body = stream.take(end - start);
    tokio::io::copy(&mut body, &mut sock).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_requests() {
        let r = parse("GET /t/1/0/a.mkv HTTP/1.1\r\nHost: x\r\nRange: bytes=100-\r\n\r\n").unwrap();
        assert!(!r.head);
        assert_eq!(r.path, "/t/1/0/a.mkv");
        assert_eq!(r.range, Some((100, None)));
        let r = parse("HEAD /x HTTP/1.1\r\nrange: bytes=0-99\r\n\r\n").unwrap();
        assert!(r.head);
        assert_eq!(r.range, Some((0, Some(99))));
        assert!(parse("POST /x HTTP/1.1\r\n\r\n").is_none());
    }

    #[test]
    fn tokens_differ() {
        assert_eq!(random().len(), 32);
        assert_ne!(random(), random());
    }
}
