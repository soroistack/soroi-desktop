//! Reads the repos and the installed packages with apt-cache, apt and dpkg-query. Every call is read-only.

use std::collections::{HashMap, HashSet};

use super::{Details, Found, rank};
pub use crate::check::apt::bare;
use crate::check::apt::{Lists, control, manual, parse_list, suites, summary};
use crate::check::pacman::{run, stdout};
use crate::format;

/// A short word like `lib` matches thousands of packages. The best matches are enough for a list.
const MAX: usize = 300;

/// `apt-cache search` keeps the packages whose name or description matches every word.
/// Each word is escaped, so `c++` is not a regex.
pub fn search(words: &[String]) -> Result<Vec<Found>, String> {
    if words.is_empty() {
        return Ok(Vec::new());
    }
    let escaped: Vec<String> = words.iter().map(|w| escape(w)).collect();
    let mut args = vec!["search", "--"];
    args.extend(escaped.iter().map(String::as_str));
    let out = run("apt-cache", &args, &[])?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().trim_start_matches("E: ").to_string());
    }
    let mut found = parse_search(&stdout(&out));
    rank(&mut found, words);
    found.truncate(MAX);
    versions(&mut found);
    Ok(found)
}

fn escape(word: &str) -> String {
    let mut s = String::with_capacity(word.len());
    for c in word.chars() {
        if "\\.+*?()|[]{}^$".contains(c) {
            s.push('\\');
        }
        s.push(c);
    }
    s
}

/// `name - summary` lines. The versions come later, from `apt list`.
fn parse_search(text: &str) -> Vec<Found> {
    text.lines()
        .filter_map(|l| {
            let (name, desc) = l.split_once(" - ")?;
            let mut f = Found::new(name.trim(), "", "");
            f.desc = desc.trim().to_string();
            Some(f)
        })
        .collect()
}

/// Fills the repo, the version and the installed version of each result with one `apt list`.
fn versions(found: &mut Vec<Found>) {
    if found.is_empty() {
        return;
    }
    let mut args = vec!["list"];
    args.extend(found.iter().map(|f| f.name.as_str()));
    let Ok(out) = run("apt", &args, &[]) else { return };
    let suites = suites(&Lists::system().dir);
    let listed: HashMap<String, _> = parse_list(&stdout(&out)).into_iter().map(|l| (l.name.clone(), l)).collect();
    // A virtual package has no version of its own, so it cannot be installed by that name.
    found.retain_mut(|f| {
        let Some(l) = listed.get(&f.name) else { return false };
        f.repo = l.repo(&suites);
        f.version = l.version.clone();
        f.installed = l.installed.clone();
        true
    });
}

/// Every installed package with the suite it came from, sorted by name. Packages from no repo get `local`.
pub fn installed() -> Result<Vec<Found>, String> {
    let out = run("dpkg-query", &["-W", "-f", "${db:Status-Abbrev}\t${Package}\t${Version}\t${Installed-Size}\t${binary:Summary}\n"], &[])?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let suites = suites(&Lists::system().dir);
    let listed: HashMap<String, _> = run("apt", &["list", "--installed"], &[])
        .map(|o| parse_list(&stdout(&o)).into_iter().map(|l| (l.name.clone(), l)).collect())
        .unwrap_or_default();
    let manual = manual();
    let mut seen = HashSet::new();
    let mut v: Vec<Found> = stdout(&out)
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            // The second letter is the state: `ii` and held `hi` are installed, removed with config files left is `rc`.
            if f.len() < 5 || f[0].as_bytes().get(1) != Some(&b'i') || !seen.insert(f[1].to_string()) {
                return None;
            }
            let (name, version) = (f[1], f[2]);
            let l = listed.get(name);
            let repo = l.map_or("local".into(), |l| l.repo(&suites));
            let mut found = Found::new(name, &repo, l.map_or(version, |l| l.version.as_str()));
            found.installed = Some(version.to_string());
            found.desc = f[4].to_string();
            found.size = f[3].trim().parse::<u64>().unwrap_or(0) * 1024;
            found.explicit = manual.contains(name);
            Some(found)
        })
        .collect();
    v.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(v)
}

