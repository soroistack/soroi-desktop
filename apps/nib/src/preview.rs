//! Shows a Markdown file in the browser. A small server on this computer sends the page and every change.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use pulldown_cmark::{CodeBlockKind, CowStr, Event, Options, Parser, Tag, TagEnd, html};
use serde_json::json;

use crate::buffer::BufId;
use crate::color::{BOLD, Rgb, Style, Theme};
use crate::editor::Editor;
use crate::syntax;
use crate::text::Text;

/// A version of the text on its way to the page.
struct Update {
    text: String,
    line: usize,
    name: String,
    /// The folder of the file, and the folder that files for the page may come from.
    dir: PathBuf,
    root: PathBuf,
    theme: Theme,
}

#[derive(Default)]
struct Page {
    html: String,
    line: usize,
    name: String,
    dir: PathBuf,
    root: PathBuf,
    colours: String,
    dark: bool,
    /// Goes up with every new text.
    text_version: u64,
    /// Goes up with every change, also of the line.
    version: u64,
    ended: bool,
}

type Shared = Arc<(Mutex<Page>, Condvar)>;

pub struct Preview {
    pub url: String,
    pub on: bool,
    tx: Sender<Update>,
    page: Shared,
    sent: Option<(BufId, u64, usize)>,
}

fn start() -> std::io::Result<Preview> {
    let server = TcpListener::bind(("127.0.0.1", 0))?;
    let host = server.local_addr()?.to_string();
    let mut key = [0u8; 16];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut key)?;
    let key: String = key.iter().map(|b| format!("{b:02x}")).collect();
    let url = format!("http://{host}/{key}/");
    let page = Shared::default();
    let (tx, rx) = channel();
    let (p, h) = (page.clone(), host);
    std::thread::spawn(move || {
        for c in server.incoming().flatten() {
            let (page, host, key) = (p.clone(), h.clone(), key.clone());
            std::thread::spawn(move || answer(c, &page, &host, &key));
        }
    });
    let p = page.clone();
    std::thread::spawn(move || write_pages(&rx, &p));
    Ok(Preview { url, on: true, tx, page, sent: None })
}

fn write_pages(rx: &Receiver<Update>, page: &Shared) {
    let mut last = String::new();
    while let Ok(mut u) = rx.recv() {
        // Only the newest text counts.
        while let Ok(n) = rx.try_recv() {
            u = n;
        }
        let html = (u.text != last || last.is_empty()).then(|| to_html(&u.text, &u.theme));
        last = u.text;
        let Ok(mut p) = page.0.lock() else { return };
        if let Some(h) = html {
            p.html = h;
            p.text_version += 1;
        }
        (p.line, p.name, p.dir, p.root) = (u.line, u.name, u.dir, u.root);
        p.version += 1;
        p.ended = false;
        page.1.notify_all();
    }
}

fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2)
}

fn colours(th: &Theme) -> String {
    [
        ("base", th.base),
        ("surface", th.surface),
        ("overlay", th.overlay),
        ("subtle", th.subtle),
        ("text", th.text),
        ("high", th.hl_high),
        ("link", th.foam),
        ("foam", th.foam),
        ("pine", th.pine),
        ("iris", th.iris),
        ("gold", th.gold),
        ("love", th.love),
    ]
    .iter()
    .map(|(n, c)| format!("--{n}: {}; ", hex(*c)))
    .collect()
}

