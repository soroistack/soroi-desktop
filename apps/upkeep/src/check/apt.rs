//! Reads apt and dpkg. Every call is read-only: the package lists refresh into a folder of Upkeep's own,
//! so the system lists stay as they are, like `checkupdates` does for pacman.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::Pkg;
use super::pacman::{run, stdout};
use crate::date;

const SYSTEM_LISTS: &str = "/var/lib/apt/lists";

/// The package lists apt reads: a fresh private copy, or the system lists from the last `apt update`.
pub struct Lists {
    pub dir: String,
    cache: Option<String>,
}

impl Lists {
    pub fn system() -> Lists {
        Lists { dir: SYSTEM_LISTS.into(), cache: None }
    }

    /// `-o` options that point apt at these lists. A private copy also gets its own cache and no lock.
    fn opts(&self) -> Vec<String> {
        let mut v = vec!["-o".to_string(), format!("Dir::State::Lists={}", self.dir)];
        if let Some(c) = &self.cache {
            v.extend(["-o".to_string(), format!("Dir::Cache={c}"), "-o".into(), "Debug::NoLocking=1".into()]);
        }
        v
    }
}

fn apt(prog: &str, lists: &Lists, args: &[&str]) -> Result<std::process::Output, String> {
    let opts = lists.opts();
    let mut all: Vec<&str> = opts.iter().map(String::as_str).collect();
    all.extend_from_slice(args);
    run(prog, &all, &[])
}

fn private_dir() -> PathBuf {
    let base = dirs::cache_dir().unwrap_or_else(std::env::temp_dir);
    base.join("upkeep").join("apt")
}

/// Runs `apt-get update` into a private folder. No root is needed: the folder belongs to the user.
/// When it fails, the check reads the system lists and says that they can be old.
pub fn refresh(problems: &mut Vec<String>) -> Lists {
    let base = private_dir();
    let (lists, cache) = (base.join("lists"), base.join("cache"));
    let made = [lists.join("partial"), cache.join("archives").join("partial")].iter().try_for_each(std::fs::create_dir_all);
    if let Err(e) = made {
        problems.push(format!("Cannot make {}: {e}. Upkeep read the lists from the last apt update, which can be old.", base.display()));
        return Lists::system();
    }
    let own = Lists { dir: lists.to_string_lossy().into_owned(), cache: Some(cache.to_string_lossy().into_owned()) };
    let mut args = vec!["update", "-q", "-o", "Acquire::Languages=none"];
    // As root, apt downloads as the _apt user, which cannot write to a folder in root's home.
    if unsafe { libc::geteuid() } == 0 {
        args.extend(["-o", "APT::Sandbox::User=root"]);
    }
    let out = match apt("apt-get", &own, &args) {
        Ok(o) => o,
        Err(e) => {
            problems.push(format!("{e}. Upkeep read the lists from the last apt update, which can be old."));
            return Lists::system();
        }
    };
    let text = format!("{}{}", stdout(&out), String::from_utf8_lossy(&out.stderr));
    // apt-get update exits 0 when a download fails. A private copy without that repo would hide its updates.
    let failed = text.lines().filter_map(|l| l.strip_prefix("E: ").or_else(|| l.strip_prefix("W: "))).find(|l| {
        !l.starts_with("Some index files") && (l.contains("Failed") || l.contains("failed") || l.contains("GPG error") || !out.status.success())
    });
    if !out.status.success() || failed.is_some() {
        let why = failed.unwrap_or("apt-get update failed").split_whitespace().collect::<Vec<_>>().join(" ");
        problems.push(format!("Cannot refresh the package lists: {why}. Upkeep read the lists from the last apt update, which can be old."));
        return Lists::system();
    }
    own
}

