//! The Packages page: finds packages in the repos and the AUR, and builds the commands that install or remove them.

pub mod apt;
pub mod aur;
pub mod brew;
pub mod repo;

use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::app::Table;
use crate::check::{AurInfo, Helper, Level, Note, Pkg, Report};
use crate::date;
use crate::pm;
use crate::version;

/// A search starts this long after the last key, so each letter does not start a request.
/// On Arch only the AUR waits for it: the repo matches come from memory at once.
const DEBOUNCE: Duration = Duration::from_millis(200);
/// The AUR can return thousands of matches. The most popular ones are enough for a list.
const AUR_MAX: usize = 300;

/// Packages whose removal can stop the system from booting, logging in or running pacman.
const CORE: [&str; 20] = [
    "base", "bash", "coreutils", "filesystem", "glibc", "linux", "linux-lts", "linux-zen", "linux-hardened", "linux-firmware",
    "mkinitcpio", "dracut", "grub", "limine", "efibootmgr", "pacman", "systemd", "shadow", "sudo", "util-linux",
];
/// The same for Debian and Ubuntu, where apt and dpkg run the package manager.
const DEB_CORE: [&str; 17] = [
    "apt", "dpkg", "libc6", "base-files", "bash", "coreutils", "init", "systemd", "systemd-sysv", "login", "passwd", "sudo",
    "initramfs-tools", "grub-efi-amd64", "grub-pc", "linux-image-amd64", "linux-generic",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    All,
    Repos,
    Aur,
    Installed,
}

impl Scope {
    pub const ALL: [Scope; 4] = [Scope::All, Scope::Repos, Scope::Aur, Scope::Installed];

