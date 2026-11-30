//! Reads pacman. Every call is read-only: syncs go to a temporary database, like `checkupdates` does.

use std::collections::HashMap;
use std::process::{Command, Output};

use super::{Pkg, system};
use crate::format;

pub fn run(prog: &str, args: &[&str], envs: &[(&str, &str)]) -> Result<Output, String> {
    let mut c = Command::new(prog);
    c.args(args).env("LC_ALL", "C");
    for (k, v) in envs {
        c.env(k, v);
    }
    c.output().map_err(|e| format!("cannot run {prog}: {e}"))
}

pub fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).trim().to_string()
}

pub struct TempDb {
    pub path: String,
    /// `name old new` lines from checkupdates. The fallback when pacman cannot plan the upgrade.
    pub listed: Vec<(String, String, String)>,
}

fn temp_db_path() -> String {
    if let Ok(p) = std::env::var("CHECKUPDATES_DB")
        && !p.is_empty()
    {
        return p;
    }
    let tmp = std::env::var("TMPDIR").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/tmp".into());
    format!("{tmp}/checkup-db-{}/", unsafe { libc::getuid() })
}

/// Syncs a copy of the package databases with `checkupdates`. The system database stays as it is,
/// so a check never causes a partial upgrade.
pub fn sync_temp_db(problems: &mut Vec<String>) -> Result<TempDb, String> {
    if !system::has("checkupdates") {
        problems.push("Install pacman-contrib for a fresh check. Without it, Upkeep reads the system database, which can be old.".into());
        let out = run("pacman", &["-Qu"], &[])?;
        return Ok(TempDb { path: "/var/lib/pacman".into(), listed: parse_listed(&stdout(&out)) });
    }
    let path = temp_db_path();
    let out = run("checkupdates", &["--nocolor"], &[("CHECKUPDATES_DB", &path)])?;
    // checkupdates exits 2 when there are no updates.
    match out.status.code() {
        Some(0 | 2) => Ok(TempDb { path, listed: parse_listed(&stdout(&out)) }),
        _ => {
            let err = stderr(&out).replace("==> ERROR: ", "");
            Err(if err.is_empty() { "checkupdates failed. Check the network and the mirrors.".into() } else { err })
        }
    }
}

fn parse_listed(text: &str) -> Vec<(String, String, String)> {
    text.lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let (name, old, arrow, new) = (it.next()?, it.next()?, it.next()?, it.next()?);
            (arrow == "->").then(|| (name.to_string(), old.to_string(), new.to_string()))
        })
        .collect()
}

pub fn installed() -> Result<HashMap<String, String>, String> {
    let out = run("pacman", &["-Q"], &[])?;
    Ok(stdout(&out)
        .lines()
        .filter_map(|l| {
            let (n, v) = l.split_once(' ')?;
            Some((n.to_string(), v.trim().to_string()))
        })
        .collect())
}

/// Packages from no sync repo: the AUR and local builds.
pub fn foreign() -> Result<Vec<String>, String> {
    let out = run("pacman", &["-Qmq"], &[])?;
    Ok(stdout(&out).lines().map(str::to_string).filter(|s| !s.is_empty()).collect())
}

#[derive(Default)]
pub struct Plan {
    pub pkgs: Vec<Pkg>,
    pub held: Vec<String>,
    /// `(installed, replacement)` pairs that pacman asks about.
    pub replaces: Vec<(String, String)>,
    pub error: Option<String>,
}

/// The full transaction of `pacman -Syu`: upgrades, new dependencies and replacements.
/// `--print` makes pacman list it without running it.
pub fn plan(db: &TempDb, local: &HashMap<String, String>) -> Plan {
    let args = ["-Sup", "--dbpath", db.path.as_str(), "--print-format", "%r %n %v %s", "--noconfirm"];
    let out = match run("pacman", &args, &[]) {
        Ok(o) => o,
        Err(e) => return fallback(db, local, e),
    };
    let mut plan = parse_plan(&stdout(&out), &stderr(&out), local);
    if !out.status.success() {
        let err = plan.error.take().unwrap_or_else(|| stderr(&out));
        let mut fb = fallback(db, local, err);
        fb.held = plan.held;
        fb.replaces = plan.replaces;
        return fb;
    }
    plan
}