/// Suite to the name people know. Debian lists say `oldstable-security`; the codename `bookworm-security` reads better.
/// Ubuntu suites like `noble-updates` already carry the codename.
pub fn suite_label(suite: &str, codename: &str) -> String {
    let base = codename.split('-').next().unwrap_or_default();
    if codename.is_empty() || suite.starts_with(base) { suite.to_string() } else { codename.to_string() }
}

/// Suite to label for every Release file in the lists folder.
pub fn suites(dir: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Ok(rd) = std::fs::read_dir(dir) else { return map };
    let mut files: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with("_InRelease") || n.ends_with("_Release")))
        .collect();
    files.sort();
    for f in files {
        let Ok(text) = std::fs::read_to_string(&f) else { continue };
        let (mut suite, mut codename) = ("", "");
        for l in text.lines() {
            if let Some(v) = l.strip_prefix("Suite:") {
                suite = v.trim();
            } else if let Some(v) = l.strip_prefix("Codename:") {
                codename = v.trim();
            } else if l.starts_with("MD5Sum:") || l.starts_with("SHA256:") {
                break;
            }
        }
        if !suite.is_empty() {
            map.entry(suite.to_string()).or_insert_with(|| suite_label(suite, codename));
        }
    }
    map
}

/// The repo label from labels like `bookworm`, `bookworm-security`. A security fix names the security suite.
fn pick(labels: &[String]) -> String {
    labels.iter().find(|l| l.contains("security")).or(labels.first()).cloned().unwrap_or_default()
}

/// `Debian:12.12/oldstable, Debian-Security:12/oldstable-security` from an `Inst` line.
/// Other origins, like a vendor repo, show by their name.
fn origin_label(rels: &str, suites: &HashMap<String, String>) -> String {
    let labels: Vec<String> = rels
        .split(", ")
        .filter_map(|r| {
            let (origin, archive) = r.trim().rsplit_once('/')?;
            let origin = origin.split(':').next()?;
            Some(if origin.starts_with("Debian") || origin.starts_with("Ubuntu") {
                suites.get(archive).cloned().unwrap_or_else(|| archive.to_string())
            } else {
                origin.to_lowercase().replace(' ', "-")
            })
        })
        .collect();
    pick(&labels)
}

#[derive(Default)]
pub struct Plan {
    pub pkgs: Vec<Pkg>,
    /// `(name, version)` of packages the upgrade removes.
    pub removed: Vec<(String, String)>,
    pub kept: Vec<String>,
    /// Ubuntu rolls some updates out to a share of machines at a time.
    pub phased: Vec<String>,
    pub error: Option<String>,
}

/// The transaction of `apt full-upgrade`, from a simulation. `-s` runs nothing and needs no root.
pub fn plan(lists: &Lists) -> Plan {
    let suites = suites(&lists.dir);
    let out = match apt("apt-get", lists, &["-s", "dist-upgrade"]) {
        Ok(o) => o,
        Err(e) => return fallback(lists, &suites, e),
    };
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    let mut plan = parse_plan(&stdout(&out), &err, &suites);
    if !out.status.success() {
        let e = plan.error.take().unwrap_or_else(|| err.trim().to_string());
        let mut fb = fallback(lists, &suites, e);
        fb.kept = plan.kept;
        fb.phased = plan.phased;
        return fb;
    }
    plan
}

/// When apt cannot plan, the upgradable list still shows what waits.
fn fallback(lists: &Lists, suites: &HashMap<String, String>, error: String) -> Plan {
    let pkgs = apt("apt", lists, &["list", "--upgradable"])
        .map(|o| parse_list(&stdout(&o)))
        .unwrap_or_default()
        .into_iter()
        .filter_map(|l| {
            let old = l.installed.clone()?;
            Some(Pkg::new(&l.name, &l.repo(suites), Some(&old), &l.version))
        })
        .collect();
    Plan { pkgs, error: Some(error), ..Plan::default() }
}