    /// The tabs this machine shows. Without the AUR, every search result is from a repo.
    pub fn tabs() -> &'static [Scope] {
        if pm::aur() { &Scope::ALL } else { &[Scope::All, Scope::Installed] }
    }

    pub fn label(self) -> &'static str {
        match self {
            Scope::All => "All",
            Scope::Repos => "Repos",
            Scope::Aur => "AUR",
            Scope::Installed => "Installed",
        }
    }

    pub fn from_key(s: &str) -> Option<Scope> {
        Scope::ALL.into_iter().find(|x| x.label().eq_ignore_ascii_case(s))
    }

    fn shows(self, f: &Found) -> bool {
        match self {
            Scope::All | Scope::Installed => true,
            Scope::Repos => !f.is_aur(),
            Scope::Aur => f.is_aur(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub name: String,
    /// The repo, like `extra`, `aur`, or `local` for a build the AUR does not have.
    pub repo: String,
    /// The version the repo or the AUR offers. For the installed list, the installed version.
    pub version: String,
    pub installed: Option<String>,
    pub desc: String,
    /// Installed size. Only the installed list has it.
    pub size: u64,
    pub explicit: bool,
    pub aur: Option<AurInfo>,
}

impl Found {
    pub fn new(name: &str, repo: &str, version: &str) -> Found {
        Found {
            name: name.into(),
            repo: repo.into(),
            version: version.into(),
            installed: None,
            desc: String::new(),
            size: 0,
            explicit: false,
            aur: None,
        }
    }

    /// Selection and details use it. The same name can be in a repo and in the AUR.
    pub fn key(&self) -> String {
        format!("{}/{}", self.repo, self.name)
    }

    pub fn is_aur(&self) -> bool {
        matches!(self.repo.as_str(), "aur" | "local")
    }

    /// Installed, and the repo or the AUR has a newer version.
    pub fn outdated(&self) -> bool {
        self.installed.as_deref().is_some_and(|i| version::compare(&self.version, i) == Ordering::Greater)
    }

    pub fn base(&self) -> &str {
        self.aur.as_ref().map(|a| a.base.as_str()).filter(|b| !b.is_empty()).unwrap_or(&self.name)
    }

    pub fn page(&self) -> Option<String> {
        match self.repo.as_str() {
            "local" => None,
            "cask" => Some(format!("https://formulae.brew.sh/cask/{}", self.name)),
            "aur" => Some(format!("https://aur.archlinux.org/packages/{}", self.name)),
            _ => Some(pm::page(&self.name)),
        }
    }

    pub fn pkgbuild(&self) -> Option<String> {
        (self.repo == "aur").then(|| format!("https://aur.archlinux.org/cgit/aur.git/tree/PKGBUILD?h={}", self.base()))
    }
}

#[derive(Clone, Debug, Default)]
pub struct Details {
    pub fields: Vec<(&'static str, String)>,
    pub depends: Vec<String>,
    pub build_depends: Vec<String>,
    pub required_by: Vec<String>,
    pub optional_for: Vec<String>,
    pub url: Option<String>,
    /// Why the details are short, like a package the AUR no longer has.
    pub note: Option<String>,
}

fn details(f: &Found, index: Option<&repo::Index>) -> Details {
    let mut d = Details::default();
    if pm::brew() {
        brew::details(f, &mut d);
        return d;
    }
    if pm::apt() {
        if f.repo != "local" {
            apt::sync_details(f, &mut d);
        }
        if f.installed.is_some() {
            apt::local_details(&f.name, &mut d);
        }
        return d;
    }
    match f.repo.as_str() {
        "aur" | "local" => aur::details(f, &mut d),
        _ => repo::sync_details(f, index, &mut d),
    }
    if f.installed.is_some() {
        repo::local_details(&f.name, &mut d);
    }
    d
}

enum Msg {
    Search { seq: u64, found: Vec<Found>, problems: Vec<String> },
    Index(Arc<repo::Index>),
    Installed(Result<Vec<Found>, String>),
    Details(String, Details),
}

pub struct Browse {
    pub query: String,
    pub scope: Scope,
    /// Search results for `searched`, repos and AUR together, best match first.
    pub results: Vec<Found>,
    /// Arch: the repo packages, and the AUR matches for `searched`. `results` joins them for the query.
    index: Option<Arc<repo::Index>>,
    aur: Vec<Found>,
    /// The query `results` has the matches for. `None` when they are old.
    matched: Option<String>,
    /// The index has the repo versions of today: the check synced it.
    pub fresh: bool,
    /// `None` until the first load.
    pub installed: Option<Vec<Found>>,
    pub installed_error: Option<String>,
    /// Parts of the search that failed, like the AUR being offline.
    pub problems: Vec<String>,
    pub searched: String,
    pub searching: bool,
    loading_installed: bool,
    /// Search again even when the query is the same: an install changed what is installed.
    stale: bool,
    seq: u64,
    edited: Option<Instant>,
    /// `None` while the details load.
    pub details: HashMap<String, Option<Details>>,
    /// From the update check: foreign packages that the AUR does not have.
    local_builds: Vec<String>,
    /// From the update check: name to the version that waits for the upgrade.
    updates: HashMap<String, String>,
    pub table: Table,
    /// Packages marked with Space for one install or update, by key. They stay marked when a search hides them.
    pub marked: BTreeMap<String, Found>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

impl Browse {
    pub fn new(query: String, scope: Scope) -> Browse {
        let (tx, rx) = mpsc::channel();
        Browse {
            query,
            scope,
            results: Vec::new(),
            index: None,
            aur: Vec::new(),
            matched: None,
            fresh: false,
            installed: None,
            installed_error: None,
            problems: Vec::new(),
            searched: String::new(),
            searching: false,
            loading_installed: false,
            stale: false,
            seq: 0,
            edited: None,
            details: HashMap::new(),
            local_builds: Vec::new(),
            updates: HashMap::new(),
            table: Table { dirty: true, ..Table::default() },
            marked: BTreeMap::new(),
            tx,
            rx,
        }
    }

    pub fn edited(&mut self) {
        self.edited = Some(Instant::now());
        self.table.dirty = true;
    }

    pub fn set_scope(&mut self, s: Scope) {
        self.scope = s;
        self.table.dirty = true;
        self.table.offset = 0.0;
        // The tab click comes while the frame draws. The table draws right after it, so its rows must fit the new list now.
        self.sync_rows();
    }

    pub fn loading(&self) -> bool {
        self.waiting() || self.loading_installed || self.details.values().any(Option::is_none)
    }

    /// Matches for the query can still come.
    pub fn waiting(&self) -> bool {
        let q = self.query.trim();
        let reading = pm::aur() && self.index.is_none() && self.installed_error.is_none();
        !q.is_empty() && (self.searching || q != self.searched || reading)
    }

    /// The list the table shows: search results, or the installed packages.
    pub fn list(&self) -> &[Found] {
        match self.scope {
            Scope::Installed => self.installed.as_deref().unwrap_or_default(),
            _ => &self.results,
        }
    }

    pub fn selected(&self) -> Option<&Found> {
        let key = self.table.selected.as_deref()?;
        self.list().iter().find(|f| f.key() == key)
    }

    /// Row count for a scope tab. `None` before the first search.
    pub fn count(&self, s: Scope) -> Option<usize> {
        match s {
            Scope::Installed => {
                let words = words(&self.query);
                self.installed.as_ref().map(|v| v.iter().filter(|f| matches_all(f, &words)).count())
            }
            _ if self.query.trim().is_empty() || (self.results.is_empty() && self.waiting()) => None,
            _ => Some(self.results.iter().filter(|f| s.shows(f)).count()),
        }
    }

    pub fn search_now(&mut self, ctx: &egui::Context) {
        let q = self.query.trim().to_string();
        self.edited = None;
        self.stale = false;
        self.searched = q.clone();
        self.seq += 1;
        self.table.dirty = true;
        if q.is_empty() {
            self.results.clear();
            self.aur.clear();
            self.problems.clear();
            self.searching = false;
            return;
        }
        self.searching = true;
        let (seq, tx, ctx) = (self.seq, self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let (found, problems) = search(&q);
            let _ = tx.send(Msg::Search { seq, found, problems });
            ctx.request_repaint();
        });
    }

    /// Reads the installed list once. The Updates page shows it while the first check runs.
    pub fn preload(&mut self, ctx: &egui::Context) {
        if self.installed.is_none() && !self.loading_installed && self.installed_error.is_none() {
            self.load(ctx);
        }
    }

    /// The check saved the newest repo packages.
    pub fn synced(&mut self, ctx: &egui::Context) {
        self.fresh = true;
        self.load(ctx);
    }

    fn load(&mut self, ctx: &egui::Context) {
        self.loading_installed = true;
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let installed = match pm::get() {
                pm::Backend::Brew => brew::installed(),
                pm::Backend::Apt => apt::installed(),
                pm::Backend::Pacman => repo::index().and_then(|index| {
                    let index = Arc::new(index);
                    // A search can start now. The installed list reads one file per package.
                    let _ = tx.send(Msg::Index(index.clone()));
                    ctx.request_repaint();
                    repo::installed(&index)
                }),
            };
            let _ = tx.send(Msg::Installed(installed));
            ctx.request_repaint();
        });
    }

    /// Starts loading the details of `f` once. The side panel shows them when they arrive.
    pub fn want_details(&mut self, f: &Found, ctx: &egui::Context) {
        let key = f.key();
        if self.details.contains_key(&key) {
            return;
        }
        self.details.insert(key.clone(), None);
        let (f, index, tx, ctx) = (f.clone(), self.index.clone(), self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Details(key, details(&f, index.as_deref())));
            ctx.request_repaint();
        });
    }

    /// After an install or a removal: what is installed changed, so every list and detail is old.
    pub fn refresh(&mut self, ctx: &egui::Context) {
        self.details.clear();
        // On Arch the new index marks the results, so the same search does not run again.
        self.stale = !pm::aur();
        if self.installed.is_some() {
            self.load(ctx);
        }
    }

    pub fn use_report(&mut self, r: &Report) {
        self.local_builds = r.foreign_missing.clone();
        self.updates = r.pkgs.iter().filter(|p| p.old.is_some()).map(|p| (p.name.clone(), p.new.clone())).collect();
        self.mark_installed();
    }

    /// The installed list shows local builds as `local`, and the new version of packages that wait for the upgrade.
    fn mark_installed(&mut self) {
        let Some(list) = &mut self.installed else { return };
        for f in list.iter_mut() {
            if f.repo == "aur" && self.local_builds.contains(&f.name) {
                f.repo = "local".into();
            }
            if let Some(v) = self.updates.get(&f.name) {
                f.version = v.clone();
            }
        }
        self.table.dirty = true;
    }

    /// `active` is false while the Updates page shows. Then only replies are read, nothing new starts.
    pub fn poll(&mut self, ctx: &egui::Context, active: bool) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Search { seq, found, problems } if seq == self.seq => {
                    if pm::aur() {
                        self.aur = found;
                        self.matched = None;
                    } else {
                        self.results = found;
                    }
                    self.problems = problems;
                    self.searching = false;
                    self.table.dirty = true;
                }
                Msg::Search { .. } => {}
                Msg::Index(i) => {
                    self.index = Some(i);
                    self.matched = None;
                }
                Msg::Installed(r) => {
                    self.loading_installed = false;
                    match r {
                        Ok(v) => {
                            self.installed = Some(v);
                            self.installed_error = None;
                            self.mark_installed();
                        }
                        Err(e) => self.installed_error = Some(e),
                    }
                    self.table.dirty = true;
                }
                Msg::Details(key, d) => {
                    self.details.insert(key, Some(d));
                }
            }
        }
        if !active {
            return;
        }
        self.preload(ctx);
        let q = self.query.trim();
        if pm::aur() && self.matched.as_deref() != Some(q) {
            self.match_query();
        }
        let q = self.query.trim();
        if self.scope != Scope::Installed && (q != self.searched || (self.stale && !q.is_empty())) {
            match self.edited {
                Some(t) if t.elapsed() < DEBOUNCE => ctx.request_repaint_after(DEBOUNCE - t.elapsed()),
                _ => self.search_now(ctx),
            }
        }
        self.sync_rows();
    }

    /// Arch: finds the query in the repo packages in memory, and in the AUR matches that came so far.
    fn match_query(&mut self) {
        let q = self.query.trim().to_string();
        let words = words(&q);
        self.results.clear();
        if !words.is_empty() {
            if let Some(index) = &self.index {
                self.results = index.search(&words);
            }
            // The AUR can have a package with the name of a repo package. The installed one is from the repo.
            let version = |f: &Found| self.index.as_ref().and_then(|i| i.foreign.get(&f.name).cloned());
            let aur = self.aur.iter().filter(|f| matches_all(f, &words));
            self.results.extend(aur.map(|f| Found { installed: version(f), ..f.clone() }));
            rank(&mut self.results, &words);
        }
        self.matched = Some(q);
        self.table.dirty = true;
    }

    fn sync_rows(&mut self) {
        if !self.table.dirty {
            return;
        }
        let words = words(&self.query);
        let scope = self.scope;
        let list = self.list();
        self.table.rows = (0..list.len())
            .filter(|&i| scope.shows(&list[i]) && (scope != Scope::Installed || matches_all(&list[i], &words)))
            .collect();
        self.table.dirty = false;
        // A selected row that the search hides gives way to the first one, so the arrows start there.
        let list = self.list();
        if let Some(k) = &self.table.selected
            && !self.table.rows.iter().any(|&i| &list[i].key() == k)
        {
            self.table.selected = self.table.rows.first().map(|&i| list[i].key());
        }
    }
}

