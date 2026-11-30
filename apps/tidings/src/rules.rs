//! Per-app rules as a dunst drop-in file: ~/.config/dunst/dunstrc.d/90-tidings.conf.
//! Dunst reads drop-ins after dunstrc, so the user's own config stays untouched.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::model::Rule;

const HEAD: &str = "# Written by Tidings. Tidings rewrites this file when you change an app's rule.\n";

pub fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("dunst").join("dunstrc.d").join("90-tidings.conf"))
}

pub fn load() -> BTreeMap<String, Rule> {
    let text = path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    parse(&text)
}

fn parse(text: &str) -> BTreeMap<String, Rule> {
    let mut out = BTreeMap::new();
    let mut cur: Option<(String, bool, bool)> = None;
    let mut flush = |c: Option<(String, bool, bool)>| {
        if let Some((app, skip, ignore)) = c
            && !app.is_empty()
        {
            let rule = if ignore {
                Rule::Block
            } else if skip {
                Rule::Silent
            } else {
                Rule::Show
            };
            out.insert(app, rule);
        }
    };
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            flush(cur.take());
            cur = line.starts_with("[tidings").then(|| (String::new(), false, false));
            continue;
        }
        let (Some(c), Some((k, v))) = (cur.as_mut(), line.split_once('=')) else {
            continue;
        };
        let v = v.trim().trim_matches('"');
        let yes = matches!(v, "true" | "yes");
        match k.trim() {
            "appname" => c.0 = v.to_string(),
            "skip_display" => c.1 = yes,
            "history_ignore" => c.2 = yes,
            _ => {}
        }
    }
    flush(cur);
    out
}

fn serialize(rules: &BTreeMap<String, Rule>) -> String {
    let mut s = HEAD.to_string();
    for (i, (app, rule)) in rules.iter().filter(|(_, r)| **r != Rule::Show).enumerate() {
        // Dunst reads the value up to the closing quote, so a quote in the name cannot stay.
        let name = app.replace('"', "");
        s.push_str(&format!("\n[tidings_{i}]\n    appname = \"{name}\"\n    skip_display = true\n"));
        if *rule == Rule::Block {
            s.push_str("    history_ignore = true\n");
        }
    }
    s
}

/// Saves the rule and makes the running dunst read its config again.
pub fn set(app: &str, rule: Rule) -> Result<(), String> {
    let mut rules = load();
    if rule == Rule::Show {
        rules.remove(app);
    } else {
        rules.insert(app.to_string(), rule);
    }
    let p = path().ok_or("no config folder")?;
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&p, serialize(&rules)).map_err(|e| format!("cannot write {}: {e}", p.display()))?;
    crate::dunst::ctl(&["reload"]).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_round_trip() {
        let mut r = BTreeMap::new();
        r.insert("Slack".to_string(), Rule::Silent);
        r.insert("Spotify".to_string(), Rule::Block);
        r.insert("Firefox".to_string(), Rule::Show);
        let back = parse(&serialize(&r));
        r.remove("Firefox");
        assert_eq!(back, r);
    }

    #[test]
    fn skips_other_sections() {
        let text = "[global]\nappname = x\n[mine]\nappname = \"A\"\nskip_display = yes\n[tidings_0]\nappname = \"B\"\nskip_display = yes\n";
        let r = parse(text);
        assert_eq!(r.len(), 1);
        assert_eq!(r.get("B"), Some(&Rule::Silent));
    }
}