fn parse_plan(out: &str, err: &str, suites: &HashMap<String, String>) -> Plan {
    #[derive(PartialEq)]
    enum Section {
        None,
        Kept,
        Phased,
    }
    let mut plan = Plan::default();
    let mut section = Section::None;
    let mut errors = Vec::new();
    for line in out.lines().chain(err.lines()) {
        if line.starts_with("  ") {
            let names = line.split_whitespace().map(str::to_string);
            match section {
                Section::Kept => plan.kept.extend(names),
                Section::Phased => plan.phased.extend(names),
                Section::None => {}
            }
            continue;
        }
        section = Section::None;
        if line.starts_with("The following") {
            if line.contains("phasing") {
                section = Section::Phased;
            } else if line.contains("kept back") {
                section = Section::Kept;
            }
        } else if let Some(rest) = line.strip_prefix("Inst ") {
            if let Some(p) = parse_inst(rest, suites) {
                plan.pkgs.push(p);
            }
        } else if let Some(rest) = line.strip_prefix("Remv ") {
            let (name, rest) = rest.split_once(' ').unwrap_or((rest, ""));
            let old = rest.strip_prefix('[').and_then(|r| r.split_once(']')).map_or("", |(o, _)| o);
            plan.removed.push((name.to_string(), old.to_string()));
        } else if let Some(e) = line.strip_prefix("E: ") {
            errors.push(e.to_string());
        }
    }
    if !errors.is_empty() {
        plan.error = Some(errors.join("\n"));
    }
    plan
}

/// `libc6 [2.36-9+deb12u7] (2.36-9+deb12u14 Debian:12.12/oldstable [amd64]) []`. A new package has no `[old]`.
fn parse_inst(rest: &str, suites: &HashMap<String, String>) -> Option<Pkg> {
    let (name, rest) = rest.split_once(' ')?;
    let (old, rest) = match rest.strip_prefix('[') {
        Some(r) => {
            let (o, r) = r.split_once(']')?;
            (Some(o), r.trim_start())
        }
        None => (None, rest),
    };
    let inner = rest.strip_prefix('(')?;
    let inner = &inner[..inner.find(')')?];
    let (new, rels) = inner.split_once(' ').unwrap_or((inner, ""));
    let rels = if rels.starts_with('[') { "" } else { rels.rsplit_once(" [").map_or(rels, |(r, _)| r) };
    Some(Pkg::new(name, &origin_label(rels, suites), old, new))
}