pub fn words(q: &str) -> Vec<String> {
    q.split_whitespace().map(str::to_lowercase).collect()
}

fn matches_all(f: &Found, words: &[String]) -> bool {
    let (n, d) = (f.name.to_lowercase(), f.desc.to_lowercase());
    words.iter().all(|w| n.contains(w.as_str()) || d.contains(w.as_str()))
}

/// Runs on a worker thread. On Arch it asks only the AUR: the repos are in memory.
fn search(q: &str) -> (Vec<Found>, Vec<String>) {
    let words = words(q);
    let mut problems = Vec::new();
    if pm::brew() {
        let found = brew::search(&words).unwrap_or_else(|e| {
            problems.push(format!("The Homebrew search failed: {e}"));
            Vec::new()
        });
        return (found, problems);
    }
    if pm::apt() {
        let found = apt::search(&words).unwrap_or_else(|e| {
            problems.push(format!("The repo search failed: {e}"));
            Vec::new()
        });
        return (found, problems);
    }
    let found = match aur::search(&words) {
        Ok(mut v) => {
            v.sort_by(|a, b| popularity(b).total_cmp(&popularity(a)));
            v.truncate(AUR_MAX);
            v
        }
        Err(e) => {
            problems.push(format!("The AUR search failed: {e}."));
            Vec::new()
        }
    };
    (found, problems)
}

