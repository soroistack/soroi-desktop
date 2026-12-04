//! Reads ~/.ssh/config the way OpenSSH does: Host blocks, Include, wildcards, and the first value wins.

use std::path::{Path, PathBuf};

/// Includes deeper than this are a loop.
const MAX_DEPTH: usize = 16;

/// Options that may appear many times. Every value counts, not only the first.
const MANY: [&str; 8] = [
    "identityfile",
    "certificatefile",
    "localforward",
    "remoteforward",
    "dynamicforward",
    "sendenv",
    "setenv",
    "include",
];

#[derive(Clone, Debug, PartialEq)]
pub struct Opt {
    /// The keyword as written, for display.
    pub key: String,
    pub value: String,
}

#[derive(Clone, Debug, Default)]
pub struct Block {
    /// Empty for the lines before the first Host: they apply to every host.
    pub patterns: Vec<String>,
    /// A Match block. Its conditions need ssh itself, so Gangway skips it.
    pub is_match: bool,
    pub opts: Vec<Opt>,
    pub file: PathBuf,
    pub line: usize,
    /// The comment lines right above the Host line.
    pub note: String,
}

#[derive(Clone, Debug, Default)]
pub struct Config {
    pub blocks: Vec<Block>,
    /// The main file, where new hosts go.
    pub path: PathBuf,
    /// Files that could not be read, with the reason.
    pub problems: Vec<String>,
}

/// One host as ssh sees it after all blocks that match it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Resolved {
    /// Option keys in lower case, in the order they first matched.
    pub opts: Vec<Opt>,
}

impl Resolved {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.opts.iter().find(|o| o.key.eq_ignore_ascii_case(key)).map(|o| o.value.as_str())
    }

    pub fn all(&self, key: &str) -> Vec<&str> {
        self.opts.iter().filter(|o| o.key.eq_ignore_ascii_case(key)).map(|o| o.value.as_str()).collect()
    }

    /// `none` turns an option off in ssh_config.
    pub fn set(&self, key: &str) -> Option<&str> {
        self.get(key).filter(|v| !v.eq_ignore_ascii_case("none"))
    }
}

pub fn default_path() -> PathBuf {
    dirs::home_dir().unwrap_or_default().join(".ssh").join("config")
}

impl Config {
    pub fn load() -> Config {
        Config::load_from(&default_path())
    }

    pub fn load_from(path: &Path) -> Config {
        let mut c = Config { path: path.to_path_buf(), ..Default::default() };
        c.blocks.push(Block { file: path.to_path_buf(), ..Default::default() });
        match std::fs::read_to_string(path) {
            Ok(text) => c.parse(&text, path, 0),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => c.problems.push(format!("{}: {e}", path.display())),
        }
        c
    }

    #[cfg(test)]
    pub fn from_text(text: &str) -> Config {
        let path = PathBuf::from("/test/config");
        let mut c = Config { path: path.clone(), ..Default::default() };
        c.blocks.push(Block { file: path.clone(), ..Default::default() });
        c.parse(text, &path, 0);
        c
    }

    fn parse(&mut self, text: &str, file: &Path, depth: usize) {
        let mut note: Vec<String> = Vec::new();
        for (i, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() {
                note.clear();
                continue;
            }
            if let Some(c) = line.strip_prefix('#') {
                note.push(c.trim().to_string());
                continue;
            }
            let Some((key, value)) = split(line) else { continue };
            let lower = key.to_ascii_lowercase();
            match lower.as_str() {
                "host" | "match" => {
                    let is_match = lower == "match";
                    let patterns = if is_match { Vec::new() } else { words(&value) };
                    let all = is_match && value.trim().eq_ignore_ascii_case("all");
                    self.blocks.push(Block {
                        patterns: if all { vec!["*".into()] } else { patterns },
                        is_match: is_match && !all,
                        opts: Vec::new(),
                        file: file.to_path_buf(),
                        line: i + 1,
                        note: note.join(" ").trim().to_string(),
                    });
                }
                "include" => {
                    for path in words(&value).iter().flat_map(|w| expand(w)) {
                        if depth >= MAX_DEPTH {
                            self.problems.push(format!("{}: Include goes too deep", path.display()));
                            break;
                        }
                        match std::fs::read_to_string(&path) {
                            Ok(t) => self.parse(&t, &path, depth + 1),
                            Err(e) => self.problems.push(format!("{}: {e}", path.display())),
                        }
                    }
                }
                _ => {
                    if let Some(b) = self.blocks.last_mut() {
                        b.opts.push(Opt { key, value });
                    }
                }
            }
            note.clear();
        }
    }