/// `apt-cache show`: what the repo offers.
pub fn sync_details(f: &Found, d: &mut Details) {
    let Ok(out) = run("apt-cache", &["show", "--no-all-versions", &f.name], &[]) else { return };
    let Some(b) = control(&stdout(&out)).into_iter().next() else {
        d.note = Some(format!("{} is not in the package lists. Run apt update, then search again.", f.name));
        return;
    };
    let get = |k: &str| b.get(k).cloned().unwrap_or_default();
    let size: u64 = get("Size").parse().unwrap_or(0);
    if size > 0 {
        d.fields.push(("Download", format::size(size)));
    }
    let installed: u64 = get("Installed-Size").parse().unwrap_or(0);
    if installed > 0 {
        d.fields.push(("Installed size", format::size(installed * 1024)));
    }
    if !get("Section").is_empty() {
        d.fields.push(("Section", get("Section")));
    }
    d.depends = depends(&get("Pre-Depends")).into_iter().chain(depends(&get("Depends"))).collect();
    d.url = Some(get("Homepage")).filter(|u| u.starts_with("http"));
    if f.desc.is_empty() {
        d.note = Some(summary(&b)).filter(|s| !s.is_empty());
    }
}

/// `libc6 (>= 2.34), debconf | debconf-2.0` gives `libc6` and `debconf | debconf-2.0`.
fn depends(field: &str) -> Vec<String> {
    field
        .split(',')
        .map(|alt| alt.split('|').filter_map(|d| d.split_whitespace().next()).map(bare).collect::<Vec<_>>().join(" | "))
        .filter(|s| !s.is_empty())
        .collect()
}

/// The installed copy and what depends on it.
pub fn local_details(name: &str, d: &mut Details) {
    let Ok(out) = run("dpkg-query", &["-W", "-f", "${Version}", name], &[]) else { return };
    d.fields.push(("Installed", stdout(&out).trim().to_string()));
    let reason = if manual().contains(bare(name)) { "Installed by you" } else { "Dependency" };
    d.fields.push(("Reason", reason.to_string()));
    let args = ["rdepends", "--installed", "--no-recommends", "--no-suggests", "--no-conflicts", "--no-breaks", "--no-replaces", "--no-enhances", name];
    if let Ok(out) = run("apt-cache", &args, &[]) {
        let (required, optional) = parse_rdepends(&stdout(&out));
        d.required_by = required;
        d.optional_for = optional;
    }
}

/// Reverse dependencies. A `|` marks an alternative: the package can use another one instead.
fn parse_rdepends(text: &str) -> (Vec<String>, Vec<String>) {
    let (mut required, mut optional) = (Vec::new(), Vec::new());
    for line in text.lines().filter(|l| l.starts_with(' ')) {
        let t = line.trim();
        let (list, name) = match t.strip_prefix('|') {
            Some(n) => (&mut optional, bare(n.trim())),
            None => (&mut required, bare(t)),
        };
        if !list.iter().any(|x: &String| x == name) {
            list.push(name.to_string());
        }
    }
    optional.retain(|n| !required.contains(n));
    (required, optional)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_lines() {
        let v = parse_search("vim - Vi IMproved - enhanced vi editor\nvim-gtk3 - Vi IMproved - enhanced vi editor - with GTK3 GUI\n");
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].name, "vim");
        assert_eq!(v[0].desc, "Vi IMproved - enhanced vi editor");
    }

    #[test]
    fn words_are_not_regex() {
        assert_eq!(escape("c++"), "c\\+\\+");
        assert_eq!(escape("lib.so"), "lib\\.so");
    }

    #[test]
    fn dependency_lists() {
        assert_eq!(depends("libc6 (>= 2.34), debconf (>= 0.5) | debconf-2.0, libssl3:any"), ["libc6", "debconf | debconf-2.0", "libssl3"]);
        let text = "libc6\nReverse Depends:\n  bash\n |vim\n  coreutils:i386\n  bash\n";
        let (req, opt) = parse_rdepends(text);
        assert_eq!(req, ["bash", "coreutils"]);
        assert_eq!(opt, ["vim"]);
    }
}

