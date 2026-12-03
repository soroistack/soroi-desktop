//! Searches Homebrew and reads the installed formulae and casks. Every call is read-only.

use std::collections::HashMap;

use super::{Details, Found, rank};
use crate::check::brew::{Info, brew, parse_info};

/// `brew info` reads one JSON file per name, so a long list would be slow. The best matches are enough.
const MAX: usize = 80;

/// Searches formulae and casks by name, then fills versions and descriptions with `brew info`.
pub fn search(words: &[String]) -> Result<Vec<Found>, String> {
    let Some(longest) = words.iter().max_by_key(|w| w.len()) else { return Ok(Vec::new()) };
    let mut found = Vec::new();
    let mut errors = Vec::new();
    for (flag, repo) in [("--formula", "formula"), ("--cask", "cask")] {
        match brew(&["search", flag, longest]) {
            Ok(text) => found.extend(parse_search(&text, repo)),
            // brew exits 1 when nothing matches.
            Err(e) if e.contains("No formulae or casks found") || e.contains("No formulae found") || e.contains("No casks found") => {}
            Err(e) => errors.push(e),
        }
    }
    if found.is_empty() && !errors.is_empty() {
        return Err(errors.join(" "));
    }
    found.retain(|f| words.iter().all(|w| f.name.to_lowercase().contains(w.as_str())));
    rank(&mut found, words);
    found.truncate(MAX);
    fill(&mut found);
    Ok(found)
}

/// One name per line. A tty gets columns and headings, a pipe gets plain names.
fn parse_search(text: &str, repo: &str) -> Vec<Found> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("==>") && !l.contains(' '))
        .map(|name| Found::new(name.trim_end_matches(" ✔"), repo, ""))
        .collect()
}

fn fill(found: &mut [Found]) {
    for (repo, flag) in [("formula", "--formula"), ("cask", "--cask")] {
        let names: Vec<&str> = found.iter().filter(|f| f.repo == repo).map(|f| f.name.as_str()).collect();
        if names.is_empty() {
            continue;
        }
        let mut args = vec!["info", "--json=v2", flag];
        args.extend(names);
        let Ok(text) = brew(&args) else { continue };
        let info = parse_info(&text);
        for f in found.iter_mut().filter(|f| f.repo == repo) {
            if let Some(i) = info.get(&f.name) {
                apply(f, i);
            }
        }
    }
}

fn apply(f: &mut Found, i: &Info) {
    f.version = i.version.clone();
    f.installed = i.installed.clone();
    f.desc = i.desc.clone();
    f.explicit = i.on_request;
}

/// Every installed formula and cask, sorted by name.
pub fn installed() -> Result<Vec<Found>, String> {
    let text = brew(&["info", "--json=v2", "--installed"])?;
    let info: HashMap<String, Info> = parse_info(&text);
    let mut out: Vec<Found> = info
        .iter()
        .map(|(name, i)| {
            let mut f = Found::new(name, if i.cask { "cask" } else { "formula" }, "");
            apply(&mut f, i);
            // The installed list shows the installed version.
            if let Some(v) = &i.installed {
                f.version = v.clone();
            }
            f
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

/// What Homebrew knows about the package, and what installed packages need it.
pub fn details(f: &Found, d: &mut Details) {
    let flag = if f.repo == "cask" { "--cask" } else { "--formula" };
    let Ok(text) = brew(&["info", "--json=v2", flag, &f.name]) else {
        d.note = Some(format!("Homebrew has no {} named {}.", f.repo, f.name));
        return;
    };
    let Some(i) = parse_info(&text).remove(&f.name) else { return };
    d.fields.push(("Kind", if i.cask { "App (cask)".into() } else { "Formula".into() }));
    d.fields.push(("Version", i.version.clone()));
    if let Some(v) = &i.installed {
        d.fields.push(("Installed", v.clone()));
        d.fields.push(("Reason", if i.on_request { "Installed by you".into() } else { "Dependency".into() }));
    }
    if !i.license.is_empty() {
        d.fields.push(("License", i.license.clone()));
    }
    d.depends = i.depends;
    d.url = Some(i.homepage).filter(|u| u.starts_with("http"));
    if f.installed.is_some() && !i.cask {
        d.required_by = brew(&["uses", "--installed", &f.name])
            .map(|t| t.split_whitespace().map(String::from).collect())
            .unwrap_or_default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_search() {
        let f = parse_search("wget\nwget2\n", "formula");
        assert_eq!(f.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["wget", "wget2"]);
        assert!(parse_search("==> Formulae\n\n", "formula").is_empty());
    }
}
