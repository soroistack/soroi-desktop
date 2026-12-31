//! Test pages with ads, trackers and cookie banners, served from this computer.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};

const PORT: u16 = 47615;

const STYLE: &str = include_str!("style.css");
/// Every ad and tracker file answers with this. When a page shows it as loaded, blocking did not work.
const AD_SCRIPT: &str = "window.adsLoaded = (window.adsLoaded || 0) + 1;";

/// Files blocked on each of the last days, with today at the end.
pub const BLOCKED: [u32; 30] = [
    212, 347, 96, 58, 431, 388, 502, 274, 319, 141, 73, 466, 529, 611, 402, 357, 188, 104, 548, 493, 672, 581, 436, 0,
    61, 97, 324, 417, 286, 143,
];

/// Serves the test pages and gives their addresses.
pub fn start() -> Vec<String> {
    let listener = TcpListener::bind(("127.0.0.1", PORT)).or_else(|_| TcpListener::bind(("127.0.0.1", 0)));
    let site = match listener.and_then(|l| Ok((l.local_addr()?, l))) {
        Ok((address, listener)) => {
            std::thread::spawn(move || {
                for stream in listener.incoming().flatten() {
                    std::thread::spawn(move || drop(serve(stream)));
                }
            });
            format!("http://{address}")
        }
        Err(e) => {
            eprintln!("rove: the test pages did not start: {e}");
            return Vec::new();
        }
    };
    println!("Test pages: {site}");
    ["", "essential", "no-choice", "account"].map(|path| format!("{site}/{path}")).into()
}

fn serve(stream: TcpStream) -> std::io::Result<()> {
    let mut reader = BufReader::new(&stream);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut cookies = String::new();
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header)? <= 2 {
            break;
        }
        if let Some((name, value)) = header.split_once(':')
            && name.eq_ignore_ascii_case("cookie")
        {
            cookies = value.trim().to_string();
        }
    }
    let target = line.split(' ').nth(1).unwrap_or("/");
    println!("{} [{}]", target, if cookies.is_empty() { "no cookies" } else { &cookies });
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let shown = if cookies.is_empty() { "none".into() } else { escape(&cookies) };
    let page = |html: &str| ("text/html; charset=utf-8", html.replace("COOKIES", &shown));
    let (kind, body) = match path {
        "/" => page(include_str!("front.html")),
        "/essential" => page(include_str!("essential.html")),
        "/no-choice" => page(include_str!("no-choice.html")),
        "/account" => page(include_str!("account.html")),
        "/welcome" => {
            let name = query.split('&').find_map(|p| p.strip_prefix("user=")).unwrap_or("nobody");
            page(&include_str!("welcome.html").replace("USER", &escape(name)))
        }
        "/style.css" => ("text/css", STYLE.to_string()),
        "/ads/banners/tall.svg" => ("image/svg+xml", "<svg xmlns='http://www.w3.org/2000/svg' width='300' height='90'><rect width='300' height='90' fill='#eb6f92'/></svg>".into()),
        "/ads.bundle.js" | "/analytics-event.js" | "/ads/acctid=77" => ("text/javascript", AD_SCRIPT.to_string()),
        _ => return write!(&stream, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
    };
    let cookie = if path == "/welcome" { "Set-Cookie: session=demo; Max-Age=86400; HttpOnly\r\n" } else { "" };
    let length = body.len();
    write!(
        &stream,
        "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\n{cookie}Cache-Control: no-store\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}"
    )
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;")
}
