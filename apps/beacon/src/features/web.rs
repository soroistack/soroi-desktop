//! Web fallbacks for any query: open it as a URL, or search for it.

use crate::items::{Accent, Action, Item, Run, Visual};
use crate::theme::parts::Icon;

/// True for text like "example.com/x" or "https://...", which opens directly instead of being searched.
fn looks_like_url(q: &str) -> bool {
    if q.contains(char::is_whitespace) {
        return false;
    }
    if q.starts_with("http://") || q.starts_with("https://") {
        return true;
    }
    let host = q.split('/').next().unwrap_or("");
    let tld = host.rsplit('.').next().unwrap_or("");
    host.contains('.') && tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic())
}

fn encode(q: &str) -> String {
    q.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            b' ' => "+".into(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub fn items(q: &str) -> Vec<Item> {
    let q = q.trim();
    if q.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    if looks_like_url(q) {
        let url = if q.contains("://") { q.to_string() } else { format!("https://{q}") };
        out.push(Item {
            id: "web:open".into(),
            title: format!("Open {q}"),
            subtitle: String::new(),
            keywords: Vec::new(),
            visual: Visual::Glyph(Icon::Open, Accent::Foam),
            kind: "Link",
            actions: vec![
                Action::new("Open in Browser", Icon::Open, Run::Open(url.clone())).hint("Enter"),
                Action::new("Copy URL", Icon::Copy, Run::Copy(url)),
            ],
        });
    }
    let url = format!("https://www.google.com/search?q={}", encode(q));
    out.push(Item {
        id: "web:search".into(),
        title: "Search the Web".into(),
        subtitle: q.to_string(),
        keywords: Vec::new(),
        visual: Visual::Glyph(Icon::Globe, Accent::Pine),
        kind: "Google",
        actions: vec![
            Action::new("Search Google", Icon::Globe, Run::Open(url.clone())).hint("Enter"),
            Action::new("Copy Search URL", Icon::Copy, Run::Copy(url)),
        ],
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_are_told_from_searches() {
        assert!(looks_like_url("example.com"));
        assert!(looks_like_url("github.com/kaareloun/lookout"));
        assert!(looks_like_url("http://localhost:3000"));
        assert!(!looks_like_url("what is rust"));
        assert!(!looks_like_url("1.5"));
        assert!(!looks_like_url("main.rs."));
    }

    #[test]
    fn queries_are_encoded() {
        assert_eq!(encode("a b&c=õ"), "a+b%26c%3D%C3%B5");
    }
}