fn fallback(db: &TempDb, local: &HashMap<String, String>, error: String) -> Plan {
    let pkgs = db
        .listed
        .iter()
        .map(|(n, old, new)| Pkg::new(n, "", Some(local.get(n).map_or(old.as_str(), String::as_str)), new))
        .collect();
    Plan { pkgs, error: Some(error), ..Plan::default() }
}

fn parse_plan(out: &str, err: &str, local: &HashMap<String, String>) -> Plan {
    let mut plan = Plan::default();
    let mut errors = Vec::new();
    for line in out.lines().chain(err.lines()) {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("warning: ") {
            // warning: linux: ignoring package upgrade (7.2.14-1 => 7.3.6-1)
            if let Some((name, _)) = rest.split_once(": ignoring package upgrade") {
                plan.held.push(name.to_string());
            }
            continue;
        }
        if let Some(q) = line.strip_prefix(":: Replace ") {
            // :: Replace foo with extra/bar? [Y/n]
            if let Some((old, new)) = q.split_once(" with ") {
                let new = new.split(['?', ' ']).next().unwrap_or("");
                let new = new.rsplit('/').next().unwrap_or(new);
                plan.replaces.push((old.to_string(), new.to_string()));
            }
            continue;
        }
        if line.starts_with("error:") || (line.starts_with("::") && !errors.is_empty()) {
            errors.push(line.trim_start_matches("error: ").trim_start_matches(":: ").to_string());
            continue;
        }
        let f: Vec<&str> = line.split(' ').collect();
        if f.len() != 4 || f[0].contains(':') {
            continue;
        }
        let (repo, name, new) = (f[0], f[1], f[2]);
        let old = local.get(name).map(String::as_str);
        if old == Some(new) {
            continue;
        }
        let mut p = Pkg::new(name, repo, old, new);
        p.download = f[3].parse().unwrap_or(0);
        plan.pkgs.push(p);
    }
    if !errors.is_empty() {
        plan.error = Some(errors.join("\n"));
    }
    plan
}