fn popularity(f: &Found) -> f32 {
    f.aur.as_ref().map_or(0.0, |a| a.popularity)
}

/// Exact name first, then names that start with the query, then names that contain it, then the rest.
/// Repo packages come before AUR packages of the same rank, and popular AUR packages before others.
fn rank(found: &mut [Found], words: &[String]) {
    let q = words.join("-");
    found.sort_by_cached_key(|f| {
        let n = f.name.to_lowercase();
        let class = if n == q {
            0
        } else if n.starts_with(&q) {
            1
        } else if n.contains(&q) {
            2
        } else if words.iter().all(|w| n.contains(w.as_str())) {
            3
        } else {
            4
        };
        (class, f.is_aur(), Reverse((popularity(f) * 1000.0) as i64), n.len(), n)
    });
}

/// Package names go into a shell command, and AUR names come from the network.
/// Only the characters pacman and dpkg allow in names pass.
pub fn safe_name(n: &str) -> bool {
    !n.is_empty() && !n.starts_with(['-', '.']) && n.chars().all(|c| c.is_ascii_alphanumeric() || "@._+-".contains(c))
}

pub fn install_command(fs: &[Found], helper: Helper) -> Option<String> {
    if fs.is_empty() || fs.iter().any(|f| !safe_name(&f.name) || !safe_name(&f.repo) || f.repo == "local") {
        return None;
    }
    if helper == Helper::Brew {
        return Some(brew("install", fs.iter().map(|f| (f.repo.as_str(), f.name.as_str()))));
    }
    if let Helper::Apt { sudo } = helper {
        // The system lists can be old, and the repos delete old files, so apt updates the lists first.
        let names = join(fs.iter().map(|f| apt::bare(&f.name)));
        return Some(if sudo {
            format!("sudo apt update && sudo apt install {names}")
        } else {
            format!("su -c 'apt update && apt install {names}'")
        });
    }
    let (aur, repo): (Vec<&Found>, Vec<&Found>) = fs.iter().partition(|f| f.is_aur());
    let mut parts = Vec::new();
    if !repo.is_empty() {
        parts.push(format!("sudo pacman -Sy {}", join(repo.iter().map(|f| format!("{}/{}", f.repo, f.name)))));
    } else {
        parts.push(SYNC.into());
    }
    if !aur.is_empty() {
        let names = join(aur.iter().map(|f| f.name.as_str()));
        parts.push(match helper {
            Helper::Yay => format!("yay -S --aur {names}"),
            Helper::Paru => format!("paru -S --aur {names}"),
            Helper::Pacman | Helper::Apt { .. } | Helper::Brew => makepkg(aur.iter().map(|f| f.base()), "")?,
        });
    }
    Some(parts.join(" && "))
}

fn join<S: AsRef<str>>(v: impl Iterator<Item = S>) -> String {
    v.map(|x| x.as_ref().to_string()).collect::<Vec<_>>().join(" ")
}

/// One `brew` call for the formulae and one for the casks.
fn brew<'a>(verb: &str, pkgs: impl Iterator<Item = (&'a str, &'a str)>) -> String {
    let (casks, formulae): (Vec<_>, Vec<_>) = pkgs.partition(|(repo, _)| *repo == "cask");
    let mut parts = Vec::new();
    if !formulae.is_empty() {
        parts.push(format!("brew {verb} {}", join(formulae.iter().map(|p| p.1))));
    }
    if !casks.is_empty() {
        parts.push(format!("brew {verb} --cask {}", join(casks.iter().map(|p| p.1))));
    }
    parts.join(" && ")
}

/// Builds AUR packages without a helper, one after the other. Each one gets its own temp folder.
/// Gets new package lists before an AUR build. The check syncs only a temporary database, so the system
/// lists can be days old, and the build then asks the mirrors for dependency versions they deleted.
const SYNC: &str = "sudo pacman -Sy";
const SYNC_QUIET: &str = "sudo pacman -Sy --noconfirm --color never";

fn makepkg<'a>(bases: impl Iterator<Item = &'a str>, flags: &str) -> Option<String> {
    let steps: Vec<String> = bases
        .map(|b| safe_name(b).then(|| format!("cd \"$(mktemp -d)\" && git clone https://aur.archlinux.org/{b}.git && cd {b} && makepkg -si{flags}")))
        .collect::<Option<_>>()?;
    Some(match steps.as_slice() {
        [one] => one.clone(),
        _ => steps.iter().map(|x| format!("({x})")).collect::<Vec<_>>().join(" && "),
    })
}

