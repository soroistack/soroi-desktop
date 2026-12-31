//! Finds the pending upgrade without touching the system: a temporary sync database, the AUR and the news on Arch,
//! private package lists and a simulated upgrade on Debian and Ubuntu, `brew outdated` on macOS.

pub mod apt;
pub mod aur;
pub mod brew;
pub mod news;
pub mod pacman;
pub mod system;

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver};

use eframe::egui;

use crate::browse::repo;
use crate::date;
use crate::pm;
use crate::risk;
use crate::version::{self, Change};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    /// Nothing to do: pacman handles it.
    Routine,
    /// Do something after the upgrade: restart, log out, merge a file.
    Caution,
    /// Read or decide before the upgrade, or pacman stops to ask.
    Attention,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub level: Level,
    /// One or two words for the table, like `reboot`.
    pub tag: String,
    pub text: String,
    /// A page that explains it, like the news post.
    pub link: Option<String>,
    /// The packages or files it is about. Only global notes use it.
    pub items: Vec<String>,
}

impl Note {
    pub fn new(level: Level, tag: &str, text: impl Into<String>) -> Note {
        Note { level, tag: tag.into(), text: text.into(), link: None, items: Vec::new() }
    }

    pub fn link(mut self, url: &str) -> Note {
        self.link = Some(url.into());
        self
    }

