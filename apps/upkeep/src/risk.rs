//! Rules that mark what in an upgrade needs a person: news to read, prompts, restarts and AUR rebuilds.
//! The package names cover Arch and Debian. A name the system does not have never matches.

use std::cmp::Ordering;
use std::collections::HashSet;

use crate::check::{Helper, Level, News, Note, Pkg, Report};
use crate::date;
use crate::format;
use crate::pm;
use crate::version::{Change, major_minor, vercmp};

const DAY: i64 = 86_400;

const KERNELS: [&str; 6] = ["linux", "linux-lts", "linux-zen", "linux-hardened", "linux-rt", "linux-rt-lts"];
const CORE: [&str; 8] = ["glibc", "systemd", "systemd-libs", "dbus", "dbus-broker", "libc6", "libsystemd0", "dbus-daemon"];
const SESSION: [&str; 27] = [
    "mesa", "vulkan-radeon", "vulkan-intel", "nvidia", "nvidia-open", "nvidia-dkms", "nvidia-open-dkms", "nvidia-utils",
    "xorg-server", "xorg-xwayland", "wayland", "hyprland", "sway", "wlroots", "kwin", "plasma-workspace", "gnome-shell",
    "mutter", "pipewire", "wireplumber", "libgl1-mesa-dri", "mesa-vulkan-drivers", "xserver-xorg-core", "xwayland",
    "kwin-wayland", "kwin-x11", "nvidia-driver",
];
/// Interpreters keep modules in a folder named after the minor version. Modules for 3.14 do not load in 3.15.
const INTERPRETERS: [&str; 3] = ["python", "perl", "ruby"];

fn is_kernel(n: &str) -> bool {
    KERNELS.contains(&n) || n.starts_with("linux-cachyos") || debian_kernel(n)
}

/// Debian and Ubuntu install each kernel as a new package, like `linux-image-6.1.0-41-amd64`.
fn debian_kernel(n: &str) -> bool {
    n.starts_with("linux-image-")
}

fn interpreter_bump(p: &Pkg) -> bool {
    let Some(old) = &p.old else { return false };
    INTERPRETERS.contains(&p.name.as_str()) && major_minor(old) != major_minor(&p.new)
}

/// Shared libraries the installed version provides and the new version does not.
fn libs_gone(p: &Pkg) -> Vec<String> {
    p.provides_old.iter().filter(|x| x.contains(".so") && !p.provides_new.contains(x)).cloned().collect()
}

/// `libcrypto.so=3-64` reads as `libcrypto.so.3`.
fn lib_name(provide: &str) -> String {
    match provide.split_once('=') {
        Some((n, v)) => format!("{n}.{}", v.split('-').next().unwrap_or(v)),
        None => provide.to_string(),
    }
}

/// `a`, `a and b`, `a, b and c`, `a, b and 3 more`.
fn list(names: &[String], max: usize) -> String {
    match names.len() {
        0 => String::new(),
        n if n > max => format!("{} and {} more", names[..max].join(", "), n - max),
        1 => names[0].clone(),
        n => format!("{} and {}", names[..n - 1].join(", "), names[n - 1]),
    }
}

fn arrow(p: &Pkg) -> String {
    match &p.old {
        Some(o) => format!("{} → {}", major_minor(o), major_minor(&p.new)),
        None => p.new.clone(),
    }
}

/// `(name, version)` pairs from a title like `mkinitcpio >= 42 requires…` or `php ≥ 8.5.12`.
pub fn thresholds(title: &str) -> Vec<(String, String)> {
    let words: Vec<&str> = title.split_whitespace().collect();
    let clean = |s: &str| s.trim_matches(|c: char| !(c.is_ascii_alphanumeric() || "-_+.:".contains(c))).trim_end_matches('.').to_string();
    let mut out = Vec::new();
    for (i, w) in words.iter().enumerate() {
        for op in [">=", "≥"] {
            let Some(at) = w.find(op) else { continue };
            let (before, after) = (&w[..at], &w[at + op.len()..]);
            let name = if before.is_empty() { i.checked_sub(1).map(|j| words[j]) } else { Some(before) };
            let ver = if after.is_empty() { words.get(i + 1).copied() } else { Some(after) };
            if let (Some(n), Some(v)) = (name, ver) {
                let (n, v) = (clean(n).to_lowercase(), clean(v));
                if !n.is_empty() && v.starts_with(|c: char| c.is_ascii_digit()) {
                    out.push((n, v));
                }
            }
        }
    }
    out
}

