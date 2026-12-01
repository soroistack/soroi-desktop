//! The package manager of this machine: pacman on Arch, apt on Debian and Ubuntu.

use std::sync::OnceLock;

use crate::check::system;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Pacman,
    Apt,
}

static BACKEND: OnceLock<Backend> = OnceLock::new();
static OS: OnceLock<Os> = OnceLock::new();

/// Pacman wins when both exist: an Arch machine with apt installed is still Arch.
pub fn detect() -> Backend {
    if !system::has("pacman") && system::has("apt-get") && system::has("dpkg-query") { Backend::Apt } else { Backend::Pacman }
}

/// The demo shows an Arch upgrade, so it uses pacman words on every machine.
pub fn init(demo: bool) {
    let _ = BACKEND.set(if demo { Backend::Pacman } else { detect() });
}

pub fn get() -> Backend {
    *BACKEND.get_or_init(detect)
}

pub fn apt() -> bool {
    get() == Backend::Apt
}

/// The tool name at the start of a sentence: `Pacman lists…`, `apt lists…`.
pub fn title() -> &'static str {
    match get() {
        Backend::Pacman => "Pacman",
        Backend::Apt => "apt",
    }
}

pub fn name() -> &'static str {
    match get() {
        Backend::Pacman => "pacman",
        Backend::Apt => "apt",
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Os {
    /// `Arch Linux`, `Debian 12`, `Ubuntu 24.04`.
    pub name: String,
    /// Ubuntu and its derivatives use packages.ubuntu.com.
    pub ubuntu: bool,
    /// `bookworm`, `noble`. Empty on Arch.
    pub codename: String,
}

pub fn os() -> &'static Os {
    OS.get_or_init(|| match get() {
        Backend::Pacman => Os { name: "Arch Linux".into(), ubuntu: false, codename: String::new() },
        Backend::Apt => parse_os_release(&std::fs::read_to_string("/etc/os-release").unwrap_or_default()),
    })
}

fn parse_os_release(text: &str) -> Os {
    let field = |k: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(k)?.strip_prefix('='))
            .map(|v| v.trim().trim_matches('"').to_string())
            .unwrap_or_default()
    };
    let id = field("ID");
    let like = field("ID_LIKE");
    let base = field("NAME").replace(" GNU/Linux", "");
    let base = if base.is_empty() { "Debian".to_string() } else { base };
    let version = field("VERSION_ID");
    let name = if version.is_empty() { base } else { format!("{base} {version}") };
    // Mint and other Ubuntu derivatives name their own release, but the repos use Ubuntu's codename.
    let codename = Some(field("UBUNTU_CODENAME")).filter(|c| !c.is_empty()).unwrap_or_else(|| field("VERSION_CODENAME"));
    Os { name, ubuntu: id == "ubuntu" || like.split_whitespace().any(|x| x == "ubuntu"), codename }
}

/// The repo as the tables show it. `bookworm-security` is `security` on Debian 12; other repos keep their name.
pub fn short_repo(repo: &str) -> &str {
    let c = &os().codename;
    match repo.strip_prefix(c.as_str()).and_then(|r| r.strip_prefix('-')) {
        Some(rest) if !c.is_empty() && !rest.is_empty() => rest,
        _ => repo,
    }
}

/// The distribution's page for a package name.
pub fn page(name: &str) -> String {
    let name = name.split(':').next().unwrap_or(name);
    match (get(), os().ubuntu) {
        (Backend::Pacman, _) => format!("https://archlinux.org/packages/?q={name}"),
        (Backend::Apt, true) => format!("https://packages.ubuntu.com/search?keywords={name}"),
        (Backend::Apt, false) => format!("https://packages.debian.org/search?keywords={name}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os_release_names() {
        let deb = "PRETTY_NAME=\"Debian GNU/Linux 12 (bookworm)\"\nNAME=\"Debian GNU/Linux\"\nVERSION_ID=\"12\"\nVERSION_CODENAME=bookworm\nID=debian\n";
        assert_eq!(parse_os_release(deb), Os { name: "Debian 12".into(), ubuntu: false, codename: "bookworm".into() });
        let ubu = "NAME=\"Ubuntu\"\nVERSION_ID=\"24.04\"\nID=ubuntu\nID_LIKE=debian\nUBUNTU_CODENAME=noble\n";
        assert_eq!(parse_os_release(ubu), Os { name: "Ubuntu 24.04".into(), ubuntu: true, codename: "noble".into() });
        let mint = "NAME=\"Linux Mint\"\nVERSION_ID=\"22\"\nVERSION_CODENAME=wilma\nID=linuxmint\nID_LIKE=\"ubuntu debian\"\nUBUNTU_CODENAME=noble\n";
        assert!(parse_os_release(mint).ubuntu);
        assert_eq!(parse_os_release(mint).codename, "noble");
        let trixie = "NAME=\"Debian GNU/Linux\"\nID=debian\n";
        assert_eq!(parse_os_release(trixie).name, "Debian");
    }
}
