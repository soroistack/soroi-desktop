//! "Add host": appends a Host block to ~/.ssh/config. Gangway never rewrites lines that are already there.

use std::io::Write;
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub name: String,
    pub address: String,
    pub user: String,
    pub port: String,
    pub key: String,
    pub note: String,
}

impl Draft {
    /// The first problem, in the order of the fields.
    pub fn check(&self, taken: &[String]) -> Result<(), String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Give the host a name".into());
        }
        if name.contains(|c: char| c.is_whitespace() || "*?!#\"".contains(c)) {
            return Err("The name cannot hold spaces or * ? ! # \"".into());
        }
        if taken.iter().any(|t| t.eq_ignore_ascii_case(name)) {
            return Err(format!("{name} is already in the config"));
        }
        if self.address.trim().is_empty() {
            return Err("Add the address: a domain or an IP".into());
        }
        if self.address.trim().contains(char::is_whitespace) || self.user.trim().contains(char::is_whitespace) {
            return Err("The address and user cannot hold spaces".into());
        }
        if !self.port.trim().is_empty() && self.port.trim().parse::<u16>().is_err() {
            return Err("The port is a number up to 65535".into());
        }
        Ok(())
    }

    pub fn block(&self) -> String {
        let mut s = String::new();
        for line in self.note.lines().map(str::trim).filter(|l| !l.is_empty()) {
            s.push_str(&format!("# {line}\n"));
        }
        s.push_str(&format!("Host {}\n", self.name.trim()));
        s.push_str(&format!("    HostName {}\n", self.address.trim()));
        let user = self.user.trim();
        if !user.is_empty() {
            s.push_str(&format!("    User {user}\n"));
        }
        let port = self.port.trim();
        if !port.is_empty() && port != "22" {
            s.push_str(&format!("    Port {port}\n"));
        }
        let key = self.key.trim();
        if !key.is_empty() {
            let key = if key.contains(' ') { format!("\"{key}\"") } else { key.to_string() };
            s.push_str(&format!("    IdentityFile {key}\n"));
        }
        s
    }
}

/// Adds the block at the end, after one blank line. Creates ~/.ssh and the file with private modes.
pub fn append(path: &Path, d: &Draft) -> Result<(), String> {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    if let Some(dir) = path.parent().filter(|d| !d.exists()) {
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).map_err(|e| e.to_string())?;
    }
    let old = std::fs::read_to_string(path).unwrap_or_default();
    let gap = match (old.is_empty(), old.ends_with("\n\n"), old.ends_with('\n')) {
        (true, _, _) | (_, true, _) => "",
        (_, _, true) => "\n",
        _ => "\n\n",
    };
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    f.write_all(format!("{gap}{}", d.block()).as_bytes()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft() -> Draft {
        Draft {
            name: "web".into(),
            address: "10.0.0.5".into(),
            user: "deploy".into(),
            port: "2222".into(),
            key: "~/.ssh/web".into(),
            note: "Main site".into(),
        }
    }

    #[test]
    fn checks() {
        assert!(draft().check(&[]).is_ok());
        assert!(draft().check(&["WEB".into()]).unwrap_err().contains("already"));
        assert!(Draft { name: "a b".into(), ..draft() }.check(&[]).is_err());
        assert!(Draft { port: "99999".into(), ..draft() }.check(&[]).is_err());
        assert!(Draft { address: " ".into(), ..draft() }.check(&[]).is_err());
    }

    #[test]
    fn appends_a_block_the_parser_reads_back() {
        let dir = std::env::temp_dir().join(format!("gangway-add-{}", std::process::id()));
        let path = dir.join("ssh").join("config");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "Host old\n  HostName 1.2.3.4").unwrap();
        append(&path, &draft()).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("Host old\n  HostName 1.2.3.4\n\n# Main site\nHost web\n"), "{text}");
        let c = crate::config::Config::load_from(&path);
        let r = c.resolve("web");
        assert_eq!((r.get("hostname"), r.get("port"), r.get("user")), (Some("10.0.0.5"), Some("2222"), Some("deploy")));
        assert_eq!(c.aliases()[1].1.note, "Main site");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