/// Package names in a news title. "Arch Linux" is not the `linux` package.
fn mentioned(title: &str, p: &Pkg) -> bool {
    if p.name.len() < 3 {
        return false;
    }
    let t = title.to_lowercase().replace("arch linux", "");
    t.split(|c: char| !(c.is_ascii_alphanumeric() || "-_+.".contains(c))).any(|w| w.trim_end_matches('.') == p.name)
}

/// Security posts start with "Update to". The upgrade fixes those; it needs no extra step.
fn is_fix(n: &News) -> bool {
    let t = n.title.to_lowercase();
    t.starts_with("update to") && !t.contains("intervention")
}

pub fn assess(r: &mut Report, foreign: &HashSet<String>) {
    let now = r.checked;
    let since = r.last_upgrade.unwrap_or(now - 30 * DAY);
    // The check can bring its own global notes, like pending macOS updates.
    let mut global: Vec<Note> = std::mem::take(&mut r.notes);
    let apt = pm::apt();

    if let Some(e) = &r.plan_error {
        global.push(Note::new(
            Level::Attention,
            "conflict",
            format!("{} cannot plan the upgrade on its own. It asks you how to solve this, or stops: {e}", pm::title()),
        ));
    }

    // News: a post counts when the upgrade crosses its version, or when it is new and names a package.
    for n in &mut r.news {
        n.unread = n.date > since;
        let crossing = thresholds(&n.title);
        for p in r.pkgs.iter_mut() {
            let Some(old) = p.old.clone() else { continue };
            let crosses = crossing.iter().any(|(name, v)| {
                *name == p.name && vercmp(&old, v) == Ordering::Less && vercmp(&p.new, v) != Ordering::Less
            });
            if !(crosses || (n.unread && mentioned(&n.title, p))) {
                continue;
            }
            n.pkgs.push(p.name.clone());
            let note = if is_fix(n) {
                Note::new(Level::Routine, "security fix", format!("Fixes the issue in the Arch news post \u{201c}{}\u{201d}.", n.title))
            } else {
                Note::new(Level::Attention, "news", format!("Arch news: \u{201c}{}\u{201d}. Read it before you upgrade.", n.title))
            };
            p.notes.push(note.link(&n.link));
        }
        if !n.pkgs.is_empty() && !is_fix(n) {
            let text = format!("Read \u{201c}{}\u{201d} before you upgrade. It is about {}.", n.title, list(&n.pkgs, 3));
            global.push(Note::new(Level::Attention, "news", text).link(&n.link).items(n.pkgs.clone()));
        } else if n.unread && n.pkgs.is_empty() {
            let text = format!("Unread Arch news from {}: \u{201c}{}\u{201d}. It may not affect this machine.", date::day(n.date), n.title);
            global.push(Note::new(Level::Caution, "news", text).link(&n.link));
        }
    }

    // Who provides each library after the upgrade: new versions in the plan and untouched packages.
    let mut libs: std::collections::HashMap<String, String> = r.other_libs.iter().cloned().collect();
    for p in &r.pkgs {
        for x in p.provides_new.iter().filter(|x| x.contains(".so")) {
            libs.insert(x.clone(), p.name.clone());
        }
    }

    let mut reboot = Vec::new();
    let mut relog = Vec::new();
    let mut rebuild = Vec::new();
    let mut replaced = Vec::new();
    let mut configs = Vec::new();
    for p in r.pkgs.iter_mut() {
        let upgrade = p.old.is_some();
        let name = p.name.as_str();
        // Homebrew has formulae named bash or coreutils, but they are not the system's own.
        let linux = !pm::brew();
        if linux && is_kernel(name) && (upgrade || debian_kernel(name)) {
            reboot.push(p.name.clone());
            p.notes.push(Note::new(Level::Caution, "reboot", "New kernel. Restart after the upgrade. Until then, new USB, network or VPN modules may fail to load."));
        } else if linux && upgrade && CORE.contains(&name) {
            reboot.push(p.name.clone());
            p.notes.push(Note::new(Level::Caution, "reboot", "Core system part. Running programs keep the old copy until you restart."));
        }
        if linux && upgrade && SESSION.contains(&name) {
            relog.push(p.name.clone());
            p.notes.push(Note::new(Level::Caution, "log out", "Graphics or desktop part. Log out and in to use the new version."));
        }
        match name {
            _ if !linux => {}
            "grub" if upgrade => p.notes.push(Note::new(
                Level::Caution,
                "bootloader",
                "Pacman does not write GRUB to the boot partition. Run grub-install and grub-mkconfig if this release needs it.",
            )),
            "limine" if upgrade => p.notes.push(Note::new(Level::Caution, "bootloader", "Copy the new Limine EFI file to the boot partition, unless a hook does it.")),
            "refind" if upgrade => p.notes.push(Note::new(Level::Caution, "bootloader", "Run refind-install to put the new rEFInd on the boot partition.")),
            _ => {}
        }
        if !p.replaces.is_empty() {
            replaced.push(format!("{} with {}", p.replaces.join(", "), p.name));
            p.notes.push(Note::new(
                Level::Attention,
                "replaces",
                format!("Replaces {}. Pacman asks you to confirm the swap.", p.replaces.join(", ")),
            ));
        }
        if upgrade && !p.modified.is_empty() {
            configs.extend(p.modified.iter().cloned());
            let note = if apt {
                Note::new(
                    Level::Caution,
                    "conffile",
                    format!("You changed {}. If the package changes it too, dpkg stops and asks which version to keep.", p.modified.join(", ")),
                )
            } else {
                Note::new(
                    Level::Caution,
                    "pacnew",
                    format!("You changed {}. If the package changes it too, pacman saves its copy as .pacnew for you to merge.", p.modified.join(", ")),
                )
            };
            p.notes.push(note);
        }
        if apt && upgrade && p.repo.ends_with("-security") {
            p.notes.push(Note::new(Level::Routine, "security", format!("A security update from {}.", p.repo)));
        }
        let mut dependents: Vec<String> = p.required_by.iter().filter(|d| foreign.contains(*d)).cloned().collect();
        dependents.sort();
        let gone = libs_gone(p);
        let lost: Vec<String> = gone.iter().filter(|x| !libs.contains_key(*x)).map(|x| lib_name(x)).collect();
        let mut kept: Vec<String> = gone.iter().filter_map(|x| libs.get(x).cloned()).collect();
        kept.dedup();
        if !dependents.is_empty() && (interpreter_bump(p) || !lost.is_empty()) {
            let what = if lost.is_empty() {
                format!("{} {} moves its modules to a new folder", p.name, arrow(p))
            } else {
                format!("{} {} removes {}", p.name, arrow(p), list(&lost, 2))
            };
            let text = format!(
                "{what}. Rebuild {} after the upgrade, or {} can fail to start.",
                list(&dependents, 4),
                if dependents.len() == 1 { "it" } else { "they" }
            );
            rebuild.push((text.clone(), dependents.clone()));
            p.notes.push(Note::new(Level::Attention, "AUR rebuild", text));
        } else if !kept.is_empty() && !dependents.is_empty() {
            p.notes.push(Note::new(
                Level::Routine,
                "compat",
                format!(
                    "{} keeps the old {}, so {} built against it still run.",
                    list(&kept, 2),
                    list(&gone.iter().map(|x| lib_name(x)).collect::<Vec<_>>(), 2),
                    list(&dependents, 3),
                ),
            ));
        } else if upgrade && matches!(p.kind, Change::Major) {
            p.notes.push(Note::new(Level::Routine, "major", format!("Major version {}. Settings or behavior can change.", arrow(p))));
        }
        if p.kind == Change::Epoch {
            p.notes.push(Note::new(Level::Routine, "epoch", format!("The version scheme changed. {} handles it.", pm::title())));
        }
        if !upgrade && p.replaces.is_empty() {
            p.notes.push(Note::new(Level::Routine, "new", "Not installed yet. The upgrade adds it as a new dependency."));
        }
        if let Some(a) = &p.aur {
            p.notes.push(Note::new(Level::Routine, "AUR", "Builds on this machine from the AUR. Read the PKGBUILD changes before you build."));
            if a.maintainer.is_none() {
                p.notes.push(Note::new(Level::Caution, "orphan", "No maintainer in the AUR. Nobody reviews changes to it."));
            }
            if let Some(t) = a.out_of_date {
                p.notes.push(Note::new(Level::Routine, "flagged", format!("Flagged out of date on {}.", date::day(t))));
            }
        }
        p.level = p.notes.iter().map(|n| n.level).max().unwrap_or(Level::Routine);
    }

    for (text, deps) in rebuild {
        global.push(Note::new(Level::Attention, "AUR rebuild", text).items(deps));
    }
    if !replaced.is_empty() {
        let text = format!("Pacman asks before it replaces {}.", list(&replaced, 3));
        global.push(Note::new(Level::Attention, "replaces", text).items(replaced));
    }
    if let Some(d) = r.disk {
        let need = r.download() + r.size_delta().max(0) as u64;
        // Pacman keeps the downloads in its cache and needs room to unpack them as well.
        if need > 0 && d.free < need + need / 10 + 256 * 1024 * 1024 {
            let text = format!("The upgrade needs about {}, and only {} is free.", format::size(need), format::size(d.free));
            global.push(Note::new(Level::Attention, "disk", text));
        }
    }
    if !reboot.is_empty() {
        global.push(Note::new(Level::Caution, "reboot", format!("Restart after the upgrade for the new {}.", list(&reboot, 3))).items(reboot));
    }
    if !relog.is_empty() {
        global.push(Note::new(Level::Caution, "log out", format!("Log out and in after the upgrade for the new {}.", list(&relog, 3))).items(relog));
    }
    if !configs.is_empty() && apt {
        let text = format!(
            "{} you changed can make dpkg stop and ask which version to keep. Answer in the terminal.",
            format::count(configs.len(), "config file", "config files")
        );
        global.push(Note::new(Level::Caution, "conffile", text).items(configs));
    } else if !configs.is_empty() {
        let text = format!(
            "{} you changed can get a .pacnew. Merge it with pacdiff after the upgrade.",
            format::count(configs.len(), "config file", "config files")
        );
        global.push(Note::new(Level::Caution, "pacnew", text).items(configs));
    }
    if !r.pacnew.is_empty() && apt {
        let text = format!(
            "Earlier upgrades left {} next to your configs. Compare each with the config, keep what you need, then delete it.",
            format::count(r.pacnew.len(), "dpkg copy", "dpkg copies")
        );
        global.push(Note::new(Level::Caution, "leftover", text).items(r.pacnew.clone()));
    } else if !r.pacnew.is_empty() {
        let text = format!(
            "{} from earlier upgrades still wait for a merge. Run pacdiff.",
            format::count(r.pacnew.len(), ".pacnew file", ".pacnew files")
        );
        global.push(Note::new(Level::Caution, "pacnew", text).items(r.pacnew.clone()));
    }
    if let Some(t) = r.last_upgrade.filter(|_| !apt) {
        let days = (now - t) / DAY;
        if days > 30 && !r.pkgs.is_empty() {
            let text = format!(
                "The last full upgrade was {days} days ago. If signature checks fail, run sudo pacman -Sy archlinux-keyring first, then upgrade."
            );
            global.push(Note::new(Level::Caution, "long gap", text));
        }
    }
    if !r.held.is_empty() {
        let text = if pm::brew() {
            format!("brew pin keeps {} at the installed version. brew upgrade skips it.", list(&r.held, 3))
        } else if apt {
            format!("apt-mark hold keeps {} at the installed version. Check that the rest still works with it.", list(&r.held, 3))
        } else {
            format!(
                "IgnorePkg holds back {}. Arch does not support partial upgrades, so check that the rest still works with it.",
                list(&r.held, 3)
            )
        };
        global.push(Note::new(Level::Caution, "held", text).items(r.held.clone()));
    }
    if !r.removed.is_empty() {
        let names: Vec<String> = r.removed.iter().map(|(n, _)| n.clone()).collect();
        let text = format!("The upgrade removes {}. Check that you do not need {}.", list(&names, 3), if names.len() == 1 { "it" } else { "them" });
        global.push(Note::new(Level::Attention, "removes", text).items(names));
    }
    if !r.kept.is_empty() {
        let text = format!(
            "apt keeps back {}: it cannot install the new {} with the rest. apt full-upgrade shows why.",
            list(&r.kept, 3),
            if r.kept.len() == 1 { "version" } else { "versions" }
        );
        global.push(Note::new(Level::Caution, "kept back", text).items(r.kept.clone()));
    }
    if let Some(pkgs) = &r.pending_reboot {
        let text = if pkgs.is_empty() {
            "An earlier upgrade asks for a restart.".to_string()
        } else {
            format!("An earlier upgrade of {} asks for a restart.", list(pkgs, 3))
        };
        global.push(Note::new(Level::Caution, "reboot", text).items(pkgs.clone()));
    }
    if !r.phased.is_empty() {
        let text = format!(
            "Ubuntu rolls out {} to a share of machines at a time. apt installs {} when this machine's turn comes.",
            list(&r.phased, 3),
            if r.phased.len() == 1 { "it" } else { "them" }
        );
        global.push(Note::new(Level::Routine, "phased", text).items(r.phased.clone()));
    }
    let aur: Vec<String> = r.pkgs.iter().filter(|p| p.aur.is_some()).map(|p| p.name.clone()).collect();
    if !aur.is_empty() && r.helper == Helper::Pacman {
        let text = "pacman -Syu does not update AUR packages. Install yay or paru, or build them with makepkg.";
        global.push(Note::new(Level::Caution, "AUR", text).items(aur.clone()));
    }
    for e in &r.problems {
        global.push(Note::new(Level::Caution, "check", e.clone()));
    }
    if !aur.is_empty() {
        let text = format!(
            "{} build on this machine. Read the PKGBUILD changes when the helper shows them.",
            format::count(aur.len(), "AUR package", "AUR packages")
        );
        global.push(Note::new(Level::Routine, "AUR", text).items(aur));
    }
    if !r.foreign_missing.is_empty() {
        let text = format!(
            "{} not in the AUR, so nothing checks them for updates.",
            format::count(r.foreign_missing.len(), "foreign package is", "foreign packages are")
        );
        global.push(Note::new(Level::Routine, "not in AUR", text).items(r.foreign_missing.clone()));
    }

    global.sort_by_key(|n| std::cmp::Reverse(n.level));
    let pkg_max = r.pkgs.iter().map(|p| p.level).max();
    let note_max = global.iter().map(|n| n.level).max();
    r.verdict = pkg_max.max(note_max).unwrap_or(Level::Routine);
    r.notes = global;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check::{AurInfo, Disk};

    fn report(pkgs: Vec<Pkg>) -> Report {
        let mut r = Report::empty(Helper::Yay);
        r.checked = 2_000_000_000;
        r.last_upgrade = Some(r.checked - 10 * DAY);
        r.pkgs = pkgs;
        r
    }

    fn news(title: &str, days_ago: i64) -> News {
        News { title: title.into(), link: "https://archlinux.org/news/x/".into(), date: 2_000_000_000 - days_ago * DAY, summary: String::new(), unread: false, pkgs: vec![] }
    }

    fn pkg(name: &str, old: &str, new: &str) -> Pkg {
        Pkg::new(name, "core", Some(old), new)
    }

    #[test]
    fn library_bump_with_aur_dependents_needs_attention() {
        let mut icu = pkg("icu", "77.1-1", "78.1-1");
        icu.required_by = vec!["libxml2".into(), "aur-thing".into()];
        icu.provides_old = vec!["libicuuc.so=77-64".into()];
        icu.provides_new = vec!["libicuuc.so=78-64".into()];
        let mut r = report(vec![icu, pkg("curl", "8.23.0-1", "8.23.0-2")]);
        assess(&mut r, &HashSet::from(["aur-thing".to_string()]));
        assert_eq!(r.verdict, Level::Attention);
        assert_eq!(r.pkgs[0].level, Level::Attention);
        let note = r.pkgs[0].notes.iter().find(|n| n.tag == "AUR rebuild").unwrap();
        assert!(note.text.contains("aur-thing") && note.text.contains("libicuuc.so.77"), "{}", note.text);
        assert_eq!(r.pkgs[1].level, Level::Routine);
    }

    #[test]
    fn a_compat_package_keeps_the_old_library() {
        let mut openssl = pkg("openssl", "3.6.5-1", "4.1.0-1");
        openssl.required_by = vec!["php84-openssl".into()];
        openssl.provides_old = vec!["libssl.so=3-64".into()];
        openssl.provides_new = vec!["libssl.so=4-64".into()];
        let mut compat = Pkg::new("openssl-3", "core", None, "3.6.5-1");
        compat.provides_new = vec!["libssl.so=3-64".into()];
        let mut r = report(vec![openssl, compat]);
        assess(&mut r, &HashSet::from(["php84-openssl".to_string()]));
        assert_eq!(r.pkgs[0].level, Level::Routine);
        assert!(r.pkgs[0].notes.iter().any(|n| n.tag == "compat" && n.text.contains("openssl-3")));
    }

    #[test]
    fn a_major_program_update_is_no_rebuild() {
        let mut rg = pkg("ripgrep", "15.2.0-1", "16.0.0-1");
        rg.required_by = vec!["opencode-beta".into()];
        let mut r = report(vec![rg]);
        assess(&mut r, &HashSet::from(["opencode-beta".to_string()]));
        assert_eq!(r.pkgs[0].level, Level::Routine);
        assert_eq!(r.pkgs[0].notes[0].tag, "major");
    }

    #[test]
    fn python_minor_counts_as_abi() {
        let mut py = pkg("python", "3.14.10-1", "3.15.0-1");
        py.required_by = vec!["python-aur-thing".into()];
        let mut r = report(vec![py]);
        assess(&mut r, &HashSet::from(["python-aur-thing".to_string()]));
        assert_eq!(r.pkgs[0].level, Level::Attention);
        let mut py = pkg("python", "3.14.9-1", "3.14.10-1");
        py.required_by = vec!["python-aur-thing".into()];
        let mut r = report(vec![py]);
        assess(&mut r, &HashSet::from(["python-aur-thing".to_string()]));
        assert_eq!(r.pkgs[0].level, Level::Routine);
    }

    #[test]
    fn kernel_asks_for_a_restart() {
        let mut r = report(vec![pkg("linux", "7.2.14.arch1-1", "7.3.6.arch1-1"), pkg("linux-firmware", "20261019-1", "20261124-1")]);
        assess(&mut r, &HashSet::new());
        assert_eq!(r.verdict, Level::Caution);
        assert_eq!(r.pkgs[0].notes[0].tag, "reboot");
        assert_eq!(r.pkgs[1].level, Level::Routine);
        assert!(r.notes.iter().any(|n| n.tag == "reboot" && n.items == ["linux"]));
    }

    #[test]
    fn news_thresholds() {
        assert_eq!(thresholds("Mkinitcpio >=42 requires manual intervention"), [("mkinitcpio".into(), "42".into())]);
        assert_eq!(thresholds("virtualbox-ext-vnc >= 7.2.12-2 requires manual intervention"), [("virtualbox-ext-vnc".into(), "7.2.12-2".into())]);
        assert_eq!(thresholds("Update to php ≥ 8.5.12 and/or php-legacy ≥ 8.3.36 to prevent"), [("php".into(), "8.5.12".into()), ("php-legacy".into(), "8.3.36".into())]);
        assert!(thresholds("Active AUR malicious packages incident").is_empty());
    }

    #[test]
    fn old_news_counts_when_the_upgrade_crosses_its_version() {
        let mut r = report(vec![pkg("mkinitcpio", "41-1", "42-2"), pkg("linux", "7.2-1", "7.3-1")]);
        r.news = vec![news("Mkinitcpio >=42 requires manual intervention", 60), news("Arch Linux drops something", 2)];
        assess(&mut r, &HashSet::new());
        assert_eq!(r.pkgs[0].level, Level::Attention);
        assert!(r.news[1].unread);
        // "Arch Linux" in a title is not about the linux package.
        assert!(!r.pkgs[1].notes.iter().any(|n| n.tag == "news"));
        assert!(r.notes.iter().any(|n| n.tag == "news" && n.level == Level::Caution));
    }

    #[test]
    fn security_news_is_a_fix_not_a_task() {
        let mut r = report(vec![pkg("php", "8.5.11-1", "8.5.12-1")]);
        r.news = vec![news("Update to php ≥ 8.5.12 to prevent remote code execution", 40)];
        assess(&mut r, &HashSet::new());
        assert_eq!(r.pkgs[0].level, Level::Routine);
        assert_eq!(r.pkgs[0].notes[0].tag, "security fix");
    }

    #[test]
    fn disk_orphans_and_replacements() {
        let mut big = pkg("texlive", "1-1", "2-1");
        big.download = 3 << 30;
        let mut aur = Pkg::new("tool-bin", "aur", Some("1.0-1"), "1.1-1");
        aur.aur = Some(AurInfo { base: "tool-bin".into(), maintainer: None, out_of_date: None, last_modified: 0, votes: 0, popularity: 0.0 });
        let mut new = Pkg::new("new-tool", "extra", None, "2.0-1");
        new.replaces = vec!["old-tool".into()];
        let mut r = report(vec![big, aur, new]);
        r.disk = Some(Disk { free: 1 << 30, total: 100 << 30 });
        assess(&mut r, &HashSet::new());
        assert!(r.notes.iter().any(|n| n.tag == "disk" && n.level == Level::Attention));
        assert_eq!(r.pkgs[1].level, Level::Caution);
        assert_eq!(r.pkgs[2].level, Level::Attention);
        assert!(!r.pkgs[2].notes.iter().any(|n| n.tag == "new"));
    }
}