    pub fn items(mut self, items: Vec<String>) -> Note {
        self.items = items;
        self
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AurInfo {
    pub base: String,
    pub maintainer: Option<String>,
    pub out_of_date: Option<i64>,
    pub last_modified: i64,
    pub votes: u32,
    pub popularity: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pkg {
    pub name: String,
    /// The repo, like `core` or `aur` on Arch, `bookworm-security` or `noble-updates` with apt.
    pub repo: String,
    /// `None` when the upgrade installs it for the first time.
    pub old: Option<String>,
    pub new: String,
    pub desc: String,
    pub download: u64,
    pub size_old: u64,
    pub size_new: u64,
    pub explicit: bool,
    pub required_by: Vec<String>,
    pub replaces: Vec<String>,
    /// Config files under /etc that this machine changed. The upgrade can write a .pacnew next to them, or dpkg asks.
    pub modified: Vec<String>,
    /// Provides of the installed and the new version. Shared libraries show as `libssl.so=3-64`.
    pub provides_old: Vec<String>,
    pub provides_new: Vec<String>,
    pub aur: Option<AurInfo>,
    pub kind: Change,
    pub notes: Vec<Note>,
    pub level: Level,
}

impl Pkg {
    pub fn new(name: &str, repo: &str, old: Option<&str>, new: &str) -> Pkg {
        Pkg {
            name: name.into(),
            repo: repo.into(),
            old: old.map(Into::into),
            new: new.into(),
            desc: String::new(),
            download: 0,
            size_old: 0,
            size_new: 0,
            explicit: false,
            required_by: Vec::new(),
            replaces: Vec::new(),
            modified: Vec::new(),
            provides_old: Vec::new(),
            provides_new: Vec::new(),
            aur: None,
            kind: version::change(old, new),
            notes: Vec::new(),
            level: Level::Routine,
        }
    }

    pub fn is_aur(&self) -> bool {
        self.aur.is_some() || self.repo == "aur"
    }

    pub fn size_delta(&self) -> i64 {
        self.size_new as i64 - self.size_old as i64
    }

    /// The page with the package's files, history and bug tracker.
    pub fn page(&self) -> String {
        if self.is_aur() {
            format!("https://aur.archlinux.org/packages/{}", self.name)
        } else {
            pm::page(&self.name)
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct News {
    pub title: String,
    pub link: String,
    pub date: i64,
    pub summary: String,
    /// Posted after the last full upgrade.
    pub unread: bool,
    /// Packages in this upgrade that the post is about.
    pub pkgs: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Helper {
    Yay,
    Paru,
    Pacman,
    /// `sudo` when it is installed, else `su`.
    Apt { sudo: bool },
    /// Homebrew runs as the person and needs no root.
    Brew,
}

impl Helper {
    pub fn detect() -> Helper {
        if pm::brew() {
            Helper::Brew
        } else if pm::apt() {
            Helper::Apt { sudo: system::has("sudo") }
        } else if system::has("yay") {
            Helper::Yay
        } else if system::has("paru") {
            Helper::Paru
        } else {
            Helper::Pacman
        }
    }

    pub fn command(self) -> &'static str {
        match self {
            Helper::Yay => "yay -Syu",
            Helper::Paru => "paru -Syu",
            Helper::Pacman => "sudo pacman -Syu",
            // The system lists can be days old, so apt updates them before it upgrades.
            Helper::Apt { sudo: true } => "sudo apt update && sudo apt full-upgrade",
            Helper::Apt { sudo: false } => "su -c 'apt update && apt full-upgrade'",
            Helper::Brew => "brew update && brew upgrade",
        }
    }

    /// The upgrade without a terminal and without questions. `sudo` is Upkeep's own, so the window asks for the password.
    pub fn background_upgrade(self) -> String {
        match self {
            Helper::Yay => format!("yay -Syu {YAY_QUIET}"),
            Helper::Paru => format!("paru -Syu {PARU_QUIET}"),
            Helper::Pacman => "sudo pacman -Syu --noconfirm --color never".into(),
            Helper::Apt { .. } => apt_background("full-upgrade", true),
            Helper::Brew => "brew upgrade".into(),
        }
    }
}

/// yay and paru build as the person and call sudo only to install. `--sudo sudo` skips a doas or pkexec
/// from their own config, so Upkeep's sudo asks. Review menus get their default answers.
pub const YAY_QUIET: &str = "--noconfirm --color never --sudo sudo --answerdiff None --answerclean None --answeredit None";
pub const PARU_QUIET: &str = "--noconfirm --color never --sudo sudo --skipreview";

/// apt without questions. Changed config files keep the person's version, like the default answer.
/// `update` first gets new package lists: the repos delete old files.
pub fn apt_background(args: &str, update: bool) -> String {
    let lists = if update { "apt-get update && " } else { "" };
    format!(
        "sudo env DEBIAN_FRONTEND=noninteractive sh -c '{lists}apt-get -y -o Dpkg::Options::=--force-confdef -o Dpkg::Options::=--force-confold {args}'"
    )
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Disk {
    pub free: u64,
    pub total: u64,
}

/// What an upgrade left for the person to do. A restart or a new login clears most of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct After {
    /// The packages that need a restart. `Some` when one is pending. apt does not always name them.
    pub reboot: Option<Vec<String>>,
    /// The packages that need a new login.
    pub relog: Vec<String>,
    /// AUR packages built against a library that is gone now.
    pub rebuild: Vec<String>,
    /// The .pacnew files that wait for a merge.
    pub pacnew: Vec<String>,
}

/// What the upgrades since `since` left to do. It never looks further back than the last boot.
pub fn after(since: i64) -> After {
    if pm::brew() {
        After::default()
    } else if pm::apt() {
        After { reboot: apt::pending_reboot(since), ..After::default() }
    } else {
        system::after(since)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub pkgs: Vec<Pkg>,
    pub news: Vec<News>,
    pub notes: Vec<Note>,
    pub last_upgrade: Option<i64>,
    pub checked: i64,
    pub disk: Option<Disk>,
    /// Leftover config copies: .pacnew on Arch, .dpkg-dist and .dpkg-old with apt.
    pub pacnew: Vec<String>,
    pub held: Vec<String>,
    /// `(name, version)` of packages the upgrade removes. Only apt plans removals.
    pub removed: Vec<(String, String)>,
    /// Upgrades apt keeps back. Phased ones are in `phased`, held ones in `held`.
    pub kept: Vec<String>,
    /// Ubuntu updates that wait for this machine's turn in the rollout.
    pub phased: Vec<String>,
    /// What earlier upgrades left to do.
    pub after: After,
    pub foreign_missing: Vec<String>,
    /// `(library, package)` from installed packages that this upgrade does not touch.
    pub other_libs: Vec<(String, String)>,
    pub plan_error: Option<String>,
    pub helper: Helper,
    /// Steps that failed without stopping the check, like the AUR being offline.
    pub problems: Vec<String>,
    pub verdict: Level,
}

impl Report {
    pub fn empty(helper: Helper) -> Report {
        Report {
            pkgs: Vec::new(),
            news: Vec::new(),
            notes: Vec::new(),
            last_upgrade: None,
            checked: date::now(),
            disk: None,
            pacnew: Vec::new(),
            held: Vec::new(),
            removed: Vec::new(),
            kept: Vec::new(),
            phased: Vec::new(),
            after: After::default(),
            foreign_missing: Vec::new(),
            other_libs: Vec::new(),
            plan_error: None,
            helper,
            problems: Vec::new(),
            verdict: Level::Routine,
        }
    }

    pub fn download(&self) -> u64 {
        self.pkgs.iter().map(|p| p.download).sum()
    }

    pub fn size_delta(&self) -> i64 {
        self.pkgs.iter().map(Pkg::size_delta).sum()
    }

    pub fn count(&self, f: impl Fn(&Pkg) -> bool) -> usize {
        self.pkgs.iter().filter(|p| f(p)).count()
    }

}

pub enum Msg {
    Step(String),
    /// Arch: `browse::repo::index` now has the newest repo packages.
    Synced,
    Done(Box<Result<Report, String>>),
}

/// `quiet`: nobody waits for this check, so a search and everything else goes first.
pub fn spawn(ctx: egui::Context, demo: bool, quiet: bool) -> Receiver<Msg> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        // On Linux this sets one thread, and the threads and programs it starts. Elsewhere it sets the whole app.
        #[cfg(target_os = "linux")]
        if quiet {
            // SAFETY: setpriority takes plain numbers. 0 is this thread.
            unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, 19) };
        }
        #[cfg(not(target_os = "linux"))]
        let _ = quiet;
        let send = |m: Msg| {
            let _ = tx.send(m);
            ctx.request_repaint();
        };
        let result = if demo { Ok(crate::demo::report()) } else { run(&send) };
        send(Msg::Done(Box::new(result)));
    });
    rx
}

/// Runs the check on this thread and prints each step to stderr. For `upkeep --check`.
pub fn run_now(demo: bool) -> Result<Report, String> {
    if demo {
        return Ok(crate::demo::report());
    }
    run(&|m: Msg| {
        if let Msg::Step(s) = m {
            eprintln!("{s}…");
        }
    })
}

fn step(send: &impl Fn(Msg), s: &str) {
    send(Msg::Step(s.into()));
}

fn run(send: &impl Fn(Msg)) -> Result<Report, String> {
    // A job drops the running check and starts a new one when it ends. Two at once fail on the lock of the private database.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    if pm::brew() {
        return run_brew(send);
    }
    if pm::apt() {
        return run_apt(send);
    }
    if !system::has("pacman") {
        return Err("Neither pacman nor apt is installed. Upkeep checks Arch Linux, Debian and Ubuntu systems.".into());
    }
    let mut r = Report::empty(Helper::detect());
    let local = pacman::installed()?;
    let foreign: HashSet<String> = pacman::foreign()?.into_iter().collect();
    // The AUR and the news are other servers, so they load while pacman syncs.
    let foreign_versions: HashMap<String, String> =
        foreign.iter().filter_map(|n| Some((n.clone(), local.get(n)?.clone()))).collect();
    let aur_job = std::thread::spawn(move || {
        let versions: HashMap<&str, &str> = foreign_versions.iter().map(|(n, v)| (n.as_str(), v.as_str())).collect();
        aur::check(&versions)
    });
    let news_job = std::thread::spawn(news::fetch);

    step(send, "Syncing a temporary package database");
    let db = pacman::sync_temp_db(&mut r.problems)?;
    if repo::save_index(&db.path).is_ok() {
        send(Msg::Synced);
    }

    step(send, "Planning the upgrade");
    let plan = pacman::plan(&db, &local);
    r.held = plan.held;
    r.plan_error = plan.error;
    let replace_prompts = plan.replaces;
    let mut pkgs = plan.pkgs;

    step(send, "Reading package details");
    let names: Vec<&str> = pkgs.iter().map(|p| p.name.as_str()).collect();
    let sync_info = pacman::sync_info(&db, &names);
    let upgrading: Vec<&str> = pkgs.iter().filter(|p| p.old.is_some()).map(|p| p.name.as_str()).collect();
    let local_info = pacman::local_info(&upgrading);
    for p in &mut pkgs {
        if let Some(s) = sync_info.get(&p.name) {
            p.desc = s.desc.clone();
            p.download = if p.download == 0 { s.download } else { p.download };
            p.size_new = s.size;
            if p.repo.is_empty() {
                p.repo = s.repo.clone();
            }
            p.provides_new = s.provides.clone();
            p.replaces = s.replaces.iter().filter(|x| local.contains_key(*x) && **x != p.name).cloned().collect();
        }
        if let Some(l) = local_info.get(&p.name) {
            p.size_old = l.size;
            p.explicit = l.explicit;
            p.required_by = l.required_by.clone();
            p.modified = l.modified.clone();
            p.provides_old = l.provides.clone();
        }
    }
    for (old, new) in replace_prompts {
        if let Some(p) = pkgs.iter_mut().find(|p| p.name == new)
            && !p.replaces.contains(&old)
        {
            p.replaces.push(old);
        }
    }

    let in_plan: HashSet<&str> = pkgs.iter().map(|p| p.name.as_str()).collect();
    r.other_libs = pacman::library_provides().into_iter().filter(|(_, n)| !in_plan.contains(n.as_str())).collect();

    step(send, "Checking the AUR");
    match aur_job.join().unwrap_or_else(|_| Err("the AUR check crashed".into())) {
        Ok(found) => {
            r.foreign_missing = found.missing;
            pkgs.extend(found.updates);
        }
        Err(e) => r.problems.push(format!("AUR check failed: {e}")),
    }

    step(send, "Reading Arch news");
    r.last_upgrade = system::last_upgrade();
    match news_job.join().unwrap_or_else(|_| Err("the news fetch crashed".into())) {
        Ok(items) => r.news = items,
        Err(e) => r.problems.push(format!("Arch news failed: {e}")),
    }
    r.pacnew = system::pacnew_files();
    r.after = after(0);
    r.disk = system::disk("/var/cache/pacman/pkg").or_else(|| system::disk("/"));
    r.pkgs = pkgs;
    r.checked = date::now();
    risk::assess(&mut r, &foreign);
    Ok(r)
}

fn run_apt(send: &impl Fn(Msg)) -> Result<Report, String> {
    let mut r = Report::empty(Helper::detect());
    step(send, "Refreshing the package lists in a private folder");
    let lists = apt::refresh(&mut r.problems);

    step(send, "Planning the upgrade");
    let mut plan = apt::plan(&lists);
    r.held = apt::held();
    r.plan_error = plan.error;
    r.removed = plan.removed;
    r.phased = plan.phased;
    r.kept = plan.kept.into_iter().filter(|n| !r.held.contains(n) && !r.phased.contains(n)).collect();

    step(send, "Reading package details");
    apt::details(&lists, &mut plan.pkgs);
    r.last_upgrade = apt::last_upgrade();
    r.pacnew = system::leftover_files(&["dpkg-dist", "dpkg-old", "ucf-dist", "ucf-old"]);
    r.after = after(0);
    r.disk = system::disk("/var/cache/apt/archives").or_else(|| system::disk("/"));
    r.pkgs = plan.pkgs;
    r.checked = date::now();
    risk::assess(&mut r, &HashSet::new());
    Ok(r)
}

fn run_brew(send: &impl Fn(Msg)) -> Result<Report, String> {
    if pm::brew_bin() == "brew" && !system::has("brew") {
        return Err("Homebrew is not installed. Upkeep checks Homebrew packages on macOS: see https://brew.sh.".into());
    }
    let mut r = Report::empty(Helper::Brew);
    step(send, "Updating the Homebrew lists");
    brew::refresh(&mut r.problems);

    step(send, "Planning the upgrade");
    let mut plan = brew::plan()?;
    r.held = plan.held;

    step(send, "Reading package details");
    brew::details(&mut plan.pkgs);

    step(send, "Looking for macOS updates");
    r.notes = brew::macos_updates();
    let prefix = if std::path::Path::new("/opt/homebrew").is_dir() { "/opt/homebrew" } else { "/usr/local" };
    r.disk = system::disk(prefix).or_else(|| system::disk("/"));
    r.pkgs = plan.pkgs;
    r.checked = date::now();
    risk::assess(&mut r, &HashSet::new());
    Ok(r)
}