/// `-Rs` and `--autoremove` also remove the dependencies that no other package needs. Both list them and ask first.
pub fn remove_command(f: &Found, helper: Helper) -> Option<String> {
    if !safe_name(&f.name) {
        return None;
    }
    Some(match helper {
        Helper::Brew => format!("brew uninstall {}{}", cask_flag(&f.repo), f.name),
        Helper::Apt { sudo: true } => format!("sudo apt remove --autoremove {}", f.name),
        Helper::Apt { sudo: false } => format!("su -c 'apt remove --autoremove {}'", f.name),
        _ => format!("sudo pacman -Rs {}", f.name),
    })
}

/// One installed package to bring to its newest version, picked on the Updates or the Packages page.
#[derive(Clone, Debug, PartialEq)]
pub struct Update {
    pub name: String,
    /// `extra`, `aur`, `bookworm-security`.
    pub repo: String,
    /// The AUR package base. The name for every other package.
    pub base: String,
    pub old: String,
    pub new: String,
    pub aur: bool,
    /// The package's notes from the last check.
    pub notes: Vec<Note>,
}

impl Update {
    /// `None` for a package the upgrade installs for the first time.
    pub fn from_pkg(p: &Pkg) -> Option<Update> {
        let base = p.aur.as_ref().map(|a| a.base.clone()).filter(|b| !b.is_empty()).unwrap_or_else(|| p.name.clone());
        Some(Update {
            name: p.name.clone(),
            repo: p.repo.clone(),
            base,
            old: p.old.clone()?,
            new: p.new.clone(),
            aur: p.is_aur(),
            notes: p.notes.clone(),
        })
    }

    /// `None` when the package is not installed or is already the newest version.
    pub fn from_found(f: &Found, notes: Vec<Note>) -> Option<Update> {
        if !f.outdated() || f.repo == "local" {
            return None;
        }
        Some(Update {
            name: f.name.clone(),
            repo: f.repo.clone(),
            base: f.base().to_string(),
            old: f.installed.clone()?,
            new: f.version.clone(),
            aur: f.is_aur(),
            notes,
        })
    }

    pub fn pkgbuild_log(&self) -> Option<String> {
        self.aur.then(|| format!("https://aur.archlinux.org/cgit/aur.git/log/?h={}", self.base))
    }
}

/// Updates the given packages and leaves the rest of the upgrade for later.
pub fn update_command(us: &[Update], helper: Helper) -> Option<String> {
    if us.is_empty() || us.iter().any(|u| !safe_name(&u.name) || !safe_name(&u.repo) || !safe_name(&u.base)) {
        return None;
    }
    if helper == Helper::Brew {
        return Some(brew("upgrade", us.iter().map(|u| (u.repo.as_str(), u.name.as_str()))));
    }
    if let Helper::Apt { sudo } = helper {
        let names = join(us.iter().map(|u| apt::bare(&u.name)));
        return Some(if sudo {
            format!("sudo apt update && sudo apt install --only-upgrade {names}")
        } else {
            format!("su -c 'apt update && apt install --only-upgrade {names}'")
        });
    }
    let (aur, repo): (Vec<&Update>, Vec<&Update>) = us.iter().partition(|u| u.aur);
    let mut parts = Vec::new();
    if !repo.is_empty() {
        // The check syncs a temporary database, so the system one can lack the new version: -y syncs it first.
        parts.push(format!("sudo pacman -Sy --needed {}", join(repo.iter().map(|u| format!("{}/{}", u.repo, u.name)))));
    } else {
        parts.push(SYNC.into());
    }
    if !aur.is_empty() {
        let names = join(aur.iter().map(|u| u.name.as_str()));
        parts.push(match helper {
            Helper::Yay => format!("yay -S --aur --needed {names}"),
            Helper::Paru => format!("paru -S --aur --needed {names}"),
            Helper::Pacman | Helper::Apt { .. } | Helper::Brew => makepkg(aur.iter().map(|u| u.base.as_str()), "")?,
        });
    }
    Some(parts.join(" && "))
}

/// `update_command` without a terminal and without questions. `sudo` is Upkeep's own, so the window asks for the password.
pub fn update_background(us: &[Update], helper: Helper) -> Option<String> {
    let cmd = update_command(us, helper)?;
    let names = join(us.iter().map(|u| apt::bare(&u.name)));
    Some(match helper {
        Helper::Brew => cmd,
        Helper::Apt { .. } => crate::check::apt_background(&format!("install --only-upgrade {names}"), true),
        _ => {
            let (aur, repo): (Vec<&Update>, Vec<&Update>) = us.iter().partition(|u| u.aur);
            let mut parts = Vec::new();
            if !repo.is_empty() {
                let names = join(repo.iter().map(|u| format!("{}/{}", u.repo, u.name)));
                parts.push(format!("sudo pacman -Sy --needed --noconfirm --color never {names}"));
            } else {
                parts.push(SYNC_QUIET.into());
            }
            if !aur.is_empty() {
                parts.push(aur_background("-S --aur --needed", aur.iter().map(|u| (u.name.as_str(), u.base.as_str())), helper)?);
            }
            parts.join(" && ")
        }
    })
}

