//! Searches the AUR web API and reads the details of one AUR package.

use std::collections::{HashMap, HashSet};
use std::process::Command;

use serde_json::Value;

use super::{Details, Found};
use crate::check::aur::{info, query};
use crate::date;

const SEARCH: &str = "https://aur.archlinux.org/rpc/?v=5&type=search&by=name-desc";

/// `installed` holds the versions of foreign packages only, so a repo package never marks an AUR row.
pub fn search(words: &[String], installed: &HashMap<String, String>) -> Result<Vec<Found>, String> {
    // The AUR takes one keyword. The longest word gives the shortest list. The other words filter it here.
    let Some(key) = words.iter().max_by_key(|w| w.len()) else { return Ok(Vec::new()) };
    if key.chars().count() < 2 {
        return Err("type at least 2 letters to search the AUR".into());
    }
    let out = Command::new("curl")
        .args(["-sS", "--max-time", "20", "-G", SEARCH, "--data-urlencode"])
        .arg(format!("arg={key}"))
        .output()
        .map_err(|e| format!("cannot run curl: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().trim_start_matches("curl: ").to_string());
    }
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|_| "the AUR sent a reply Upkeep cannot read".to_string())?;
    if let Some(e) = v["error"].as_str() {
        return Err(if e.starts_with("Too many") { "too many matches, type a longer word".into() } else { e.to_lowercase() });
    }
    let results = v["results"].as_array().cloned().unwrap_or_default();
    Ok(parse(&results, words, installed))
}

fn parse(results: &[Value], words: &[String], installed: &HashMap<String, String>) -> Vec<Found> {
    let mut seen = HashSet::new();
    results
        .iter()
        .filter_map(|v| {
            let name = v["Name"].as_str()?;
            let desc = v["Description"].as_str().unwrap_or_default();
            let hay = format!("{} {}", name.to_lowercase(), desc.to_lowercase());
            if !words.iter().all(|w| hay.contains(w.as_str())) || !seen.insert(name.to_string()) {
                return None;
            }
            let mut f = Found::new(name, "aur", v["Version"].as_str().unwrap_or_default());
            f.desc = desc.to_string();
            f.installed = installed.get(name).cloned();
            f.aur = Some(info(v));
            Some(f)
        })
        .collect()
}

pub fn details(f: &Found, d: &mut Details) {
    let v = match query(&[&f.name]) {
        Ok(v) => v,
        Err(e) => {
            d.note = Some(format!("Cannot reach the AUR: {e}"));
            return;
        }
    };
    let Some(v) = v.first() else {
        d.note = Some("The AUR has no package with this name. It is a local build, or the AUR deleted it.".into());
        return;
    };
    let a = info(v);
    d.fields.push(("Maintainer", a.maintainer.clone().unwrap_or_else(|| "none (orphan)".into())));
    d.fields.push(("Votes", format!("{} · popularity {:.2}", a.votes, a.popularity)));
    if a.last_modified > 0 {
        d.fields.push(("Updated", format!("{} ({})", date::day(a.last_modified), date::ago(a.last_modified, date::now()))));
    }
    if let Some(t) = v["FirstSubmitted"].as_i64() {
        d.fields.push(("Submitted", date::day(t)));
    }
    if let Some(o) = a.out_of_date {
        d.fields.push(("Out of date", format!("flagged {}", date::day(o))));
    }
    let strings = |k: &str| -> Vec<String> {
        v[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
    };
    let licenses = strings("License");
    if !licenses.is_empty() {
        d.fields.push(("License", licenses.join(", ")));
    }
    d.depends = strings("Depends");
    d.build_depends = strings("MakeDepends");
    d.url = v["URL"].as_str().filter(|u| u.starts_with("http")).map(str::to_string);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_must_match() {
        let results: Vec<Value> = serde_json::from_str(
            r#"[{"Name":"yay","Version":"12.5-1","Description":"Yet another yogurt. Pacman wrapper and AUR helper written in go.","NumVotes":2500,"Popularity":30.1},
                {"Name":"yay-bin","Version":"12.5-1","Description":"Pacman wrapper and AUR helper written in go. Pre-compiled.","NumVotes":900,"Popularity":10.0},
                {"Name":"aptyay-git","Version":"r2-1","Description":"Changes yay syntax","NumVotes":2,"Popularity":0}]"#,
        )
        .unwrap();
        let installed = HashMap::from([("yay".to_string(), "12.4-1".to_string())]);
        let words = vec!["yay".to_string(), "go".to_string()];
        let v = parse(&results, &words, &installed);
        assert_eq!(v.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["yay", "yay-bin"]);
        assert_eq!(v[0].installed.as_deref(), Some("12.4-1"));
        assert_eq!(v[0].aur.as_ref().unwrap().votes, 2500);
        assert!(v[1].installed.is_none());
    }
}