    /// The names you can type after `ssh`: Host patterns without wildcards, in file order.
    pub fn aliases(&self) -> Vec<(String, &Block)> {
        let mut out: Vec<(String, &Block)> = Vec::new();
        for b in self.blocks.iter().filter(|b| !b.is_match) {
            for p in &b.patterns {
                let plain = !p.starts_with('!') && !p.contains(['*', '?']);
                if plain && !out.iter().any(|(a, _)| a == p) {
                    out.push((p.clone(), b));
                }
            }
        }
        out
    }

    /// The options for `host`, as ssh would use them.
    pub fn resolve(&self, host: &str) -> Resolved {
        let mut r = Resolved::default();
        for b in self.blocks.iter().filter(|b| !b.is_match && (b.patterns.is_empty() || matches(&b.patterns, host))) {
            for o in &b.opts {
                let lower = o.key.to_ascii_lowercase();
                let many = MANY.contains(&lower.as_str());
                if many || r.get(&lower).is_none() {
                    r.opts.push(Opt { key: canonical(&o.key), value: o.value.clone() });
                }
            }
        }
        if let Some(h) = r.opts.iter_mut().find(|o| o.key == "HostName") {
            h.value = h.value.replace("%h", host).replace("%%", "%");
        }
        r
    }
}

/// `Key value`, `Key=value` or `Key = value`. Quotes around the value go.
fn split(line: &str) -> Option<(String, String)> {
    let end = line.find(|c: char| c.is_whitespace() || c == '=')?;
    let key = line[..end].to_string();
    let rest = line[end..].trim_start();
    let rest = rest.strip_prefix('=').unwrap_or(rest).trim();
    if key.is_empty() || rest.is_empty() {
        return None;
    }
    let value = if rest.len() >= 2 && rest.starts_with('"') && rest.ends_with('"') && !rest[1..].contains("\" ") {
        rest[1..rest.len() - 1].to_string()
    } else {
        rest.to_string()
    };
    Some((key, value))
}