/// `pacman -Si` / `-Qii` output as blocks of `key: [values]`. Continued lines add values.
pub fn blocks(text: &str) -> Vec<HashMap<String, Vec<String>>> {
    let mut out = Vec::new();
    let mut cur: HashMap<String, Vec<String>> = HashMap::new();
    let mut last = String::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            continue;
        }
        if line.starts_with(' ') {
            cur.entry(last.clone()).or_default().push(line.trim().to_string());
            continue;
        }
        if let Some((k, v)) = line.split_once(" : ") {
            last = k.trim().to_string();
            cur.insert(last.clone(), vec![v.trim().to_string()]);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn first(b: &HashMap<String, Vec<String>>, k: &str) -> String {
    b.get(k).and_then(|v| v.first()).cloned().unwrap_or_default()
}

/// A list field like `Required By : a  b  c`. `None` is pacman's word for empty.
pub fn list(b: &HashMap<String, Vec<String>>, k: &str) -> Vec<String> {
    b.get(k)
        .map(|v| v.iter().flat_map(|l| l.split_whitespace()).filter(|s| *s != "None").map(str::to_string).collect())
        .unwrap_or_default()
}

pub struct SyncInfo {
    pub repo: String,
    pub desc: String,
    pub download: u64,
    pub size: u64,
    pub replaces: Vec<String>,
    pub provides: Vec<String>,
}

pub fn sync_info(db: &TempDb, names: &[&str]) -> HashMap<String, SyncInfo> {
    let mut map = HashMap::new();
    if names.is_empty() {
        return map;
    }
    let mut args = vec!["-Si", "--dbpath", db.path.as_str()];
    args.extend_from_slice(names);
    let Ok(out) = run("pacman", &args, &[]) else { return map };
    for b in blocks(&stdout(&out)) {
        let name = first(&b, "Name");
        // A name in two repos prints two blocks. Pacman installs from the first.
        map.entry(name).or_insert_with(|| SyncInfo {
            repo: first(&b, "Repository"),
            desc: first(&b, "Description"),
            download: format::parse_size(&first(&b, "Download Size")),
            size: format::parse_size(&first(&b, "Installed Size")),
            replaces: list(&b, "Replaces"),
            provides: list(&b, "Provides"),
        });
    }
    map
}

pub struct LocalInfo {
    pub size: u64,
    pub explicit: bool,
    pub required_by: Vec<String>,
    pub modified: Vec<String>,
    pub provides: Vec<String>,
}

pub fn local_info(names: &[&str]) -> HashMap<String, LocalInfo> {
    let mut map = HashMap::new();
    if names.is_empty() {
        return map;
    }
    let mut args = vec!["-Qii"];
    args.extend_from_slice(names);
    let Ok(out) = run("pacman", &args, &[]) else { return map };
    for b in blocks(&stdout(&out)) {
        let modified = b
            .get("Backup Files")
            .map(|v| v.iter().filter_map(|l| modified_path(l)).collect())
            .unwrap_or_default();
        map.insert(
            first(&b, "Name"),
            LocalInfo {
                size: format::parse_size(&first(&b, "Installed Size")),
                explicit: first(&b, "Install Reason").starts_with("Explicitly"),
                required_by: list(&b, "Required By"),
                modified,
                provides: list(&b, "Provides"),
            },
        );
    }
    map
}

/// `(provide, package)` for every installed package that provides a shared library.
pub fn library_provides() -> Vec<(String, String)> {
    let Ok(out) = run("pacman", &["-Qi"], &[]) else { return Vec::new() };
    blocks(&stdout(&out))
        .iter()
        .flat_map(|b| {
            let name = first(b, "Name");
            list(b, "Provides").into_iter().filter(|p| p.contains(".so")).map(move |p| (p, name.clone()))
        })
        .collect()
}

/// `/etc/x [modified]` in pacman 7, `MODIFIED\t/etc/x` in older versions.
fn modified_path(line: &str) -> Option<String> {
    if let Some(p) = line.strip_suffix(" [modified]") {
        return Some(p.trim().to_string());
    }
    line.strip_prefix("MODIFIED").map(|p| p.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_lines() {
        let local: HashMap<String, String> =
            [("glibc", "2.44-1"), ("vlc", "3.0.24-1"), ("old-tool", "1.0-1")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        let out = "core glibc 2.45-1 10882312\nextra vlc-plugin-ffmpeg 4.0.0-1 77000\n";
        let err = "warning: linux: ignoring package upgrade (7.2-1 => 7.3-1)\n:: Replace old-tool with extra/new-tool? [Y/n]\n";
        let plan = parse_plan(out, err, &local);
        assert_eq!(plan.pkgs.len(), 2);
        assert_eq!(plan.pkgs[0].old.as_deref(), Some("2.44-1"));
        assert_eq!(plan.pkgs[0].download, 10_882_312);
        assert_eq!(plan.pkgs[0].repo, "core");
        assert!(plan.pkgs[1].old.is_none());
        assert_eq!(plan.held, ["linux"]);
        assert_eq!(plan.replaces, [("old-tool".to_string(), "new-tool".to_string())]);
        assert!(plan.error.is_none());
    }

    #[test]
    fn plan_errors_are_kept() {
        let err = "error: failed to prepare transaction (conflicting dependencies)\n:: foo and bar are in conflict\n";
        let plan = parse_plan("", err, &HashMap::new());
        assert_eq!(plan.error.as_deref(), Some("failed to prepare transaction (conflicting dependencies)\nfoo and bar are in conflict"));
    }

    #[test]
    fn info_blocks() {
        let text = "Name            : pacman\nRequired By     : base  yay\nBackup Files    : /etc/pacman.conf [unmodified]\n                  /etc/makepkg.conf.d/fortran.conf [modified]\nInstall Reason  : Explicitly installed\nInstalled Size  : 4.50 MiB\n\nName : other\n";
        let b = blocks(text);
        assert_eq!(b.len(), 2);
        assert_eq!(list(&b[0], "Required By"), ["base", "yay"]);
        let modified: Vec<String> = b[0]["Backup Files"].iter().filter_map(|l| modified_path(l)).collect();
        assert_eq!(modified, ["/etc/makepkg.conf.d/fortran.conf"]);
        assert_eq!(list(&b[1], "Required By"), Vec::<String>::new());
    }

    #[test]
    fn checkupdates_lines() {
        let l = parse_listed("ada 4.0.0-1 -> 4.1.1-1\nnoise\n");
        assert_eq!(l, [("ada".to_string(), "4.0.0-1".to_string(), "4.1.1-1".to_string())]);
    }
}
