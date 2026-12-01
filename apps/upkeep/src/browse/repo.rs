//! Reads the repos and the installed packages from the system database. Every call is read-only.

use std::collections::HashMap;

use super::{Details, Found};
use crate::check::pacman::{blocks, first, list, run, stdout};
use crate::format;

/// `pacman -Ss` keeps the packages that match every word. Each word is escaped, so `c++` is not a regex.
pub fn search(words: &[String]) -> Result<Vec<Found>, String> {
    if words.is_empty() {
        return Ok(Vec::new());
    }
    let escaped: Vec<String> = words.iter().map(|w| escape(w)).collect();
    let mut args = vec!["-Ss", "--"];
    args.extend(escaped.iter().map(String::as_str));
    let out = run("pacman", &args, &[])?;
    // Pacman exits 1 with no output when nothing matches.
    if !out.status.success() && !out.stderr.is_empty() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().trim_start_matches("error: ").to_string());
    }
    Ok(parse_search(&stdout(&out)))
}

pub(super) fn escape(word: &str) -> String {
    let mut s = String::with_capacity(word.len());
    for c in word.chars() {
        if "\\.+*?()|[]{}^$".contains(c) {
            s.push('\\');
        }
        s.push(c);
    }
    s
}

/// `extra/foo 1.2-1 (group) [installed: 1.1-1]` and the description on the next, indented line.
fn parse_search(text: &str) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    for line in text.lines() {
        if line.starts_with(' ') {
            if let Some(f) = out.last_mut()
                && f.desc.is_empty()
            {
                f.desc = line.trim().to_string();
            }
            continue;
        }
        let mut it = line.splitn(3, ' ');
        let (Some(id), Some(version)) = (it.next(), it.next()) else { continue };
        let Some((repo, name)) = id.split_once('/') else { continue };
        let rest = it.next().unwrap_or_default();
        let mut f = Found::new(name, repo, version);
        if let Some(i) = rest.find("[installed") {
            let tag = rest[i + 1..].trim_end_matches(']');
            f.installed = Some(tag.strip_prefix("installed: ").unwrap_or(version).to_string());
        }
        out.push(f);
    }
    out
}

/// Every installed package with the repo it came from, sorted by name. Packages from no repo get `aur`.
pub fn installed() -> Result<Vec<Found>, String> {
    let out = run("pacman", &["-Qi"], &[])?;
    let repos = sync_repos();
    let mut v: Vec<Found> = blocks(&stdout(&out))
        .iter()
        .map(|b| {
            let name = first(b, "Name");
            let version = first(b, "Version");
            let repo = repos.get(&name).map_or("aur", String::as_str).to_string();
            let mut f = Found::new(&name, &repo, &version);
            f.installed = Some(version);
            f.desc = first(b, "Description");
            f.size = format::parse_size(&first(b, "Installed Size"));
            f.explicit = first(b, "Install Reason").starts_with("Explicitly");
            f
        })
        .collect();
    v.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(v)
}

/// Name to repo for every package in the sync databases. A name in two repos keeps the first, like pacman.
fn sync_repos() -> HashMap<String, String> {
    let Ok(out) = run("pacman", &["-Sl"], &[]) else { return HashMap::new() };
    let mut map = HashMap::new();
    for line in stdout(&out).lines() {
        let mut it = line.split(' ');
        if let (Some(repo), Some(name)) = (it.next(), it.next()) {
            map.entry(name.to_string()).or_insert_with(|| repo.to_string());
        }
    }
    map
}

/// `pacman -Si repo/name`: what the repo offers.
pub fn sync_details(f: &Found, d: &mut Details) {
    let id = format!("{}/{}", f.repo, f.name);
    let Ok(out) = run("pacman", &["-Si", &id], &[]) else { return };
    let Some(b) = blocks(&stdout(&out)).into_iter().next() else {
        d.note = Some(format!("{id} is not in the package database. Upgrade, then search again."));
        return;
    };
    d.fields.push(("Download", format::size(format::parse_size(&first(&b, "Download Size")))));
    d.fields.push(("Installed size", format::size(format::parse_size(&first(&b, "Installed Size")))));
    let licenses = list(&b, "Licenses");
    if !licenses.is_empty() {
        d.fields.push(("License", licenses.join(", ")));
    }
    let built = first(&b, "Build Date");
    if !built.is_empty() {
        d.fields.push(("Built", built));
    }
    d.depends = list(&b, "Depends On");
    d.url = Some(first(&b, "URL")).filter(|u| u.starts_with("http"));
}

/// `pacman -Qi name`: the installed copy and what depends on it.
pub fn local_details(name: &str, d: &mut Details) {
    let Ok(out) = run("pacman", &["-Qi", name], &[]) else { return };
    let Some(b) = blocks(&stdout(&out)).into_iter().next() else { return };
    let reason = if first(&b, "Install Reason").starts_with("Explicitly") { "Installed by you" } else { "Dependency" };
    d.fields.push(("Installed", first(&b, "Version")));
    d.fields.push(("Reason", reason.to_string()));
    let date = first(&b, "Install Date");
    if !date.is_empty() {
        d.fields.push(("Install date", date));
    }
    d.required_by = list(&b, "Required By");
    d.optional_for = list(&b, "Optional For");
    if d.depends.is_empty() {
        d.depends = list(&b, "Depends On");
    }
    if d.url.is_none() {
        d.url = Some(first(&b, "URL")).filter(|u| u.starts_with("http"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_lines() {
        let text = "\
core/acl 2.3.2-1 [installed]
    Access control list utilities
extra/browserpass-firefox 3.13.0-1 (firefox-addons) [installed: 3.12.0-1]
    Firefox extension for Browserpass
extra/dump_syms 2.3.9-1
    Symbol dumper for Firefox
";
        let v = parse_search(text);
        assert_eq!(v.len(), 3);
        assert_eq!((v[0].repo.as_str(), v[0].name.as_str()), ("core", "acl"));
        assert_eq!(v[0].installed.as_deref(), Some("2.3.2-1"));
        assert_eq!(v[1].installed.as_deref(), Some("3.12.0-1"));
        assert_eq!(v[1].desc, "Firefox extension for Browserpass");
        assert!(v[2].installed.is_none());
    }

    #[test]
    fn words_are_not_regex() {
        assert_eq!(escape("c++"), "c\\+\\+");
        assert_eq!(escape("lib.so"), "lib\\.so");
    }
}
