//! The pending Homebrew upgrade on macOS: `brew update` refreshes the formula lists, `brew outdated`
//! plans, `brew info` adds the details. Pending macOS updates come from `softwareupdate`.
//! Every call here only reads, except `brew update`, which changes Homebrew's own lists and no package.

use std::collections::HashMap;

use serde_json::Value;

use super::{Level, Note, Pkg};
use crate::check::pacman::{run, stdout};
use crate::pm;

/// Homebrew updates its lists on its own before some commands. Upkeep runs `brew update` itself, once.
pub const ENV: [(&str, &str); 3] =
    [("HOMEBREW_NO_AUTO_UPDATE", "1"), ("HOMEBREW_NO_ENV_HINTS", "1"), ("HOMEBREW_NO_COLOR", "1")];

pub fn brew(args: &[&str]) -> Result<String, String> {
    let out = run(pm::brew_bin(), args, &ENV)?;
    if out.status.success() {
        Ok(stdout(&out))
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().trim_start_matches("Error: ").to_string();
        Err(if err.is_empty() { format!("brew {} failed", args.first().unwrap_or(&"")) } else { err })
    }
}

pub fn refresh(problems: &mut Vec<String>) {
    if let Err(e) = brew(&["update", "--quiet"]) {
        problems.push(format!("brew update failed, so the list can be old: {e}"));
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    pub pkgs: Vec<Pkg>,
    /// Pinned formulae. `brew upgrade` skips them.
    pub held: Vec<String>,
}

pub fn plan() -> Result<Plan, String> {
    Ok(parse_outdated(&brew(&["outdated", "--json=v2"])?))
}

/// Formulae get the repo `formula`, apps get `cask`.
pub fn parse_outdated(text: &str) -> Plan {
    let mut plan = Plan::default();
    let Ok(v) = serde_json::from_str::<Value>(text) else { return plan };
    for (key, repo) in [("formulae", "formula"), ("casks", "cask")] {
        for f in v[key].as_array().into_iter().flatten() {
            let Some(name) = f["name"].as_str() else { continue };
            if f["pinned"].as_bool() == Some(true) {
                plan.held.push(name.to_string());
                continue;
            }
            let old = f["installed_versions"].as_array().and_then(|a| a.last()).and_then(Value::as_str);
            let new = f["current_version"].as_str().unwrap_or_default();
            plan.pkgs.push(Pkg::new(name, repo, old, new));
        }
    }
    plan
}

/// Descriptions and whether the person asked for the package, from one `brew info` per kind.
pub fn details(pkgs: &mut [Pkg]) {
    for (repo, flag) in [("formula", "--formula"), ("cask", "--cask")] {
        let names: Vec<&str> = pkgs.iter().filter(|p| p.repo == repo).map(|p| p.name.as_str()).collect();
        if names.is_empty() {
            continue;
        }
        let mut args = vec!["info", "--json=v2", flag];
        args.extend(names);
        let Ok(text) = brew(&args) else { continue };
        let info = parse_info(&text);
        for p in pkgs.iter_mut().filter(|p| p.repo == repo) {
            if let Some(i) = info.get(&p.name) {
                p.desc = i.desc.clone();
                p.explicit = i.on_request;
                p.required_by = i.required_by.clone();
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    pub desc: String,
    pub version: String,
    pub installed: Option<String>,
    pub on_request: bool,
    pub homepage: String,
    pub license: String,
    pub depends: Vec<String>,
    pub required_by: Vec<String>,
    pub cask: bool,
}

/// `brew info --json=v2`, keyed by formula name or cask token.
pub fn parse_info(text: &str) -> HashMap<String, Info> {
    let mut out = HashMap::new();
    let Ok(v) = serde_json::from_str::<Value>(text) else { return out };
    for f in v["formulae"].as_array().into_iter().flatten() {
        let Some(name) = f["name"].as_str() else { continue };
        let installed = f["installed"].as_array().and_then(|a| a.last());
        out.insert(
            name.to_string(),
            Info {
                desc: f["desc"].as_str().unwrap_or_default().to_string(),
                version: f["versions"]["stable"].as_str().unwrap_or_default().to_string(),
                installed: installed.and_then(|i| i["version"].as_str()).map(String::from),
                on_request: installed.and_then(|i| i["installed_on_request"].as_bool()).unwrap_or(false),
                homepage: f["homepage"].as_str().unwrap_or_default().to_string(),
                license: f["license"].as_str().unwrap_or_default().to_string(),
                depends: strings(&f["dependencies"]),
                required_by: Vec::new(),
                cask: false,
            },
        );
    }
    for c in v["casks"].as_array().into_iter().flatten() {
        let Some(token) = c["token"].as_str() else { continue };
        let name = c["name"].as_array().and_then(|a| a.first()).and_then(Value::as_str).unwrap_or(token);
        let desc = c["desc"].as_str().map_or_else(|| name.to_string(), String::from);
        out.insert(
            token.to_string(),
            Info {
                desc,
                version: c["version"].as_str().unwrap_or_default().to_string(),
                installed: c["installed"].as_str().map(String::from),
                on_request: true,
                homepage: c["homepage"].as_str().unwrap_or_default().to_string(),
                license: String::new(),
                depends: strings(&c["depends_on"]["formula"]),
                required_by: Vec::new(),
                cask: true,
            },
        );
    }
    out
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect()
}

/// Pending macOS updates. They install from System Settings, not from Homebrew.
pub fn macos_updates() -> Vec<Note> {
    let Ok(out) = run("softwareupdate", &["--list"], &[]) else { return Vec::new() };
    // softwareupdate prints "No new software available." on stderr when there is nothing.
    let updates = parse_softwareupdate(&stdout(&out));
    if updates.is_empty() {
        return Vec::new();
    }
    let restart = updates.iter().any(|(_, r)| *r);
    let titles: Vec<String> = updates.into_iter().map(|(t, _)| t).collect();
    let text = format!(
        "{} {} from Apple. Install {} in System Settings > General > Software Update{}.",
        titles.len(),
        if titles.len() == 1 { "update waits" } else { "updates wait" },
        if titles.len() == 1 { "it" } else { "them" },
        if restart { ". The Mac restarts after it" } else { "" }
    );
    let level = if restart { Level::Caution } else { Level::Routine };
    vec![Note::new(level, "macOS", text).items(titles)]
}

/// `Title: macOS Sequoia 15.2, Version: 15.2, Size: …, Recommended: YES, Action: restart,`
pub fn parse_softwareupdate(text: &str) -> Vec<(String, bool)> {
    text.lines()
        .filter_map(|l| {
            let rest = l.trim().strip_prefix("Title: ")?;
            let title = rest.split(", Version:").next().unwrap_or(rest).trim().to_string();
            Some((title, rest.contains("Action: restart")))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_outdated() {
        let text = r#"{"formulae":[{"name":"git","installed_versions":["2.43.0"],"current_version":"2.44.0","pinned":false},
            {"name":"node","installed_versions":["20.1.0"],"current_version":"21.0.0","pinned":true}],
            "casks":[{"name":"firefox","installed_versions":["123.0"],"current_version":"124.0"}]}"#;
        let p = parse_outdated(text);
        assert_eq!(p.held, ["node"]);
        assert_eq!(p.pkgs.len(), 2);
        assert_eq!((p.pkgs[0].name.as_str(), p.pkgs[0].repo.as_str(), p.pkgs[0].old.as_deref()), ("git", "formula", Some("2.43.0")));
        assert_eq!((p.pkgs[1].repo.as_str(), p.pkgs[1].new.as_str()), ("cask", "124.0"));
    }

    #[test]
    fn reads_info() {
        let text = r#"{"formulae":[{"name":"wget","desc":"Internet file retriever","versions":{"stable":"1.24.5"},
            "installed":[{"version":"1.24.5","installed_on_request":true}],"homepage":"https://www.gnu.org/software/wget/",
            "license":"GPL-3.0-or-later","dependencies":["libidn2","openssl@3"]}],
            "casks":[{"token":"firefox","name":["Mozilla Firefox"],"desc":"Web browser","version":"124.0","installed":"123.0"}]}"#;
        let i = parse_info(text);
        assert_eq!(i["wget"].depends, ["libidn2", "openssl@3"]);
        assert!(i["wget"].on_request && !i["wget"].cask);
        assert_eq!(i["firefox"].installed.as_deref(), Some("123.0"));
        assert!(i["firefox"].cask);
    }

    #[test]
    fn reads_softwareupdate() {
        let text = "Software Update Tool\n\nFinding available software\nSoftware Update found the following new or updated software:\n\
                    * Label: macOS Sequoia 15.2-24C101\n\tTitle: macOS Sequoia 15.2, Version: 15.2, Size: 3G, Recommended: YES, Action: restart,\n\
                    * Label: Safari18.2\n\tTitle: Safari, Version: 18.2, Size: 100M, Recommended: YES,\n";
        assert_eq!(parse_softwareupdate(text), [("macOS Sequoia 15.2".to_string(), true), ("Safari".to_string(), false)]);
    }
}