/// Space-separated words. A word in double quotes may hold spaces.
pub fn words(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for c in s.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// A Host line matches when one plain pattern matches and no `!` pattern does.
pub fn matches(patterns: &[String], host: &str) -> bool {
    let mut hit = false;
    for p in patterns {
        let p = p.as_str();
        if let Some(neg) = p.strip_prefix('!') {
            if glob(neg, host) {
                return false;
            }
        } else if glob(p, host) {
            hit = true;
        }
    }
    hit
}

/// `*` and `?` wildcards, without case, as ssh matches host names.
pub fn glob(pattern: &str, s: &str) -> bool {
    fn go(p: &[u8], s: &[u8]) -> bool {
        match (p.first(), s.first()) {
            (None, None) => true,
            (Some(b'*'), _) => go(&p[1..], s) || (!s.is_empty() && go(p, &s[1..])),
            (Some(b'?'), Some(_)) => go(&p[1..], &s[1..]),
            (Some(a), Some(b)) if a.eq_ignore_ascii_case(b) => go(&p[1..], &s[1..]),
            _ => false,
        }
    }
    go(pattern.as_bytes(), s.as_bytes())
}

/// Include paths start in ~/.ssh. A `*` in the file name reads every match, sorted.
fn expand(word: &str) -> Vec<PathBuf> {
    let home = dirs::home_dir().unwrap_or_default();
    let path = if let Some(rest) = word.strip_prefix("~/") {
        home.join(rest)
    } else if word.starts_with('/') {
        PathBuf::from(word)
    } else {
        home.join(".ssh").join(word)
    };
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if !name.contains(['*', '?']) {
        return vec![path];
    }
    let Some(dir) = path.parent() else { return Vec::new() };
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter(|e| glob(&name, &e.file_name().to_string_lossy()))
        .map(|e| e.path())
        .collect();
    found.sort();
    found
}

/// The usual spelling of the keywords Gangway shows, so `hostname` reads `HostName`.
fn canonical(key: &str) -> String {
    const KNOWN: [&str; 24] = [
        "HostName",
        "User",
        "Port",
        "IdentityFile",
        "IdentitiesOnly",
        "IdentityAgent",
        "ProxyJump",
        "ProxyCommand",
        "ForwardAgent",
        "LocalForward",
        "RemoteForward",
        "DynamicForward",
        "RemoteCommand",
        "RequestTTY",
        "ServerAliveInterval",
        "ServerAliveCountMax",
        "ConnectTimeout",
        "StrictHostKeyChecking",
        "UserKnownHostsFile",
        "ControlMaster",
        "ControlPath",
        "ControlPersist",
        "SetEnv",
        "SendEnv",
    ];
    KNOWN.iter().find(|k| k.eq_ignore_ascii_case(key)).map_or(key.to_string(), |k| k.to_string())
}

/// `~/` in a path option becomes the home folder.
pub fn expand_home(s: &str) -> PathBuf {
    match s.strip_prefix("~/") {
        Some(rest) => dirs::home_dir().unwrap_or_default().join(rest),
        None => PathBuf::from(s),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
# Connect using wishlist

User everyone
# The main box
Host web web-alias
    HostName 10.0.0.5
    Port=2222
    IdentityFile ~/.ssh/a

Host db
  Hostname \"db.example.com\"

Host *.internal !secret.internal
  User intern
  ProxyJump bastion

Host *
  User fallback
  IdentityFile ~/.ssh/b
  ServerAliveInterval 30
Match exec \"true\"
  User never
";

    #[test]
    fn aliases_skip_wildcards_and_keep_file_order() {
        let c = Config::from_text(SAMPLE);
        let names: Vec<String> = c.aliases().into_iter().map(|(a, _)| a).collect();
        assert_eq!(names, ["web", "web-alias", "db"]);
        let (_, web) = &c.aliases()[0];
        assert_eq!(web.note, "The main box");
        assert_eq!(web.line, 5);
        let (_, db) = &c.aliases()[2];
        assert_eq!(db.note, "");
    }

    #[test]
    fn first_value_wins_and_lists_add_up() {
        let c = Config::from_text(SAMPLE);
        let r = c.resolve("web");
        assert_eq!(r.get("hostname"), Some("10.0.0.5"));
        assert_eq!(r.get("port"), Some("2222"));
        assert_eq!(r.get("user"), Some("everyone"));
        assert_eq!(r.all("identityfile"), ["~/.ssh/a", "~/.ssh/b"]);
        assert_eq!(r.get("ServerAliveInterval"), Some("30"));
        assert_eq!(c.resolve("db").get("HostName"), Some("db.example.com"));
    }

    #[test]
    fn negated_patterns_and_match_blocks() {
        let c = Config::from_text("Host *.internal !secret.internal\n User intern\nMatch host x\n User m\n");
        assert_eq!(c.resolve("a.internal").get("user"), Some("intern"));
        assert_eq!(c.resolve("secret.internal").get("user"), None);
        assert_eq!(c.resolve("x").get("user"), None);
    }

    #[test]
    fn host_name_tokens() {
        let c = Config::from_text("Host *.lan\n HostName %h.example.org\n");
        assert_eq!(c.resolve("pi.lan").get("hostname"), Some("pi.lan.example.org"));
    }

    #[test]
    fn globs() {
        assert!(glob("*.example.com", "a.EXAMPLE.com"));
        assert!(glob("db-?", "db-1"));
        assert!(!glob("db-?", "db-10"));
        assert!(glob("*", ""));
    }

    #[test]
    fn includes_read_other_files() {
        let dir = std::env::temp_dir().join(format!("gangway-inc-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("conf.d")).unwrap();
        std::fs::write(dir.join("conf.d/one"), "Host one\n HostName 1.1.1.1\n").unwrap();
        std::fs::write(dir.join("conf.d/two"), "Host two\n HostName 2.2.2.2\n").unwrap();
        let main = dir.join("config");
        std::fs::write(&main, format!("Include {}/conf.d/*\nHost three\n", dir.display())).unwrap();
        let c = Config::load_from(&main);
        let names: Vec<String> = c.aliases().into_iter().map(|(a, _)| a).collect();
        assert_eq!(names, ["one", "two", "three"]);
        assert_eq!(c.resolve("two").get("hostname"), Some("2.2.2.2"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn words_keep_quoted_spaces() {
        assert_eq!(words("a \"b c\" d"), ["a", "b c", "d"]);
    }
}
