//! The next event from Dayglass, through its waybar JSON output.

use std::process::Command;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use serde_json::Value;

use super::Tx;
use crate::model::{Agenda, Update, Urgency};

const EVERY: Duration = Duration::from_secs(60);

fn read() -> Option<Agenda> {
    let out = Command::new("dayglass").arg("--waybar").output().ok()?;
    parse(&String::from_utf8_lossy(&out.stdout))
}

fn parse(json: &str) -> Option<Agenda> {
    let v: Value = serde_json::from_str(json.trim()).ok()?;
    let text = v["text"].as_str()?.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return None;
    }
    let urgency = match v["class"].as_str() {
        Some("now") => Urgency::Now,
        Some("soon") => Urgency::Soon,
        _ => Urgency::Later,
    };
    let lines = v["tooltip"].as_str().map(markup_lines).unwrap_or_default();
    Some(Agenda { text: format_time(&text), urgency, lines })
}

/// `19:00 Dinner` reads better with a wider gap after the time.
fn format_time(text: &str) -> String {
    match text.split_once(' ') {
        Some((t, rest)) if t.len() == 5 && t.as_bytes()[2] == b':' => format!("{t}  {rest}"),
        _ => text.to_string(),
    }
}

/// Turns Dayglass's pango tooltip into plain tooltip lines: `<b>` lines become headings, faded ones dim.
fn markup_lines(m: &str) -> Vec<String> {
    m.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let head = l.starts_with("<b>");
            let dim = l.contains("alpha=");
            let plain = unescape(&strip_tags(l)).split_whitespace().collect::<Vec<_>>().join(" ");
            let plain = format_time(&plain);
            if head {
                format!("#{plain}")
            } else if dim {
                format!("~{plain}")
            } else {
                plain
            }
        })
        .collect()
}

fn strip_tags(s: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// Reads every minute, and again for each message on `again` (after a click opens Dayglass).
pub fn run(tx: Tx, again: Receiver<()>) {
    let mut last = None;
    loop {
        let now = read();
        if now != last {
            last = now.clone();
            if tx.send(Update::Agenda(now)).is_err() {
                return;
            }
        }
        let _ = again.recv_timeout(EVERY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dayglass_json() {
        let j = r#"{"text":"19:00  Dinner at Lore's","tooltip":"<b>Today</b>\n<span alpha='55%'><tt>09:30  </tt>  Standup</span>\n<tt>19:00  </tt>  Dinner &amp; drinks\n\n<b>Tomorrow</b>","class":"soon"}"#;
        let a = parse(j).unwrap();
        assert_eq!(a.text, "19:00  Dinner at Lore's");
        assert_eq!(a.urgency, Urgency::Soon);
        assert_eq!(a.lines, vec!["#Today", "~09:30  Standup", "19:00  Dinner & drinks", "#Tomorrow"]);
    }

    #[test]
    fn empty_text_hides_the_module() {
        assert_eq!(parse(r#"{"text":"","class":"later"}"#), None);
        assert_eq!(parse("not json"), None);
    }
}