fn answer(mut c: TcpStream, page: &Shared, host: &str, key: &str) {
    let _ = c.set_read_timeout(Some(Duration::from_secs(10)));
    let Ok(copy) = c.try_clone() else { return };
    let mut lines = BufReader::new(copy.take(16_000)).lines().map_while(Result::ok);
    let first = lines.next().unwrap_or_default();
    let named = lines
        .take_while(|l| !l.is_empty())
        .filter_map(|l| l.split_once(':').map(|(k, v)| (k.to_ascii_lowercase(), v.trim().to_string())))
        .find(|(k, _)| k == "host");
    let path = first.strip_prefix("GET ").and_then(|r| r.split(' ').next()).unwrap_or("");
    let path = path.split('?').next().unwrap_or("");
    // The key keeps out other programs, the host name keeps out web pages.
    let ours = named.is_some_and(|(_, v)| v == host);
    let Some(path) = path.strip_prefix(&format!("/{key}/")).filter(|_| ours) else {
        let _ = c.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return;
    };
    let _ = match path {
        "" => {
            let nonce = &key[..16];
            let policy = format!(
                "default-src 'none'; script-src 'nonce-{nonce}'; style-src 'unsafe-inline'; img-src 'self' https: data:; \
                 media-src 'self' https:; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
            );
            let html = page.0.lock().map(|p| {
                include_str!("../assets/preview.html")
                    .replace("{{nonce}}", nonce)
                    .replace("{{colours}}", &p.colours)
                    .replace("{{scheme}}", if p.dark { "dark" } else { "light" })
            });
            send(&mut c, "text/html; charset=utf-8", &policy, html.unwrap_or_default().as_bytes())
        }
        "events" => events(&mut c, page),
        path => match read_file(path, page) {
            Some((kind, bytes)) => send(&mut c, kind, "default-src 'none'; style-src 'unsafe-inline'", &bytes),
            None => c.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
        },
    };
}

fn send(c: &mut TcpStream, kind: &str, policy: &str, body: &[u8]) -> std::io::Result<()> {
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nContent-Security-Policy: {policy}\r\n\
         X-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nCache-Control: max-age=2\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    c.write_all(head.as_bytes())?;
    c.write_all(body)
}

/// Sends every change to the page until it closes.
fn events(c: &mut TcpStream, page: &Shared) -> std::io::Result<()> {
    c.write_all(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\n\r\nretry: 1000\n\n",
    )?;
    let (mut seen, mut text) = (0, 0);
    loop {
        let msg = {
            let Ok(p) = page.0.lock() else { return Ok(()) };
            let wait = page.1.wait_timeout_while(p, Duration::from_secs(15), |p| p.version == seen);
            let Ok((p, _)) = wait else { return Ok(()) };
            if p.version == seen {
                // A comment line, to notice a closed page.
                ":\n\n".to_string()
            } else {
                let mut m = json!({ "line": p.line, "name": p.name });
                if p.ended {
                    m = json!({ "end": true });
                } else if p.text_version != text {
                    m["html"] = p.html.clone().into();
                    text = p.text_version;
                }
                seen = p.version;
                format!("data: {m}\n\n")
            }
        };
        c.write_all(msg.as_bytes())?;
    }
}

/// Reads a picture or a video of the project. Nothing else leaves through the server.
fn read_file(path: &str, page: &Shared) -> Option<(&'static str, Vec<u8>)> {
    let (dir, root) = page.0.lock().map(|p| (p.dir.clone(), p.root.clone())).ok()?;
    let path = percent(path)?;
    let full = match path.strip_prefix(ROOT) {
        Some(p) => root.join(p),
        None => dir.join(path.replace(UP, "../")),
    };
    let full = full.canonicalize().ok()?;
    if !full.starts_with(root.canonicalize().ok()?) {
        return None;
    }
    let kind = match full.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        _ => return None,
    };
    Some((kind, std::fs::read(full).ok()?))
}

fn percent(s: &str) -> Option<String> {
    let mut out = Vec::new();
    let mut b = s.bytes();
    while let Some(c) = b.next() {
        out.push(match c {
            b'%' => (char::from(b.next()?).to_digit(16)? * 16 + char::from(b.next()?).to_digit(16)?) as u8,
            c => c,
        });
    }
    String::from_utf8(out).ok()
}

/// A browser drops `../` and a first `/` from an address, so pictures carry these instead.
const UP: &str = "~up/";
const ROOT: &str = "~root/";

fn local(url: CowStr) -> CowStr {
    if url.contains(':') || url.starts_with("//") {
        return url;
    }
    match url.strip_prefix('/') {
        Some(u) => format!("{ROOT}{u}").into(),
        None => url.replace("../", UP).into(),
    }
}

