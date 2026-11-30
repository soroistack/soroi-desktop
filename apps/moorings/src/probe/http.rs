use std::borrow::Cow;

#[derive(Clone, Debug)]
pub struct Response {
    pub status: u16,
    pub reason: String,
    headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    pub fn text(&self) -> Cow<'_, str> {
        String::from_utf8_lossy(&self.body)
    }
}

fn head_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

/// Parses what arrived so far. `None` if it is not HTTP.
pub fn parse(buf: &[u8]) -> Option<Response> {
    if !buf.starts_with(b"HTTP/") {
        return None;
    }
    let end = head_end(buf).unwrap_or(buf.len());
    let head = String::from_utf8_lossy(&buf[..end]);
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.splitn(3, ' ');
    let status = first.nth(1)?.parse().ok()?;
    let reason = first.next().unwrap_or_default().to_string();
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    let raw = buf.get(end + 4..).unwrap_or_default();
    let mut r = Response { status, reason, headers, body: Vec::new() };
    r.body = if chunked(&r) { dechunk(raw) } else { raw.to_vec() };
    Some(r)
}

fn chunked(r: &Response) -> bool {
    r.header("transfer-encoding").is_some_and(|v| v.contains("chunked"))
}

/// True once the whole body arrived, for servers that keep the connection open.
pub fn complete(buf: &[u8]) -> bool {
    let Some(end) = head_end(buf) else { return false };
    let Some(r) = parse(&buf[..end + 4]) else { return true };
    if chunked(&r) {
        return buf.ends_with(b"\r\n0\r\n\r\n");
    }
    match r.header("content-length").and_then(|v| v.parse::<usize>().ok()) {
        Some(n) => buf.len() >= end + 4 + n,
        None => matches!(r.status, 204 | 304),
    }
}

/// Keeps the chunks that arrived whole, and the part of the last one.
fn dechunk(mut b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(nl) = b.windows(2).position(|w| w == b"\r\n") {
        let size = std::str::from_utf8(&b[..nl]).ok().and_then(|s| {
            let hex = s.split(';').next().unwrap_or_default().trim();
            usize::from_str_radix(hex, 16).ok()
        });
        let Some(n) = size.filter(|n| *n > 0) else { break };
        let data = &b[nl + 2..];
        out.extend_from_slice(&data[..n.min(data.len())]);
        b = data.get(n.saturating_add(2)..).unwrap_or_default();
    }
    out
}

/// ASCII case-insensitive find. Lowercasing ASCII keeps every byte offset.
fn find(text: &str, what: &str, from: usize) -> Option<usize> {
    text.get(from..)?.to_ascii_lowercase().find(what).map(|i| i + from)
}

pub fn title(html: &str) -> String {
    let Some(a) = find(html, "<title", 0) else { return String::new() };
    let Some(start) = html[a..].find('>').map(|i| a + i + 1) else { return String::new() };
    let Some(end) = find(html, "</title", start) else { return String::new() };
    let one_line = entities(&html[start..end]).split_whitespace().collect::<Vec<_>>().join(" ");
    one_line.chars().take(160).collect()
}

fn entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        let end = rest.find(';').filter(|e| *e <= 8);
        let ch = end.and_then(|e| match &rest[..e] {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            "ndash" => Some('\u{2013}'),
            "mdash" => Some('\u{2014}'),
            "middot" => Some('\u{b7}'),
            n if n.starts_with("#x") || n.starts_with("#X") => {
                u32::from_str_radix(n.get(2..)?, 16).ok().and_then(char::from_u32)
            }
            n => n.strip_prefix('#')?.parse().ok().and_then(char::from_u32),
        });
        match (ch, end) {
            (Some(c), Some(e)) => {
                out.push(c);
                rest = &rest[e + 1..];
            }
            _ => out.push('&'),
        }
    }
    out.push_str(rest);
    out
}

