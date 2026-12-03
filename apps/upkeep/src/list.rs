//! Which packages the table shows, and in what order.

use crate::check::{Level, Pkg, Report};
use crate::pm;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    All,
    Attention,
    Caution,
    Aur,
    New,
}

impl Tab {
    pub const ALL: [Tab; 5] = [Tab::All, Tab::Attention, Tab::Caution, Tab::Aur, Tab::New];

    /// The tabs this machine shows. apt has no AUR.
    pub fn tabs() -> &'static [Tab] {
        if !pm::aur() { &[Tab::All, Tab::Attention, Tab::Caution, Tab::New] } else { &Tab::ALL }
    }

    pub fn label(self) -> &'static str {
        match self {
            Tab::All => "All",
            Tab::Attention => "Attention",
            Tab::Caution => "Caution",
            Tab::Aur => "AUR",
            Tab::New => "New",
        }
    }

    pub fn from_key(s: &str) -> Option<Tab> {
        Tab::ALL.into_iter().find(|t| t.label().eq_ignore_ascii_case(s))
    }

    pub fn shows(self, p: &Pkg) -> bool {
        match self {
            Tab::All => true,
            Tab::Attention => p.level == Level::Attention,
            Tab::Caution => p.level == Level::Caution,
            Tab::Aur => p.is_aur(),
            Tab::New => p.old.is_none(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey {
    Risk,
    Name,
    Repo,
    Change,
    Size,
}

impl SortKey {
    pub fn key(self) -> &'static str {
        match self {
            SortKey::Risk => "risk",
            SortKey::Name => "name",
            SortKey::Repo => "repo",
            SortKey::Change => "change",
            SortKey::Size => "size",
        }
    }

    pub fn from_key(s: &str) -> Option<SortKey> {
        [SortKey::Risk, SortKey::Name, SortKey::Repo, SortKey::Change, SortKey::Size].into_iter().find(|k| k.key() == s)
    }

    /// Risk, change and size read best with the biggest first. Names read best from A.
    pub fn default_desc(self) -> bool {
        matches!(self, SortKey::Risk | SortKey::Change | SortKey::Size)
    }
}

fn repo_rank(r: &str) -> u8 {
    match r {
        "core" => 0,
        "extra" => 1,
        "multilib" => 2,
        "aur" => 4,
        _ => 3,
    }
}

fn matches(p: &Pkg, f: &str) -> bool {
    p.name.to_lowercase().contains(f)
        || p.repo.contains(f)
        || p.desc.to_lowercase().contains(f)
        || p.notes.iter().any(|n| n.tag.to_lowercase().contains(f))
}

/// Indexes into `r.pkgs` for the table. Ties sort by name, so rows never jump between checks.
pub fn rows(r: &Report, tab: Tab, filter: &str, sort: SortKey, desc: bool) -> Vec<usize> {
    let f = filter.trim().to_lowercase();
    let mut v: Vec<usize> = (0..r.pkgs.len()).filter(|&i| tab.shows(&r.pkgs[i]) && (f.is_empty() || matches(&r.pkgs[i], &f))).collect();
    v.sort_by(|&a, &b| {
        let (x, y) = (&r.pkgs[a], &r.pkgs[b]);
        let o = match sort {
            SortKey::Risk => (x.level, x.notes.len()).cmp(&(y.level, y.notes.len())),
            SortKey::Name => x.name.cmp(&y.name),
            SortKey::Repo => repo_rank(&x.repo).cmp(&repo_rank(&y.repo)),
            SortKey::Change => x.kind.cmp(&y.kind),
            SortKey::Size => x.download.cmp(&y.download),
        };
        let o = if desc { o.reverse() } else { o };
        o.then_with(|| x.name.cmp(&y.name))
    });
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check::{Helper, Note};

    #[test]
    fn filters_and_sorts() {
        let mut r = Report::empty(Helper::Yay);
        let mut a = Pkg::new("openssl", "core", Some("3.6-1"), "4.1-1");
        a.level = Level::Attention;
        a.notes.push(Note::new(Level::Attention, "AUR rebuild", ""));
        let b = Pkg::new("bash", "core", Some("5.2-1"), "5.2-2");
        let c = Pkg::new("vlc-plugin-ogg", "extra", None, "4.0-1");
        r.pkgs = vec![b, a, c];
        assert_eq!(rows(&r, Tab::All, "", SortKey::Risk, true), [1, 0, 2]);
        assert_eq!(rows(&r, Tab::All, "", SortKey::Name, false), [0, 1, 2]);
        assert_eq!(rows(&r, Tab::New, "", SortKey::Risk, true), [2]);
        assert_eq!(rows(&r, Tab::Attention, "", SortKey::Risk, true), [1]);
        assert_eq!(rows(&r, Tab::All, "rebuild", SortKey::Risk, true), [1]);
    }
}
