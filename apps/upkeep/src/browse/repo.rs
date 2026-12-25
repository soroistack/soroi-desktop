//! Reads the repos and the installed packages from the pacman databases. Every call is read-only.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::UNIX_EPOCH;

use super::{Details, Found};
use crate::check::pacman::{blocks, first, list, run, stdout};
use crate::format;

const SYSTEM_DB: &str = "/var/lib/pacman";

/// Every repo package in memory, so a search needs no pacman process.
pub struct Index {
    /// The output of `pacman -Si`, with a stamp on the first line.
    text: String,
    pkgs: Vec<Entry>,
    /// Name to version of the installed packages that no repo has: from the AUR, or built here.
    pub foreign: HashMap<String, String>,
}

struct Entry {
    found: Found,
    /// Lower case name, description, groups and provides: the fields `pacman -Ss` searches.
    hay: String,
    /// Where the package's block is in `Index::text`.
    start: usize,
    end: usize,
}

impl Index {
    /// `installed` is name to version.
    fn parse(text: String, installed: HashMap<String, String>) -> Index {
        let mut foreign = installed.clone();
        let mut pkgs = Vec::new();
        let mut start = 0;
        for block in text.split("\n\n") {
            let end = start + block.len();
            if let Some((mut found, hay)) = entry(block) {
                found.installed = installed.get(&found.name).cloned();
                foreign.remove(&found.name);
                pkgs.push(Entry { found, hay, start, end });
            }
            start = end + 2;
        }
        Index { text, pkgs, foreign }
    }

    /// The packages that match every word.
    pub fn search(&self, words: &[String]) -> Vec<Found> {
        self.pkgs.iter().filter(|e| words.iter().all(|w| e.hay.contains(w.as_str()))).map(|e| e.found.clone()).collect()
    }

    /// Name to repo. A name in two repos keeps the first, like pacman.
    fn repos(&self) -> HashMap<&str, &str> {
        self.pkgs.iter().rev().map(|e| (e.found.name.as_str(), e.found.repo.as_str())).collect()
    }
}

fn entry(block: &str) -> Option<(Found, String)> {
    let (mut repo, mut name, mut version, mut desc, mut hay) = ("", "", "", "", String::new());
    for line in block.lines() {
        let Some((k, v)) = line.split_once(" : ") else { continue };
        match k.trim_end() {
            "Repository" => repo = v,
            "Name" => name = v,
            "Version" => version = v,
            "Description" => desc = v,
            "Groups" | "Provides" if v != "None" => {
                for p in v.split_whitespace() {
                    hay.push('\n');
                    hay.push_str(p.split(['=', '<', '>']).next().unwrap_or(p));
                }
            }
            _ => {}
        }
    }
    if repo.is_empty() || name.is_empty() {
        return None;
    }
    let mut f = Found::new(name, repo, version);
    f.desc = desc.to_string();
    Some((f, format!("{name}\n{desc}{hay}").to_lowercase()))
}

fn cache_file() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("upkeep/repos")
}

/// The saved copy from the last check, which opens in a few milliseconds. The first run reads the system database.
pub fn index() -> Result<Index, String> {
    let text = std::fs::read_to_string(cache_file()).or_else(|_| save_index(SYSTEM_DB))?;
    Ok(Index::parse(text, local_dirs()?.filter_map(|p| name_version(p.file_name()?.to_str()?)).collect()))
}

/// One folder per installed package, like `acl-2.4.0-1`.
fn local_dirs() -> Result<impl Iterator<Item = PathBuf>, String> {
    let dir = format!("{SYSTEM_DB}/local");
    let rd = std::fs::read_dir(&dir).map_err(|e| format!("cannot read {dir}: {e}"))?;
    Ok(rd.flatten().map(|e| e.path()))
}

fn name_version(dir: &str) -> Option<(String, String)> {
    let (rel, _) = dir.rmatch_indices('-').nth(1)?;
    Some((dir[..rel].to_string(), dir[rel + 1..].to_string()))
}

/// Reads every package of the sync databases in `db` and saves the text for the next start.
/// `pacman -Si` takes seconds on a busy machine, so it runs only when a database changed.
pub fn save_index(db: &str) -> Result<String, String> {
    let file = cache_file();
    let stamp = stamp(db);
    if let Ok(old) = std::fs::read_to_string(&file)
        && old.lines().next() == Some(stamp.as_str())
    {
        return Ok(old);
    }
    let out = run("pacman", &["-Si", "--dbpath", db], &[])?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().trim_start_matches("error: ").to_string());
    }
    let text = format!("{stamp}\n\n{}", stdout(&out));
    // The rename keeps a reader from seeing half a file. Without the cache, the next start is only slower.
    let part = file.with_extension(std::process::id().to_string());
    let _ = std::fs::create_dir_all(file.parent().unwrap_or(&file))
        .and_then(|()| std::fs::write(&part, &text))
        .and_then(|()| std::fs::rename(&part, &file));
    Ok(text)
}

