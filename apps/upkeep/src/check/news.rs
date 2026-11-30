//! The Arch Linux news feed. Posts there announce the upgrades that need manual steps.

use std::process::Command;

use super::News;
use crate::date;

const FEED: &str = "https://archlinux.org/feeds/news/";

pub fn fetch() -> Result<Vec<News>, String> {
    let out = Command::new("curl")
        .args(["-sS", "--fail", "--max-time", "20", FEED])
        .output()
        .map_err(|e| format!("cannot run curl: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().trim_start_matches("curl: ").to_string());
    }
    Ok(parse(&String::from_utf8_lossy(&out.stdout)))
}

pub fn parse(xml: &str) -> Vec<News> {
    xml.split("<item>")
        .skip(1)
        .filter_map(|item| {
            let title = unescape(tag(item, "title")?);
            let link = tag(item, "link")?.trim().to_string();
            let date = date::parse_rss(tag(item, "pubDate")?)?;
            let summary = clip(&strip_tags(&unescape(tag(item, "description").unwrap_or_default())), 600);
            Some(News { title, link, date, summary, unread: false, pkgs: Vec::new() })
        })
        .collect()
}

fn tag<'a>(s: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = s.find(&open)? + open.len();
    let end = start + s[start..].find(&close)?;
    let v = &s[start..end];
    Some(v.strip_prefix("<![CDATA[").and_then(|v| v.strip_suffix("]]>")).unwrap_or(v))
}

pub fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find(';').filter(|e| *e <= 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let ent = &rest[1..end];
        let ch = match ent {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => ent
                .strip_prefix("#x")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match ch {
            Some(c) => out.push(c),
            None => out.push_str(&rest[..=end]),
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

fn strip_tags(s: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_string() } else { format!("{}…", s.chars().take(n - 1).collect::<String>().trim_end()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_items() {
        let xml = "<rss><channel><title>Arch</title><item><title>Mkinitcpio &gt;=42 requires manual intervention</title>\
            <link>https://archlinux.org/news/mk/</link><description>&lt;p&gt;Starting with &lt;code&gt;42-1&lt;/code&gt; you must&lt;/p&gt;</description>\
            <pubDate>Tue, 22 Sep 2026 09:09:27 +0000</pubDate></item></channel></rss>";
        let items = parse(xml);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Mkinitcpio >=42 requires manual intervention");
        assert_eq!(items[0].summary, "Starting with 42-1 you must");
        assert_eq!(date::day(items[0].date), "22 Sep 2026");
    }

    #[test]
    fn entities() {
        assert_eq!(unescape("php &#8805; 8.5 &amp; x &#x2265; y &bogus"), "php ≥ 8.5 & x ≥ y &bogus");
    }
}
