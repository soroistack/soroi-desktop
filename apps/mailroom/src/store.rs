//! Caught mail on disk: `<id>.eml` holds the message as sent, `<id>.json` the envelope and the read flag.
//! The window, the SMTP server and the HTTP API each open the folder on their own and share nothing else,
//! so a `--serve` process and a window can run at the same time.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::SystemTime;

use mail_parser::{Address, AddressList, MessageParser, PartKind};
use serde_json::{Value, json};

use crate::format;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Addr {
    pub name: String,
    pub address: String,
}

impl Addr {
    /// The name, or the address when there is no name.
    pub fn label(&self) -> &str {
        if self.name.is_empty() { &self.address } else { &self.name }
    }

    pub fn full(&self) -> String {
        if self.name.is_empty() { self.address.clone() } else { format!("{} <{}>", self.name, self.address) }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    pub id: String,
    /// When Mailroom got it, in ms since 1970.
    pub received: i64,
    pub message_id: String,
    pub from: Addr,
    pub to: Vec<Addr>,
    pub cc: Vec<Addr>,
    /// Envelope recipients that are not in To or Cc.
    pub bcc: Vec<Addr>,
    pub reply_to: Vec<Addr>,
    pub subject: String,
    pub snippet: String,
    pub size: u64,
    pub attachments: usize,
    pub read: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub id: usize,
    pub name: String,
    pub ctype: String,
    pub cid: String,
    pub size: usize,
    /// Shown inside the HTML (an image with a Content-ID), not a file to save.
    pub inline: bool,
}

#[derive(Clone, Debug)]
pub struct Mail {
    pub summary: Summary,
    pub raw: Vec<u8>,
    pub headers: Vec<(String, String)>,
    pub date: Option<i64>,
    pub return_path: String,
    pub text: String,
    pub html: Option<String>,
    pub parts: Vec<Part>,
}

impl Mail {
    /// Text to read: the text part, else the HTML part turned into text.
    pub fn readable(&self) -> String {
        if !self.text.trim().is_empty() {
            return self.text.clone();
        }
        self.html.as_deref().map(mail_parser::html_to_text).unwrap_or_default()
    }

    pub fn files(&self) -> impl Iterator<Item = &Part> {
        self.parts.iter().filter(|p| !p.inline)
    }

    /// The decoded bytes of one part.
    pub fn part_bytes(&self, id: usize) -> Option<Vec<u8>> {
        let m = MessageParser::new().parse(&self.raw)?;
        let p = m.parts().nth(id)?;
        Some(p.decoded().into_owned())
    }

    /// The HTML with `cid:` images made into data URLs, so it shows from a file without a server.
    pub fn html_page(&self) -> Option<String> {
        let mut html = self.html.clone()?;
        let m = MessageParser::new().parse(&self.raw)?;
        for p in self.parts.iter().filter(|p| !p.cid.is_empty()) {
            let needle = format!("cid:{}", p.cid);
            if !html.contains(&needle) {
                continue;
            }
            let Some(part) = m.parts().nth(p.id) else { continue };
            let url = format!("data:{};base64,{}", p.ctype, base64(&part.decoded()));
            html = html.replace(&needle, &url);
        }
        Some(html)
    }
}

pub struct Store {
    dir: PathBuf,
    /// Parsed summaries by id, with the sidecar's change time they were read at.
    cache: HashMap<String, (SystemTime, Summary)>,
}

static SEQ: AtomicU32 = AtomicU32::new(0);

/// Sortable by time: hex ms, a counter, and the process id so two Mailrooms never clash.
fn new_id(ms: i64) -> String {
    let n = SEQ.fetch_add(1, Ordering::Relaxed) & 0xffff;
    format!("{:011x}{n:04x}{:04x}", ms.max(0), std::process::id() & 0xffff)
}

/// The ids are file names, so only these characters pass.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

pub fn default_dir() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("mailroom").join("mail")
}

