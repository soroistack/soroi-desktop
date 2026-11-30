//! Per-app rules in ~/.config/tidings/rules, one `App = silent` or `App = block` per line.
//! The daemon reads the file for each notification, so a change works at once.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::model::Rule;

const HEAD: &str = "# What Tidings does per app: show, silent (no popup) or block (no popup and no history).\n";

pub fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("tidings").join("rules"))
}

pub fn load() -> BTreeMap<String, Rule> {
    let text = path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    parse(&text)
}

pub fn rule_of(app: &str) -> Rule {
    load().get(app).copied().unwrap_or(Rule::Show)
}

fn parse(text: &str) -> BTreeMap<String, Rule> {
    text.lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .filter_map(|l| {
            // The last `=` splits, because an app name can hold one.
            let (app, rule) = l.rsplit_once('=')?;
            Some((app.trim().to_string(), Rule::from_key(&rule.trim().to_lowercase())?))
        })
        .filter(|(app, _)| !app.is_empty())
        .collect()
}

fn serialize(rules: &BTreeMap<String, Rule>) -> String {
    let mut s = HEAD.to_string();
    for (app, rule) in rules.iter().filter(|(_, r)| **r != Rule::Show) {
        s.push_str(&format!("{app} = {}\n", rule.key()));
    }
    s
}

pub fn set(app: &str, rule: Rule) -> Result<(), String> {
    let mut rules = load();
    rules.insert(app.to_string(), rule);
    let p = path().ok_or("no config folder")?;
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&p, serialize(&rules)).map_err(|e| format!("cannot write {}: {e}", p.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_round_trip() {
        let mut r = BTreeMap::new();
        r.insert("Slack".to_string(), Rule::Silent);
        r.insert("a=b".to_string(), Rule::Block);
        r.insert("Firefox".to_string(), Rule::Show);
        let back = parse(&serialize(&r));
        r.remove("Firefox");
        assert_eq!(back, r);
    }

    #[test]
    fn skips_bad_lines() {
        let r = parse("# Slack = silent\nnonsense\nX = loud\n = block\n Mail =  Silent \n");
        assert_eq!(r.into_iter().collect::<Vec<_>>(), vec![("Mail".to_string(), Rule::Silent)]);
    }
}