/// The HTML of a Markdown text. Empty `i` elements before the blocks hold their lines.
fn to_html(text: &str, th: &Theme) -> String {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_HEADING_ATTRIBUTES
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
        | Options::ENABLE_GFM;
    let events: Vec<_> = Parser::new_ext(text, options).into_offset_iter().collect();
    let mut out: Vec<Event> = Vec::with_capacity(events.len() + events.len() / 4);
    let mut names: std::collections::HashMap<String, usize> = Default::default();
    let (mut line, mut at) = (0, 0);
    let mut code: Option<(String, String)> = None;
    for (i, (e, range)) in events.iter().enumerate() {
        if range.start > at {
            line += text[at..range.start].matches('\n').count();
            at = range.start;
        }
        let mark = || Event::Html(format!("<i data-line=\"{line}\"></i>").into());
        match e {
            Event::Start(Tag::CodeBlock(kind)) => {
                let lang = match kind {
                    CodeBlockKind::Fenced(l) => l.split([' ', ',', '{']).next().unwrap_or("").to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                code = Some((lang, String::new()));
                out.push(mark());
            }
            Event::Text(t) if code.is_some() => {
                if let Some((_, s)) = &mut code {
                    s.push_str(t);
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some((lang, s)) = code.take() {
                    out.push(Event::Html(format!("<pre><code>{}</code></pre>\n", paint(&lang, &s, th)).into()));
                }
            }
            Event::Start(Tag::Heading { level, id, classes, attrs }) => {
                let id = id.clone().unwrap_or_else(|| {
                    let words = events[i + 1..].iter().map_while(|(e, _)| match e {
                        Event::End(TagEnd::Heading(_)) => None,
                        Event::Text(t) | Event::Code(t) => Some(t.to_string()),
                        _ => Some(String::new()),
                    });
                    let name: String = words
                        .collect::<String>()
                        .to_lowercase()
                        .chars()
                        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
                        .map(|c| if c == ' ' { '-' } else { c })
                        .collect();
                    let n = names.entry(name.clone()).and_modify(|n| *n += 1).or_insert(0);
                    if *n == 0 { name.into() } else { format!("{name}-{n}").into() }
                });
                let (level, classes, attrs) = (*level, classes.clone(), attrs.clone());
                out.push(mark());
                out.push(Event::Start(Tag::Heading { level, id: Some(id), classes, attrs }));
            }
            Event::Start(Tag::Image { link_type, dest_url, title, id }) => {
                let (dest_url, title, id) = (local(dest_url.clone()), title.clone(), id.clone());
                out.push(Event::Start(Tag::Image { link_type: *link_type, dest_url, title, id }));
            }
            Event::Start(Tag::Item) => out.extend([e.clone(), mark()]),
            Event::Start(Tag::Paragraph | Tag::Table(_)) | Event::Rule => out.extend([mark(), e.clone()]),
            e => out.push(e.clone()),
        }
    }
    let mut s = String::new();
    html::push_html(&mut s, out.into_iter());
    s
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Code with the colours of the editor.
fn paint(lang: &str, code: &str, th: &Theme) -> String {
    let text = Text::new(code);
    let kind = syntax::by_name(lang);
    syntax::needed(kind).into_iter().for_each(|l| drop(syntax::load(l)));
    let rows = syntax::Syntax::new(kind, &text).map(|mut s| s.rows(&text, 0, 0..text.len()));
    let mut out = String::new();
    for (i, l) in text.lines.iter().enumerate() {
        let mut styles = vec![Style::default(); l.len()];
        for (r, name) in rows.iter().filter_map(|r| r.get(i)).flatten() {
            if let Some(st) = th.capture(name) {
                styles[r.clone()].iter_mut().for_each(|x| *x = x.under(st));
            }
        }
        let mut from = 0;
        while from < l.len() {
            let st = styles[from];
            let to = (from..l.len()).find(|x| styles[*x] != st).unwrap_or(l.len());
            let s = escape(&l[from..to]);
            match st.fg {
                Some(c) => {
                    let bold = if st.attrs & BOLD > 0 { ";font-weight:600" } else { "" };
                    out += &format!("<span style=\"color:{}{bold}\">{s}</span>", hex(c));
                }
                None => out += &s,
            }
            from = to;
        }
        out.push('\n');
    }
    out.truncate(out.trim_end().len());
    out
}

impl Editor {
    pub fn open_preview(&mut self) {
        if self.buf().kind.name != "markdown" {
            return self.say("This is not a Markdown file");
        }
        let started = match self.preview.take() {
            Some(p) => Ok(p),
            None => start(),
        };
        match started {
            Ok(mut p) => {
                (p.on, p.sent) = (true, None);
                let url = p.url.clone();
                if let Ok(mut page) = p.page.0.lock() {
                    (page.colours, page.dark) = (colours(&self.theme), self.theme.base.0 < 128);
                }
                self.preview = Some(p);
                self.settle_preview();
                crate::normal::open_outside(&url);
                self.say(format!("Preview: {url}"));
            }
            Err(e) => self.error(format!("The preview did not start: {e}")),
        }
    }

    pub fn stop_preview(&mut self) {
        let Some(p) = self.preview.as_mut().filter(|p| p.on) else { return };
        p.on = false;
        if let Ok(mut page) = p.page.0.lock() {
            page.ended = true;
            page.version += 1;
            p.page.1.notify_all();
        }
    }

    pub fn toggle_preview(&mut self) {
        if self.preview.as_ref().is_some_and(|p| p.on) { self.stop_preview() } else { self.open_preview() }
    }

    /// Sends the text and the line of the Markdown file in this window, when they changed.
    pub fn settle_preview(&mut self) {
        let b = self.buf();
        let now = (b.id, b.version, self.cur().line);
        let Some(p) = self.preview.as_ref().filter(|p| p.on && p.sent != Some(now)) else { return };
        if b.kind.name != "markdown" || !b.is_file() {
            return;
        }
        let dir = b.path.as_deref().and_then(Path::parent).unwrap_or(&self.cwd).to_path_buf();
        let root = self.repo.as_ref().map(|r| r.root.clone()).filter(|r| dir.starts_with(r));
        let update = Update {
            text: b.text.lines.join("\n") + "\n",
            line: now.2,
            name: b.name(),
            root: root.unwrap_or_else(|| dir.clone()),
            dir,
            theme: self.theme,
        };
        let _ = p.tx.send(update);
        if let Some(p) = &mut self.preview {
            p.sent = Some(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(url: &str, path: &str, host: &str) -> String {
        let rest = url.strip_prefix("http://").unwrap();
        let (own, key) = rest.split_once('/').unwrap();
        let mut c = TcpStream::connect(own).unwrap();
        let host = if host.is_empty() { own } else { host };
        write!(c, "GET /{key}{path} HTTP/1.1\r\nHost: {host}\r\n\r\n").unwrap();
        let mut b = Vec::new();
        c.read_to_end(&mut b).unwrap();
        String::from_utf8_lossy(&b).into_owned()
    }

    #[test]
    fn markdown_turns_into_html_with_lines() {
        let s = to_html(
            "# A b\n\ntext <x>\n\n```rust\nlet a = \"<\";\n```\n\n![p](../a.png)\n",
            &crate::color::Theme::of(soroi_desktop_theme::Palette::RosePine),
        );
        assert!(s.contains("<i data-line=\"0\"></i>\n<h1 id=\"a-b\">A b</h1>"), "{s}");
        assert!(s.contains("<i data-line=\"4\"></i><pre><code><span style=\"color:#5694a9\">let</span>"), "{s}");
        assert!(s.contains("&lt;\"") && s.contains("src=\"~up/a.png\""), "{s}");
    }

    #[test]
    fn the_server_gives_out_only_pictures_of_the_project() {
        let dir = std::env::temp_dir().join(format!("nib-preview-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("docs")).unwrap();
        std::fs::write(dir.join("a.png"), "picture").unwrap();
        std::fs::write(dir.join("key.txt"), "secret").unwrap();
        let p = start().unwrap();
        {
            let mut page = p.page.0.lock().unwrap();
            (page.dir, page.root) = (dir.join("docs"), dir.clone());
        }
        assert!(get(&p.url, "~up/a.png", "").ends_with("picture"));
        assert!(get(&p.url, "~root/a.png", "").ends_with("picture"));
        assert!(get(&p.url, "", "").contains("<main>"));
        for (path, host) in [("~up/key.txt", ""), ("~up/~up/~up/etc/hostname", ""), ("~up/a.png", "evil.test")] {
            assert!(get(&p.url, path, host).starts_with("HTTP/1.1 404"), "{path} {host}");
        }
        let other = p.url.trim_end_matches('/').rsplit_once('/').unwrap().0.to_string() + "/x/";
        assert!(get(&other, "", "").starts_with("HTTP/1.1 404"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