impl Store {
    pub fn open(dir: PathBuf) -> Store {
        let _ = fs::create_dir_all(&dir);
        Store { dir, cache: HashMap::new() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn eml(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.eml"))
    }

    fn meta(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.json"))
    }

    /// Changes when a mail comes, goes or changes its read flag. Writes go through a rename, so the
    /// folder's change time moves on every one.
    pub fn stamp(&self) -> Option<SystemTime> {
        fs::metadata(&self.dir).and_then(|m| m.modified()).ok()
    }

    /// Saves one mail and drops the oldest ones above `keep` (0 keeps all).
    pub fn save(&self, raw: &[u8], from: &str, to: &[String], keep: usize) -> std::io::Result<String> {
        self.save_at(raw, from, to, keep, format::now_ms(), false)
    }

    pub fn save_at(
        &self,
        raw: &[u8],
        from: &str,
        to: &[String],
        keep: usize,
        received: i64,
        read: bool,
    ) -> std::io::Result<String> {
        fs::create_dir_all(&self.dir)?;
        let id = new_id(received);
        write_atomic(&self.eml(&id), raw)?;
        let meta = json!({ "from": from, "to": to, "received": received, "read": read });
        write_atomic(&self.meta(&id), meta.to_string().as_bytes())?;
        if keep > 0 {
            let mut ids = self.ids();
            if ids.len() > keep {
                ids.sort();
                for old in &ids[..ids.len() - keep] {
                    self.remove(old);
                }
            }
        }
        Ok(id)
    }

    fn ids(&self) -> Vec<String> {
        let Ok(rd) = fs::read_dir(&self.dir) else { return Vec::new() };
        rd.filter_map(|e| {
            let name = e.ok()?.file_name().into_string().ok()?;
            let id = name.strip_suffix(".json")?;
            valid_id(id).then(|| id.to_string())
        })
        .collect()
    }

    /// Every mail, newest first.
    pub fn list(&mut self) -> Vec<Summary> {
        let ids = self.ids();
        self.cache.retain(|k, _| ids.contains(k));
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            let Ok(changed) = fs::metadata(self.meta(&id)).and_then(|m| m.modified()) else { continue };
            if let Some((at, s)) = self.cache.get(&id)
                && *at == changed
            {
                out.push(s.clone());
                continue;
            }
            if let Some(m) = self.load(&id) {
                self.cache.insert(id, (changed, m.summary.clone()));
                out.push(m.summary);
            }
        }
        out.sort_by(|a, b| (b.received, &b.id).cmp(&(a.received, &a.id)));
        out
    }

    pub fn load(&self, id: &str) -> Option<Mail> {
        if !valid_id(id) {
            return None;
        }
        let raw = fs::read(self.eml(id)).ok()?;
        let meta: Value = serde_json::from_slice(&fs::read(self.meta(id)).ok()?).ok()?;
        Some(parse(id, raw, &meta))
    }

    pub fn set_read(&self, id: &str, read: bool) -> bool {
        if !valid_id(id) {
            return false;
        }
        let path = self.meta(id);
        let Some(mut meta) = fs::read(&path).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else {
            return false;
        };
        if meta["read"].as_bool() == Some(read) {
            return true;
        }
        meta["read"] = Value::Bool(read);
        write_atomic(&path, meta.to_string().as_bytes()).is_ok()
    }

    pub fn remove(&self, id: &str) -> bool {
        if !valid_id(id) {
            return false;
        }
        // The sidecar goes first, so a half-deleted mail is never listed.
        let ok = fs::remove_file(self.meta(id)).is_ok();
        let _ = fs::remove_file(self.eml(id));
        ok
    }

    pub fn remove_all(&self) -> usize {
        self.ids().iter().filter(|id| self.remove(id)).count()
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)
}

fn addrs(list: Option<AddressList<'_>>) -> Vec<Addr> {
    let Some(list) = list else { return Vec::new() };
    list.iter()
        .flat_map(|a| match a {
            Address::Mailbox(m) => vec![m],
            Address::Group(g) => g.mailboxes().collect(),
        })
        .map(|m| Addr {
            name: m.name().unwrap_or_default().trim().to_string(),
            address: m.address().unwrap_or_default().trim().to_string(),
        })
        .collect()
}

fn bare(a: &str) -> Addr {
    Addr { name: String::new(), address: a.trim().trim_start_matches('<').trim_end_matches('>').to_string() }
}

fn parse(id: &str, raw: Vec<u8>, meta: &Value) -> Mail {
    let env_from = meta["from"].as_str().unwrap_or_default();
    let env_to: Vec<&str> =
        meta["to"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    let head_end = find(&raw, b"\r\n\r\n").or_else(|| find(&raw, b"\n\n")).unwrap_or(raw.len());
    let head = String::from_utf8_lossy(&raw[..head_end]).into_owned();
    let mut s = Summary {
        id: id.to_string(),
        received: meta["received"].as_i64().unwrap_or(0),
        read: meta["read"].as_bool().unwrap_or(false),
        size: raw.len() as u64,
        ..Default::default()
    };
    let mut mail = Mail {
        summary: Summary::default(),
        headers: unfold(&head),
        date: None,
        return_path: env_from.to_string(),
        text: String::new(),
        html: None,
        parts: Vec::new(),
        raw: Vec::new(),
    };
    if let Some(m) = MessageParser::new().parse(&raw) {
        s.subject = m.subject().unwrap_or_default().trim().to_string();
        s.message_id = m.message_id().unwrap_or_default().to_string();
        s.from = addrs(m.from()).into_iter().next().unwrap_or_default();
        s.to = addrs(m.to());
        s.cc = addrs(m.cc());
        s.reply_to = addrs(m.reply_to());
        mail.date = m.date().filter(|d| d.is_valid()).map(|d| d.to_timestamp() * 1000);
        mail.text = m.text_bodies().collect::<Vec<_>>().join("\n");
        mail.html = m.html_body().next().and_then(|p| match p.kind() {
            PartKind::Html => m.body_html(0).map(|h| h.into_owned()),
            _ => None,
        });
        s.snippet = snippet(&mail);
        let html = mail.html.clone().unwrap_or_default();
        for (i, p) in m.parts().enumerate() {
            if p.is_multipart() || p.in_text_body() || p.in_html_body() {
                continue;
            }
            let ct = p.content_type();
            let ctype = ct.map_or("application/octet-stream".into(), |c| match c.subtype() {
                Some(sub) => format!("{}/{}", c.ctype(), sub).to_lowercase(),
                None => c.ctype().to_lowercase(),
            });
            let cid = p.content_id().unwrap_or_default().trim_matches(['<', '>']).to_string();
            let inline = !cid.is_empty() && html.contains(&format!("cid:{cid}"));
            let name = p
                .attachment_name()
                .map(str::to_string)
                .unwrap_or_else(|| if cid.is_empty() { format!("part-{i}") } else { cid.clone() });
            mail.parts.push(Part { id: i, name, ctype, cid, size: p.decoded_len(), inline });
        }
    }
    if s.from.address.is_empty() && !env_from.is_empty() {
        s.from = bare(env_from);
    }
    if s.to.is_empty() && s.cc.is_empty() {
        s.to = env_to.iter().map(|a| bare(a)).collect();
    } else {
        let listed = |a: &str| s.to.iter().chain(&s.cc).any(|x| x.address.eq_ignore_ascii_case(a));
        s.bcc = env_to.iter().filter(|a| !listed(a)).map(|a| bare(a)).collect();
    }
    s.attachments = mail.parts.iter().filter(|p| !p.inline).count();
    mail.summary = s;
    mail.raw = raw;
    mail
}

/// Header lines with folded lines joined, in order.
fn unfold(head: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in head.lines() {
        if line.starts_with([' ', '\t']) {
            if let Some(last) = out.last_mut() {
                last.1.push(' ');
                last.1.push_str(line.trim());
            }
        } else if let Some((k, v)) = line.split_once(':') {
            out.push((k.trim().to_string(), decode_words(v.trim())));
        }
    }
    out
}

/// Encoded words (`=?utf-8?B?...?=`) in a header value, decoded through the parser.
fn decode_words(v: &str) -> String {
    if !v.contains("=?") {
        return v.to_string();
    }
    let raw = format!("Subject: {v}\r\n\r\n");
    MessageParser::new().parse(raw.as_bytes()).and_then(|m| m.subject().map(str::to_string)).unwrap_or(v.into())
}

/// True when a text part holds an HTML page. Some apps send their HTML template as the text part.
pub fn looks_like_html(s: &str) -> bool {
    let head: String = s.trim_start().chars().take(14).collect::<String>().to_ascii_lowercase();
    head.starts_with("<!doctype html") || head.starts_with("<html")
}

/// The first words of the mail for the list. It reads the HTML part when the text part is HTML.
fn snippet(m: &Mail) -> String {
    let text = if looks_like_html(&m.text) || m.text.trim().is_empty() {
        m.html.as_deref().map(mail_parser::html_to_text).unwrap_or_else(|| m.text.clone())
    } else {
        m.text.clone()
    };
    squash(&text).chars().take(240).collect()
}

fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

pub fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// A search like Mailpit's: words must all match. `from:`, `to:`, `subject:` look in one field,
/// `is:read` / `is:unread` / `has:attachment` filter, and a leading `-` negates a word.
pub fn matches(s: &Summary, query: &str) -> bool {
    query.split_whitespace().all(|w| {
        let (neg, w) = match w.strip_prefix('-') {
            Some(r) if !r.is_empty() => (true, r),
            _ => (false, w),
        };
        let w = w.to_lowercase();
        let has = |hay: &str| hay.to_lowercase().contains(w.split_once(':').map_or(w.as_str(), |(_, v)| v));
        let people = |l: &[Addr]| l.iter().any(|a| has(&a.full()));
        let hit = match w.split_once(':') {
            Some(("from", _)) => has(&s.from.full()),
            Some(("to", _)) => people(&s.to) || people(&s.cc) || people(&s.bcc),
            Some(("subject", _)) => has(&s.subject),
            Some(("is", "read")) => s.read,
            Some(("is", "unread")) => !s.read,
            Some(("has", "attachment" | "attachments")) => s.attachments > 0,
            _ => {
                has(&s.subject)
                    || has(&s.snippet)
                    || has(&s.from.full())
                    || people(&s.to)
                    || people(&s.cc)
                    || people(&s.bcc)
            }
        };
        hit != neg
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIL: &str = "From: Shop <shop@example.test>\r\nTo: Ann <ann@example.test>\r\nSubject: =?utf-8?Q?Tellimus_n=C3=B5ustatud?=\r\nMessage-ID: <abc@example.test>\r\nContent-Type: multipart/related; boundary=\"b\"\r\n\r\n--b\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Hi <img src=\"cid:logo\"></p>\r\n--b\r\nContent-Type: image/png\r\nContent-ID: <logo>\r\nContent-Transfer-Encoding: base64\r\n\r\niVBORw0KGgo=\r\n--b\r\nContent-Type: application/pdf; name=\"bill.pdf\"\r\nContent-Disposition: attachment; filename=\"bill.pdf\"\r\n\r\n%PDF\r\n--b--\r\n";

    fn temp() -> Store {
        let dir = std::env::temp_dir().join(format!("mailroom-test-{}-{}", std::process::id(), new_id(0)));
        Store::open(dir)
    }

    #[test]
    fn saves_parses_and_lists() {
        let mut st = temp();
        let to = vec!["ann@example.test".to_string(), "boss@example.test".to_string()];
        let id = st.save(MAIL.as_bytes(), "bounce@example.test", &to, 0).unwrap();
        let list = st.list();
        assert_eq!(list.len(), 1);
        let s = &list[0];
        assert_eq!(s.id, id);
        assert_eq!(s.subject, "Tellimus nõustatud");
        assert_eq!(s.from.full(), "Shop <shop@example.test>");
        assert_eq!(s.bcc, vec![bare("boss@example.test")]);
        assert_eq!(s.attachments, 1);
        assert!(!s.read);
        let m = st.load(&id).unwrap();
        assert!(m.html.as_deref().unwrap().contains("cid:logo"));
        assert!(m.html_page().unwrap().contains("data:image/png;base64,iVBORw0KGgo="));
        assert_eq!(m.files().next().unwrap().name, "bill.pdf");
        assert!(m.headers.iter().any(|(k, v)| k == "Subject" && v == "Tellimus nõustatud"));
        assert!(st.set_read(&id, true));
        assert!(st.list()[0].read);
        assert_eq!(st.remove_all(), 1);
        assert!(st.list().is_empty());
        let _ = fs::remove_dir_all(st.dir());
    }

    #[test]
    fn snippet_skips_html_in_the_text_part() {
        let page = "<!DOCTYPE html><html><head><style>p{color:red}</style></head><body><p>Your return is in</p></body></html>";
        let raw = format!(
            "Subject: x\r\nContent-Type: multipart/alternative; boundary=\"a\"\r\n\r\n--a\r\nContent-Type: text/plain\r\n\r\n{page}\r\n--a\r\nContent-Type: text/html\r\n\r\n{page}\r\n--a--\r\n"
        );
        let m = parse("x", raw.into_bytes(), &Value::Null);
        assert!(looks_like_html(&m.text));
        assert_eq!(m.summary.snippet, "Your return is in");
    }

    #[test]
    fn keeps_the_newest() {
        let mut st = temp();
        for i in 0..5 {
            let raw = format!("Subject: n{i}\r\n\r\nbody\r\n");
            st.save(raw.as_bytes(), "a@b.c", &["x@y.z".into()], 3).unwrap();
        }
        let subjects: Vec<String> = st.list().into_iter().map(|s| s.subject).collect();
        assert_eq!(subjects, ["n4", "n3", "n2"]);
        let _ = fs::remove_dir_all(st.dir());
    }

    #[test]
    fn search_words() {
        let s = Summary {
            subject: "Reset your password".into(),
            from: Addr { name: "App".into(), address: "no-reply@app.test".into() },
            to: vec![bare("ann@x.test")],
            attachments: 0,
            ..Default::default()
        };
        assert!(matches(&s, "reset"));
        assert!(matches(&s, "to:ann from:app is:unread"));
        assert!(!matches(&s, "has:attachment"));
        assert!(!matches(&s, "-password"));
        assert!(!matches(&s, "subject:ann"));
    }

    #[test]
    fn base64_pads() {
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
    }
}