/// Blocks of `Key: value` from `apt-cache show`. Continued lines join the value with newlines.
pub fn control(text: &str) -> Vec<HashMap<String, String>> {
    let mut out = Vec::new();
    let mut cur: HashMap<String, String> = HashMap::new();
    let mut last = String::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        } else if line.starts_with([' ', '\t']) {
            if let Some(v) = cur.get_mut(&last) {
                v.push('\n');
                v.push_str(line.trim());
            }
        } else if let Some((k, v)) = line.split_once(':') {
            last = k.to_string();
            cur.insert(last.clone(), v.trim().to_string());
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// The one-line summary of a package, from `Description` or `Description-en`.
pub fn summary(b: &HashMap<String, String>) -> String {
    let d = b.get("Description").or_else(|| b.get("Description-en")).map_or("", String::as_str);
    d.lines().next().unwrap_or_default().to_string()
}

/// `libc6:i386` names the package `libc6`.
pub fn bare(name: &str) -> &str {
    name.split(':').next().unwrap_or(name)
}

/// Fills description, sizes, the install reason and changed config files.
pub fn details(lists: &Lists, pkgs: &mut [Pkg]) {
    if pkgs.is_empty() {
        return;
    }
    let ids: Vec<String> = pkgs.iter().map(|p| format!("{}={}", p.name, p.new)).collect();
    let mut args = vec!["show"];
    args.extend(ids.iter().map(String::as_str));
    let mut shown: HashMap<(String, String), (u64, u64, String)> = HashMap::new();
    if let Ok(out) = apt("apt-cache", lists, &args) {
        for b in control(&stdout(&out)) {
            let get = |k: &str| b.get(k).cloned().unwrap_or_default();
            let size = get("Size").parse().unwrap_or(0);
            let installed = get("Installed-Size").parse::<u64>().unwrap_or(0) * 1024;
            shown.entry((get("Package"), get("Version"))).or_insert((size, installed, summary(&b)));
        }
    }
    let upgrading: Vec<&str> = pkgs.iter().filter(|p| p.old.is_some()).map(|p| p.name.as_str()).collect();
    let local = local_info(&upgrading);
    let manual = manual();
    for p in pkgs.iter_mut() {
        if let Some((size, installed, desc)) = shown.get(&(bare(&p.name).to_string(), p.new.clone())) {
            p.download = *size;
            p.size_new = *installed;
            p.desc = desc.clone();
        }
        if let Some((size, modified)) = local.get(bare(&p.name)) {
            p.size_old = *size;
            p.modified = modified.clone();
        }
        p.explicit = manual.contains(bare(&p.name));
    }
}

/// Installed size and the config files this machine changed, for each name.
fn local_info(names: &[&str]) -> HashMap<String, (u64, Vec<String>)> {
    if names.is_empty() {
        return HashMap::new();
    }
    let mut args = vec!["-W", "-f", "${Package}\t${Installed-Size}\n${Conffiles}\n"];
    args.extend_from_slice(names);
    let Ok(out) = run("dpkg-query", &args, &[]) else { return HashMap::new() };
    let (sizes, conffiles) = parse_local(&stdout(&out));
    let paths: Vec<&str> = conffiles.iter().map(|(_, path, _)| path.as_str()).collect();
    let sums = md5sums(&paths);
    let mut map: HashMap<String, (u64, Vec<String>)> = sizes.into_iter().map(|(n, s)| (n, (s, Vec::new()))).collect();
    for (pkg, path, sum) in conffiles {
        if sums.get(&path).is_some_and(|s| *s != sum)
            && let Some(e) = map.get_mut(&pkg)
        {
            e.1.push(path);
        }
    }
    map
}

/// `(package, path, md5)` of a config file, from the dpkg database.
type Conffile = (String, String, String);

/// `(name, size)` of each package and its conffiles from dpkg-query. Obsolete conffiles do not count.
fn parse_local(text: &str) -> (Vec<(String, u64)>, Vec<Conffile>) {
    let mut sizes = Vec::new();
    let mut conffiles = Vec::new();
    let mut cur = String::new();
    for line in text.lines() {
        if let Some(c) = line.strip_prefix(' ') {
            let f: Vec<&str> = c.split_whitespace().collect();
            if f.len() == 2 && f[0].starts_with('/') && f[1].len() == 32 {
                conffiles.push((cur.clone(), f[0].to_string(), f[1].to_string()));
            }
        } else if let Some((name, size)) = line.split_once('\t') {
            cur = name.to_string();
            sizes.push((cur.clone(), size.trim().parse::<u64>().unwrap_or(0) * 1024));
        }
    }
    (sizes, conffiles)
}

/// Path to md5 for the files that exist and can be read.
fn md5sums(paths: &[&str]) -> HashMap<String, String> {
    let paths: Vec<&str> = paths.iter().copied().filter(|p| Path::new(p).is_file()).collect();
    if paths.is_empty() {
        return HashMap::new();
    }
    let mut args = vec!["--"];
    args.extend_from_slice(&paths);
    let Ok(out) = run("md5sum", &args, &[]) else { return HashMap::new() };
    stdout(&out).lines().filter_map(|l| l.split_once("  ")).map(|(sum, path)| (path.to_string(), sum.to_string())).collect()
}

/// Packages the person installed, not apt as a dependency.
pub fn manual() -> HashSet<String> {
    let Ok(out) = run("apt-mark", &["showmanual"], &[]) else { return HashSet::new() };
    stdout(&out).lines().map(|l| bare(l.trim()).to_string()).filter(|s| !s.is_empty()).collect()
}

/// Packages that `apt-mark hold` keeps at their version.
pub fn held() -> Vec<String> {
    let Ok(out) = run("apt-mark", &["showhold"], &[]) else { return Vec::new() };
    stdout(&out).lines().map(|l| l.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

/// Time of the last apt run that upgraded the system: `apt upgrade`, `full-upgrade`, or unattended-upgrades.
pub fn last_upgrade() -> Option<i64> {
    if let Some(t) = std::fs::read_to_string("/var/log/apt/history.log").ok().and_then(|l| last_upgrade_in(&l)) {
        return Some(t);
    }
    // The log rotates each month. The last rotated copy is gzipped.
    let out = run("zcat", &["/var/log/apt/history.log.1.gz"], &[]).ok()?;
    last_upgrade_in(&stdout(&out))
}

fn last_upgrade_in(log: &str) -> Option<i64> {
    let mut found = None;
    for entry in log.split("\n\n") {
        let field = |k: &str| entry.lines().find_map(|l| l.strip_prefix(k)).map(str::trim);
        let upgraded = field("Upgrade:").is_some();
        let cmd = field("Commandline:").unwrap_or_default();
        if upgraded && cmd.contains("upgrade") {
            found = field("Start-Date:").and_then(date::parse_local).or(found);
        }
    }
    found
}

/// The packages that asked for a restart, when an upgrade after `since` left one pending.
pub fn pending_reboot(since: i64) -> Option<Vec<String>> {
    let asked = std::fs::metadata("/run/reboot-required").ok()?.modified().ok()?;
    if date::unix(asked) < since {
        return None;
    }
    let pkgs = std::fs::read_to_string("/run/reboot-required.pkgs").unwrap_or_default();
    let mut v: Vec<String> = pkgs.lines().map(|l| l.trim().to_string()).filter(|s| !s.is_empty()).collect();
    v.dedup();
    Some(v)
}

/// One line of `apt list`: `bash/oldstable,now 5.2.15-2+b13 amd64 [installed,automatic]`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Listed {
    pub name: String,
    /// Suites that have this version. `now` means the installed copy.
    pub archives: Vec<String>,
    /// The version the repos offer, or the installed one when no repo has a newer one.
    pub version: String,
    pub installed: Option<String>,
    /// Installed, and no repo has it.
    pub local: bool,
}

impl Listed {
    pub fn repo(&self, suites: &HashMap<String, String>) -> String {
        let labels: Vec<String> =
            self.archives.iter().filter(|a| *a != "now").map(|a| suites.get(a).cloned().unwrap_or_else(|| a.clone())).collect();
        if labels.is_empty() { "local".into() } else { pick(&labels) }
    }
}

pub fn parse_list(text: &str) -> Vec<Listed> {
    let mut out: Vec<Listed> = Vec::new();
    for line in text.lines() {
        let mut it = line.split_whitespace();
        let (Some(id), Some(version)) = (it.next(), it.next()) else { continue };
        let Some((name, archives)) = id.split_once('/') else { continue };
        if out.last().is_some_and(|l| l.name == name) {
            continue;
        }
        let mut l = Listed {
            name: name.to_string(),
            archives: archives.split(',').map(str::to_string).collect(),
            version: version.to_string(),
            ..Listed::default()
        };
        let flags = line.split_once('[').map_or("", |(_, f)| f.trim_end().trim_end_matches(']'));
        for f in flags.split(',').map(str::trim) {
            if f == "installed" {
                l.installed = Some(version.to_string());
            } else if f == "local" {
                l.local = true;
            } else if let Some(old) = f.strip_prefix("upgradable from: ") {
                l.installed = Some(old.to_string());
            } else if let Some(new) = f.strip_prefix("upgradable to: ") {
                l.version = new.to_string();
            }
        }
        out.push(l);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn debian_suites() -> HashMap<String, String> {
        [("oldstable", "bookworm"), ("oldstable-security", "bookworm-security"), ("oldstable-updates", "bookworm-updates")]
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    #[test]
    fn suite_labels() {
        assert_eq!(suite_label("oldstable-security", "bookworm-security"), "bookworm-security");
        assert_eq!(suite_label("oldstable", "bookworm"), "bookworm");
        assert_eq!(suite_label("noble-updates", "noble"), "noble-updates");
        assert_eq!(suite_label("stable", ""), "stable");
    }

    #[test]
    fn debian_simulation() {
        let out = "\
Reading package lists...
The following packages will be REMOVED:
  old-tool
The following NEW packages will be installed:
  linux-image-6.1.0-41-amd64
The following packages have been kept back:
  held-thing
The following packages will be upgraded:
  libpam0g libzstd1 linux-image-amd64
3 upgraded, 1 newly installed, 1 to remove and 1 not upgraded.
Remv old-tool [1.0-1]
Inst libpam0g [1.5.2-6+deb12u2] (1.5.2-6+deb12u3 Debian-Security:12/oldstable-security [amd64])
Inst libpam-modules-bin [1.5.2-6+deb12u2] (1.5.2-6+deb12u3 Debian-Security:12/oldstable-security [amd64]) [libpam-modules:amd64 on libpam-modules-bin:amd64] [libpam-modules:amd64 ]
Inst linux-image-6.1.0-41-amd64 (6.1.158-1 Debian:12.12/oldstable, Debian-Security:12/oldstable-security [amd64])
Inst linux-image-amd64 [6.1.153-1] (6.1.158-1 Debian:12.12/oldstable [amd64])
Inst docker-ce [5:28.0.0-1~debian.12~bookworm] (5:28.1.0-1~debian.12~bookworm Docker:bookworm/bookworm [amd64])
Conf libpam0g (1.5.2-6+deb12u3 Debian-Security:12/oldstable-security [amd64])
";
        let plan = parse_plan(out, "", &debian_suites());
        let got: Vec<(&str, &str, Option<&str>, &str)> =
            plan.pkgs.iter().map(|p| (p.name.as_str(), p.repo.as_str(), p.old.as_deref(), p.new.as_str())).collect();
        assert_eq!(
            got,
            [
                ("libpam0g", "bookworm-security", Some("1.5.2-6+deb12u2"), "1.5.2-6+deb12u3"),
                ("libpam-modules-bin", "bookworm-security", Some("1.5.2-6+deb12u2"), "1.5.2-6+deb12u3"),
                ("linux-image-6.1.0-41-amd64", "bookworm-security", None, "6.1.158-1"),
                ("linux-image-amd64", "bookworm", Some("6.1.153-1"), "6.1.158-1"),
                ("docker-ce", "docker", Some("5:28.0.0-1~debian.12~bookworm"), "5:28.1.0-1~debian.12~bookworm"),
            ]
        );
        assert_eq!(plan.removed, [("old-tool".to_string(), "1.0-1".to_string())]);
        assert_eq!(plan.kept, ["held-thing"]);
        assert!(plan.phased.is_empty() && plan.error.is_none());
    }

    #[test]
    fn ubuntu_simulation_with_phasing() {
        let out = "\
The following upgrades have been deferred due to phasing:
  libsystemd0 libudev1
  systemd
The following packages will be upgraded:
  libc6
Inst libc6 [2.39-0ubuntu8.8] (2.39-0ubuntu8.12 Ubuntu:24.04/noble-updates, Ubuntu:24.04/noble-security [amd64])
Inst libssl3t64 [3.0.13-0ubuntu3.15] (3.0.13-0ubuntu3.17 Ubuntu:24.04/noble-updates [amd64])
";
        let plan = parse_plan(out, "", &HashMap::new());
        assert_eq!(plan.phased, ["libsystemd0", "libudev1", "systemd"]);
        assert_eq!(plan.pkgs[0].repo, "noble-security");
        assert_eq!(plan.pkgs[1].repo, "noble-updates");
    }

    #[test]
    fn simulation_errors() {
        let err = "E: Unable to correct problems, you have held broken packages.\n";
        let plan = parse_plan("", err, &HashMap::new());
        assert_eq!(plan.error.as_deref(), Some("Unable to correct problems, you have held broken packages."));
    }

    #[test]
    fn apt_list_lines() {
        let text = "\
Listing...
adduser/oldstable,now 3.134 all [installed,automatic]
libzstd1/oldstable-security 1.5.4+dfsg2-5+deb12u1 amd64 [upgradable from: 1.5.4+dfsg2-5]
apt/noble-updates,noble-security 2.8.4ubuntu0.1 amd64 [upgradable from: 2.8.3]
own-tool/now 1.0 amd64 [installed,local]
vim/oldstable 2:9.0.1378-2+deb12u2 amd64
vim/oldstable 2:9.0.1378-2+deb12u2 i386
";
        let v = parse_list(text);
        assert_eq!(v.len(), 5);
        let s = debian_suites();
        assert_eq!((v[0].repo(&s), v[0].installed.as_deref()), ("bookworm".to_string(), Some("3.134")));
        assert_eq!((v[1].repo(&s), v[1].installed.as_deref(), v[1].version.as_str()), ("bookworm-security".to_string(), Some("1.5.4+dfsg2-5"), "1.5.4+dfsg2-5+deb12u1"));
        assert_eq!(v[2].repo(&HashMap::new()), "noble-security");
        assert!(v[3].local);
        assert_eq!(v[3].repo(&s), "local");
        assert!(v[4].installed.is_none());
    }

    #[test]
    fn control_blocks_and_conffiles() {
        let text = "Package: libc6\nVersion: 2.36-9\nInstalled-Size: 12988\nDescription: GNU C Library: Shared libraries\n Contains the standard libraries.\n\nPackage: bash\nSize: 1000\n";
        let b = control(text);
        assert_eq!(b.len(), 2);
        assert_eq!(summary(&b[0]), "GNU C Library: Shared libraries");
        assert_eq!(b[1]["Size"], "1000");
        let dpkg = "openssh-server\t1960\n /etc/ssh/moduli 0123456789abcdef0123456789abcdef\n /etc/old 0123456789abcdef0123456789abcdef obsolete\nlibc6\t12988\n\n";
        let (sizes, conffiles) = parse_local(dpkg);
        assert_eq!(sizes, [("openssh-server".to_string(), 1960 * 1024), ("libc6".to_string(), 12988 * 1024)]);
        assert_eq!(conffiles.len(), 1);
        assert_eq!(conffiles[0].1, "/etc/ssh/moduli");
    }

    #[test]
    fn history_log() {
        let log = "\
Start-Date: 2026-11-04  21:56:18
Commandline: apt full-upgrade
Upgrade: libc6:amd64 (2.36-9+deb12u7, 2.36-9+deb12u14)
End-Date: 2026-11-04  21:57:00

Start-Date: 2026-11-20  10:00:00
Commandline: apt-get install -y curl
Upgrade: zlib1g:amd64 (1:1.2.13.dfsg-1, 1:1.2.13.dfsg-1+deb12u1)
End-Date: 2026-11-20  10:01:00

Start-Date: 2026-11-22  10:00:00
Commandline: apt full-upgrade
End-Date: 2026-11-22  10:00:05
";
        assert_eq!(last_upgrade_in(log), date::parse_local("2026-11-04  21:56:18"));
        assert!(last_upgrade_in("Start-Date: 2026-11-20  10:00:00\nCommandline: apt install x\n").is_none());
    }
}