/// Name, size and time of each sync database.
fn stamp(db: &str) -> String {
    let mut files: Vec<String> = std::fs::read_dir(format!("{db}/sync"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "db"))
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            let t = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs();
            Some(format!("{} {} {t}", e.file_name().to_string_lossy(), m.len()))
        })
        .collect();
    files.sort();
    format!("# {}", files.join(" "))
}

/// Every installed package with the repo it came from, sorted by name. Packages from no repo get `aur`.
/// `pacman -Qi` also works out what requires each package, so reading the files is much faster.
pub fn installed(index: &Index) -> Result<Vec<Found>, String> {
    let repos = index.repos();
    let mut v: Vec<Found> = local_dirs()?
        .filter_map(|p| std::fs::read_to_string(p.join("desc")).ok())
        .filter_map(|text| parse_local(&text, &repos))
        .collect();
    v.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(v)
}

/// One `desc` file: a `%KEY%` line, then its values, then an empty line.
fn parse_local(text: &str, repos: &HashMap<&str, &str>) -> Option<Found> {
    let mut lines = text.lines();
    let mut map = HashMap::new();
    while let Some(k) = lines.next() {
        if k.starts_with('%') {
            map.insert(k, lines.next().unwrap_or_default());
        }
    }
    let name = *map.get("%NAME%")?;
    let version = *map.get("%VERSION%")?;
    let mut f = Found::new(name, repos.get(name).unwrap_or(&"aur"), version);
    f.installed = Some(version.to_string());
    f.desc = map.get("%DESC%").unwrap_or(&"").to_string();
    f.size = map.get("%SIZE%").and_then(|s| s.parse().ok()).unwrap_or(0);
    // Pacman writes the reason only for dependencies.
    f.explicit = !map.contains_key("%REASON%");
    Some(f)
}

/// What the repo offers.
pub fn sync_details(f: &Found, index: Option<&Index>, d: &mut Details) {
    let Some(index) = index else { return };
    let entry = index.pkgs.iter().find(|e| e.found.name == f.name && e.found.repo == f.repo);
    let Some(b) = entry.and_then(|e| blocks(&index.text[e.start..e.end]).into_iter().next()) else {
        d.note = Some(format!("{} is not in the package database. Upgrade, then search again.", f.key()));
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

    const SI: &str = "\
# core.db 1 2

Repository      : core
Name            : acl
Version         : 2.4.0-1
Description     : Access control list utilities
Groups          : None
Provides        : libacl.so=1-64
Depends On      : glibc
Optional Deps   : foo: for bar
                  baz

Repository      : extra
Name            : browserpass-firefox
Version         : 3.13.0-1
Description     : Firefox extension for Browserpass
Groups          : firefox-addons
Provides        : None
Depends On      : None

Repository      : extra-testing
Name            : acl
Version         : 2.5.0-1
Description     : Access control list utilities
Groups          : None
Provides        : None
";

    #[test]
    fn searches_the_fields_pacman_searches() {
        let index = Index::parse(SI.into(), ["acl-2.3.0-1", "own-tool-1:1-1"].into_iter().filter_map(name_version).collect());
        let find = |q: &str| -> Vec<String> { index.search(&super::super::words(q)).iter().map(Found::key).collect() };
        assert_eq!(find("ACL"), ["core/acl", "extra-testing/acl"]);
        assert_eq!(find("libacl.so"), ["core/acl"]);
        assert_eq!(find("addons extension"), ["extra/browserpass-firefox"]);
        assert!(find("none").is_empty());
        assert_eq!(index.search(&["acl".into()])[0].installed.as_deref(), Some("2.3.0-1"));
        assert_eq!(index.foreign, HashMap::from([("own-tool".to_string(), "1:1-1".to_string())]));

        let mut d = Details::default();
        sync_details(&Found::new("acl", "core", "2.4.0-1"), Some(&index), &mut d);
        assert_eq!(d.depends, ["glibc"]);
    }

    #[test]
    fn local_desc_files() {
        let index = Index::parse(SI.into(), HashMap::new());
        let text = "%NAME%\nacl\n\n%VERSION%\n2.3.0-1\n\n%DESC%\nAccess control\n\n%SIZE%\n353496\n\n%REASON%\n1\n\n%DEPENDS%\nglibc\nfoo\n";
        let f = parse_local(text, &index.repos()).unwrap();
        assert_eq!((f.repo.as_str(), f.installed.as_deref(), f.size, f.explicit), ("core", Some("2.3.0-1"), 353496, false));
        let own = parse_local("%NAME%\nown\n\n%VERSION%\n1-1\n", &index.repos()).unwrap();
        assert_eq!((own.repo.as_str(), own.explicit), ("aur", true));
    }
}