/// `install_command` without a terminal and without questions.
pub fn install_background(fs: &[Found], helper: Helper) -> Option<String> {
    let cmd = install_command(fs, helper)?;
    let names = join(fs.iter().map(|f| apt::bare(&f.name)));
    Some(match helper {
        Helper::Brew => cmd,
        Helper::Apt { .. } => crate::check::apt_background(&format!("install {names}"), true),
        _ => {
            let (aur, repo): (Vec<&Found>, Vec<&Found>) = fs.iter().partition(|f| f.is_aur());
            let mut parts = Vec::new();
            if !repo.is_empty() {
                let names = join(repo.iter().map(|f| format!("{}/{}", f.repo, f.name)));
                parts.push(format!("sudo pacman -Sy --noconfirm --color never {names}"));
            } else {
                parts.push(SYNC_QUIET.into());
            }
            if !aur.is_empty() {
                parts.push(aur_background("-S --aur", aur.iter().map(|f| (f.name.as_str(), f.base())), helper)?);
            }
            parts.join(" && ")
        }
    })
}

/// `remove_command` without a terminal and without questions.
pub fn remove_background(f: &Found, helper: Helper) -> Option<String> {
    let cmd = remove_command(f, helper)?;
    Some(match helper {
        Helper::Brew => cmd,
        Helper::Apt { .. } => crate::check::apt_background(&format!("remove --autoremove {}", f.name), false),
        _ => format!("sudo pacman -Rs --noconfirm --color never {}", f.name),
    })
}

/// makepkg calls `sudo` to install the dependencies and the package, so Upkeep's sudo asks there too.
/// Takes `(name, base)` pairs.
fn aur_background<'a>(args: &str, pkgs: impl Iterator<Item = (&'a str, &'a str)>, helper: Helper) -> Option<String> {
    let (names, bases): (Vec<&str>, Vec<&str>) = pkgs.unzip();
    Some(match helper {
        Helper::Yay => format!("yay {args} {} {}", crate::check::YAY_QUIET, names.join(" ")),
        Helper::Paru => format!("paru {args} {} {}", crate::check::PARU_QUIET, names.join(" ")),
        _ => makepkg(bases.into_iter(), " --noconfirm")?,
    })
}

/// Homebrew needs `--cask` for apps.
fn cask_flag(repo: &str) -> &'static str {
    if repo == "cask" { "--cask " } else { "" }
}

/// What to know before some packages update alone. `pending` is the number of packages in the whole upgrade.
pub fn update_notes(us: &[Update], pending: usize) -> Vec<Note> {
    let many = us.len() > 1;
    let mut v: Vec<Note> = us
        .iter()
        .flat_map(|u| u.notes.iter().filter(|n| n.level != Level::Routine).map(move |n| named(n.clone(), &u.name, many)))
        .collect();
    let others = pending.saturating_sub(us.len());
    if !pm::aur() || others == 0 {
        return v;
    }
    if us.iter().any(|u| u.aur) {
        v.push(Note::new(
            Level::Caution,
            "builds now",
            "AUR packages build against the libraries installed now. If one of them waits for an update, rebuild after the full upgrade.",
        ));
    }
    let repo: Vec<String> = us.iter().filter(|u| !u.aur).map(|u| u.name.clone()).collect();
    if !repo.is_empty() {
        v.push(Note::new(
            Level::Caution,
            "partial upgrade",
            format!(
                "Arch supports full upgrades only. This syncs the package database and updates {} with the dependencies they need. \
                 {} wait: run the full upgrade soon, and before you install anything else.",
                names(&repo, 5),
                crate::format::count(others, "other package", "other packages")
            ),
        ));
    }
    v
}

/// With several packages in one job, a note says which package it is about.
fn named(mut n: Note, name: &str, many: bool) -> Note {
    if many {
        n.text = format!("{name}: {}", n.text);
    }
    n
}

/// `a, b, c and 4 more`.
pub fn names(v: &[String], max: usize) -> String {
    let mut s = v.iter().take(max).cloned().collect::<Vec<_>>().join(", ");
    if v.len() > max {
        s.push_str(&format!(" and {} more", v.len() - max));
    }
    s
}

/// What to know before an install. `pending` is the number of packages that wait for an upgrade.
pub fn install_notes(fs: &[Found], pending: usize) -> Vec<Note> {
    let many = fs.len() > 1;
    let mut v = Vec::new();
    for (f, a) in fs.iter().filter_map(|f| f.aur.as_ref().filter(|_| f.is_aur()).map(|a| (f, a))) {
        if a.maintainer.is_none() {
            let n = Note::new(Level::Attention, "orphan", "Nobody maintains this AUR package. Its PKGBUILD can be old or broken.");
            v.push(named(n, &f.name, many));
        }
        if let Some(o) = a.out_of_date {
            v.push(named(Note::new(Level::Caution, "out of date", format!("Flagged out of date on {}.", date::day(o))), &f.name, many));
        }
    }
    if fs.iter().any(Found::is_aur) {
        v.push(Note::new(Level::Caution, "AUR", "AUR packages are made by users, not by Arch. Read the PKGBUILD before it builds."));
    }
    // Debian supports installing with updates pending. Arch does not.
    if pending > 0 && pm::aur() {
        v.push(Note::new(
            Level::Caution,
            "updates wait",
            format!(
                "{} wait for an upgrade. Arch supports full upgrades only, so run the upgrade after this.",
                crate::format::count(pending, "package", "packages")
            ),
        ));
    }
    v
}