/// The href of the best `<link rel="icon">`. A PNG or SVG wins over other kinds.
pub fn icon_link(html: &str) -> Option<String> {
    let mut best: Option<String> = None;
    let mut at = 0;
    while let Some(i) = find(html, "<link", at) {
        let end = html[i..].find('>').map_or(html.len(), |e| i + e);
        let tag = &html[i..end];
        at = end.max(i + 5);
        let rel = attr(tag, "rel").unwrap_or_default().to_ascii_lowercase();
        if !rel.split_whitespace().any(|r| r == "icon") {
            continue;
        }
        let Some(href) = attr(tag, "href").filter(|h| !h.starts_with("data:")) else { continue };
        let path = href.split(['?', '#']).next().unwrap_or_default().to_string();
        let good = path.ends_with(".png") || path.ends_with(".svg");
        if best.is_none() || good {
            best = Some(entities(&href));
        }
        if good {
            break;
        }
    }
    best
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let mut at = 0;
    while let Some(i) = find(tag, name, at) {
        at = i + name.len();
        let boundary = tag[..i].ends_with(|c: char| c.is_whitespace() || c == '"' || c == '\'');
        let Some(v) = tag[at..].trim_start().strip_prefix('=').filter(|_| boundary) else { continue };
        let v = v.trim_start();
        return Some(match v.chars().next()? {
            q @ ('"' | '\'') => v[1..].split(q).next()?.to_string(),
            _ => v.split(|c: char| c.is_whitespace() || c == '>').next()?.trim_end_matches('/').to_string(),
        });
    }
    None
}

/// The host and path of a plain HTTP link, if it stays on this port.
pub fn same_port(href: &str, host: &str, port: u16) -> Option<(String, String)> {
    let href = href.split('#').next()?.trim();
    if href.is_empty() || href.contains(char::is_whitespace) {
        return None;
    }
    let rest = href.strip_prefix("http://").or_else(|| href.strip_prefix("//"));
    if let Some(rest) = rest {
        let (auth, path) = rest.split_once('/').unwrap_or((rest, ""));
        let (h, p) = auth.rsplit_once(':').unwrap_or((auth, "80"));
        return (p.parse() == Ok(port) && !h.is_empty()).then(|| (h.to_string(), format!("/{path}")));
    }
    if href.split('/').next()?.contains(':') {
        return None;
    }
    let path = if href.starts_with('/') { href.into() } else { format!("/{}", href.trim_start_matches("./")) };
    Some((host.to_string(), path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunked_bodies() {
        let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6;x=1\r\n world\r\n0\r\n\r\n";
        assert_eq!(parse(raw).unwrap().text(), "hello world");
        assert!(complete(raw));
        assert!(!complete(&raw[..raw.len() - 8]));
        // A huge chunk size must not overflow.
        assert_eq!(dechunk(b"ffffffffffffffff\r\nab"), b"ab");
    }

    #[test]
    fn complete_by_length() {
        assert!(complete(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok"));
        assert!(!complete(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nok"));
        assert!(parse(b"SSH-2.0-OpenSSH").is_none());
    }

    #[test]
    fn titles() {
        assert_eq!(
            title("<HEAD><Title data-x>\n Õun &#8211; caf&eacute; &#x41; \n</title>"),
            "Õun \u{2013} caf&eacute; A"
        );
        assert_eq!(title("<p>none"), "");
    }

    #[test]
    fn icon_links() {
        let html = r#"<link rel="stylesheet" href="/a.css"><link rel="shortcut icon" href=/f.ico><link href="/i.svg?v=2" rel='icon' type="image/svg+xml">"#;
        assert_eq!(icon_link(html).as_deref(), Some("/i.svg?v=2"));
        assert_eq!(icon_link(r#"<link rel="icon" href="data:,">"#), None);
    }

    #[test]
    fn stays_on_the_port() {
        let of = |h| same_port(h, "localhost", 3000).map(|(h, p)| format!("{h}{p}"));
        assert_eq!(of("/login").as_deref(), Some("localhost/login"));
        assert_eq!(of("http://shop.test:3000").as_deref(), Some("shop.test/"));
        assert_eq!(of("favicon.png").as_deref(), Some("localhost/favicon.png"));
        assert_eq!(of("https://example.com/"), None);
        assert_eq!(of("http://account.localhost:3075/login"), None);
        assert_eq!(of("//cdn.example.com/x"), None);
    }
}