/// What to know before a removal. Without details, only the name rule applies.
pub fn remove_notes(f: &Found, d: Option<&Details>) -> Vec<Note> {
    let mut v = Vec::new();
    let core: &[&str] = match pm::get() {
        pm::Backend::Apt => &DEB_CORE,
        pm::Backend::Pacman => &CORE,
        pm::Backend::Brew => &[],
    };
    if core.contains(&apt::bare(&f.name)) {
        let text = format!("The system needs this package to boot, log in or run {}.", pm::name());
        v.push(Note::new(Level::Attention, "system", text));
    }
    if let Some(d) = d {
        if !d.required_by.is_empty() {
            let text = if pm::brew() {
                format!("Required by {}. Homebrew stops and removes nothing.", names(&d.required_by, 5))
            } else if pm::apt() {
                format!("Required by {}. apt removes them too.", names(&d.required_by, 5))
            } else {
                format!("Required by {}. Pacman stops and removes nothing.", names(&d.required_by, 5))
            };
            v.push(Note::new(Level::Attention, "required", text));
        }
        if !d.optional_for.is_empty() {
            v.push(Note::new(
                Level::Caution,
                "optional",
                format!("Optional for {}. They lose the features that use it.", names(&d.optional_for, 5)),
            ));
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aur(name: &str, pop: f32) -> Found {
        let mut f = Found::new(name, "aur", "1-1");
        f.aur = Some(AurInfo { base: String::new(), maintainer: Some("x".into()), out_of_date: None, last_modified: 0, votes: 0, popularity: pop });
        f
    }

    #[test]
    fn rows_fit_the_list_right_after_a_scope_change() {
        let mut b = Browse::new(String::new(), Scope::Installed);
        b.installed = Some(vec![Found::new("a", "extra", "1-1"), Found::new("b", "extra", "1-1")]);
        b.results = vec![Found::new("c", "extra", "1-1")];
        b.sync_rows();
        b.set_scope(Scope::All);
        assert_eq!(b.table.rows, [0]);
    }

    #[test]
    fn best_match_first() {
        let mut v = vec![
            Found::new("browserpass-firefox", "extra", "1-1"),
            aur("firefox-nightly", 5.0),
            Found::new("firefox", "extra", "1-1"),
            aur("firefox-esr-bin", 9.0),
            Found::new("firefox-i18n-et", "extra", "1-1"),
        ];
        rank(&mut v, &words("Firefox"));
        let order: Vec<&str> = v.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(order, ["firefox", "firefox-i18n-et", "firefox-esr-bin", "firefox-nightly", "browserpass-firefox"]);
    }

    #[test]
    fn many_packages_in_one_command() {
        let v = [Found::new("vim", "extra", "9-1"), Found::new("yay", "aur", "12-1"), Found::new("git", "extra", "2-1"), Found::new("paru", "aur", "2-1")];
        assert_eq!(install_command(&v, Helper::Yay).as_deref(), Some("sudo pacman -Sy extra/vim extra/git && yay -S --aur yay paru"));
        let built = install_command(&v[1..2], Helper::Pacman).unwrap();
        assert!(!built.starts_with('('));
        let built = install_command(&[v[1].clone(), v[3].clone()], Helper::Pacman).unwrap();
        assert!(built.starts_with("sudo pacman -Sy && (cd ") && built.contains("makepkg -si) && (cd "));
        let bg = install_background(&v, Helper::Yay).unwrap();
        assert!(bg.starts_with("sudo pacman -Sy --noconfirm --color never extra/vim extra/git && yay -S --aur "));
        assert!(bg.ends_with(" yay paru"));
        let mut odd = v.to_vec();
        odd.push(Found::new("x; rm -rf ~", "aur", "1"));
        assert!(install_command(&odd, Helper::Yay).is_none());
        let brew = [Found::new("jq", "core", "1"), Found::new("firefox", "cask", "1")];
        assert_eq!(install_command(&brew, Helper::Brew).as_deref(), Some("brew install jq && brew install --cask firefox"));
        let us: Vec<Update> = ["vim", "git"].iter().map(|n| Update::from_pkg(&Pkg::new(n, "extra", Some("1"), "2")).unwrap()).collect();
        assert_eq!(update_command(&us, Helper::Yay).as_deref(), Some("sudo pacman -Sy --needed extra/vim extra/git"));
        assert!(install_command(&[], Helper::Yay).is_none());
    }

    #[test]
    fn commands_refuse_odd_names() {
        let f = Found::new("yay", "aur", "12-1");
        assert_eq!(install_command(std::slice::from_ref(&f), Helper::Yay).as_deref(), Some("sudo pacman -Sy && yay -S --aur yay"));
        assert!(install_command(std::slice::from_ref(&f), Helper::Pacman).unwrap().ends_with("cd yay && makepkg -si"));
        assert_eq!(install_command(&[Found::new("vim", "extra", "9-1")], Helper::Yay).as_deref(), Some("sudo pacman -Sy extra/vim"));
        assert_eq!(remove_command(&Found::new("libc++", "extra", "1-1"), Helper::Yay).as_deref(), Some("sudo pacman -Rs libc++"));
        assert!(install_command(&[Found::new("x; rm -rf ~", "aur", "1")], Helper::Yay).is_none());
        assert!(remove_command(&Found::new("--noconfirm", "extra", "1"), Helper::Yay).is_none());
        assert!(install_command(&[Found::new("own-build", "local", "1")], Helper::Yay).is_none());
        let apt = Helper::Apt { sudo: true };
        let vim = Found::new("vim", "bookworm", "2:9.0-1");
        assert_eq!(install_command(std::slice::from_ref(&vim), apt).as_deref(), Some("sudo apt update && sudo apt install vim"));
        assert_eq!(remove_command(&vim, apt).as_deref(), Some("sudo apt remove --autoremove vim"));
        assert_eq!(remove_command(&vim, Helper::Apt { sudo: false }).as_deref(), Some("su -c 'apt remove --autoremove vim'"));
        assert!(install_command(&[Found::new("own-tool", "local", "1")], apt).is_none());
        assert!(install_command(&[Found::new("x'; rm -rf ~", "bookworm", "1")], apt).is_none());
    }

    #[test]
    fn update_commands() {
        let mut vim = Pkg::new("vim", "extra", Some("9.1-1"), "9.1-2");
        let u = Update::from_pkg(&vim).unwrap();
        assert_eq!(update_command(std::slice::from_ref(&u), Helper::Yay).as_deref(), Some("sudo pacman -Sy --needed extra/vim"));
        vim.repo = "aur".into();
        vim.aur = Some(AurInfo { base: "vim-git".into(), maintainer: None, out_of_date: None, last_modified: 0, votes: 0, popularity: 0.0 });
        let u = Update::from_pkg(&vim).unwrap();
        assert_eq!(update_command(std::slice::from_ref(&u), Helper::Paru).as_deref(), Some("sudo pacman -Sy && paru -S --aur --needed vim"));
        assert!(update_command(std::slice::from_ref(&u), Helper::Pacman).unwrap().ends_with("aur.archlinux.org/vim-git.git && cd vim-git && makepkg -si"));
        assert_eq!(u.pkgbuild_log().as_deref(), Some("https://aur.archlinux.org/cgit/aur.git/log/?h=vim-git"));
        let apt = Update::from_pkg(&Pkg::new("curl", "bookworm-security", Some("7.88-1"), "7.88-2")).unwrap();
        assert_eq!(update_command(std::slice::from_ref(&apt), Helper::Apt { sudo: true }).as_deref(), Some("sudo apt update && sudo apt install --only-upgrade curl"));
        assert!(Update::from_pkg(&Pkg::new("libnew", "extra", None, "1-1")).is_none());
        let odd = Update::from_pkg(&Pkg::new("x; rm -rf ~", "extra", Some("1"), "2")).unwrap();
        assert!(update_command(std::slice::from_ref(&odd), Helper::Yay).is_none());
    }

    #[test]
    fn background_jobs() {
        let u = Update::from_pkg(&Pkg::new("vim", "extra", Some("9.1-1"), "9.1-2")).unwrap();
        assert_eq!(update_background(std::slice::from_ref(&u), Helper::Yay).as_deref(), Some("sudo pacman -Sy --needed --noconfirm --color never extra/vim"));
        let aur = Update { aur: true, base: "vim-git".into(), ..u };
        assert!(update_background(std::slice::from_ref(&aur), Helper::Yay).unwrap().starts_with("sudo pacman -Sy --noconfirm --color never && yay -S --aur --needed --noconfirm --color never --sudo sudo"));
        assert!(update_background(std::slice::from_ref(&aur), Helper::Pacman).unwrap().ends_with("cd vim-git && makepkg -si --noconfirm"));
        let deb = Update::from_pkg(&Pkg::new("curl", "bookworm", Some("1"), "2")).unwrap();
        assert!(update_background(std::slice::from_ref(&deb), Helper::Apt { sudo: false }).unwrap().ends_with("install --only-upgrade curl'"));
        let vim = Found::new("vim", "extra", "9.1-2");
        assert_eq!(install_background(std::slice::from_ref(&vim), Helper::Pacman).as_deref(), Some("sudo pacman -Sy --noconfirm --color never extra/vim"));
        assert_eq!(remove_background(&vim, Helper::Yay).as_deref(), Some("sudo pacman -Rs --noconfirm --color never vim"));
        assert!(install_background(&[Found::new("x'; rm -rf ~", "extra", "1")], Helper::Pacman).is_none());
        let deb = Found::new("vim", "bookworm", "2:9.0-1");
        assert!(!remove_background(&deb, Helper::Apt { sudo: true }).unwrap().contains("apt-get update"));
    }

    #[test]
    fn found_updates() {
        let mut f = Found::new("vim", "extra", "9.1-2");
        assert!(Update::from_found(&f, Vec::new()).is_none());
        f.installed = Some("9.1-1".into());
        assert_eq!(Update::from_found(&f, Vec::new()).map(|u| u.old), Some("9.1-1".into()));
        f.installed = Some("9.1-2".into());
        assert!(Update::from_found(&f, Vec::new()).is_none());
    }

    #[test]
    fn removal_warnings() {
        let d = Details { required_by: vec!["a".into(), "b".into()], ..Details::default() };
        // The core list follows this machine's package manager, so the test runs on Arch and Debian.
        let libc = if pm::apt() { "libc6" } else { "glibc" };
        let notes = remove_notes(&Found::new(libc, "core", "2-1"), Some(&d));
        let tags: Vec<&str> = notes.iter().map(|n| n.tag.as_str()).collect();
        // Homebrew has no system packages.
        assert_eq!(tags, if pm::brew() { vec!["required"] } else { vec!["system", "required"] });
        assert!(notes.last().unwrap().text.starts_with("Required by a, b."));
    }
}
