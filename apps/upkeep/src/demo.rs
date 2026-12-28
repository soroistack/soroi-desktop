//! A made-up upgrade for screenshots. It goes through the real rules, so the notes are real output.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::check::{After, AurInfo, Disk, Helper, News, Pkg, Report};
use crate::date;
use crate::risk;

pub const HOST: &str = "workstation";

/// Made-up yay output for `--demo --run`: PKGBUILDs, the AUR sources with curl's meter, the repo packages,
/// then the AUR builds.
/// It waits a moment after 14 installs, so a screenshot catches it running.
pub const JOB_SCRIPT: &str = r#"P='openssl openssl-3 icu python pacman mkinitcpio wireplumber linux glibc systemd mesa hyprland linux-firmware linux-firmware-amdgpu coreutils curl fakeroot ffmpeg git docker github-cli go python-dateutil clang bluez dbus qt6-base vlc-plugin-ffmpeg vlc-plugin-pulse waybar lib32-mesa'
A='brave-bin slack-desktop mailpit-bin sqlit'
n=$(echo $P | wc -w)
echo ':: Synchronizing package databases...'; echo ' core downloading...'; echo ' extra downloading...'
i=0; for a in $A; do i=$((i+1)); echo ":: ($i/4) Downloaded PKGBUILD: $a"; done
for a in $A; do echo "==> Making package: $a 1.0-1"; echo '==> Retrieving sources...'; echo "  -> Downloading $a-1.0.tar.gz..."
echo '  % Total    % Received % Xferd  Average Speed  Time    Time    Time   Current'; for pc in 0 15 30 45 60 75 90 100; do printf '\r%3d  48.0M %3d  %d.0M   0      0  6.20M      0   00:08   00:02   00:06   7.10M' "$pc" "$pc" "$((pc*48/100))"; sleep 0.1; done; printf '\r\n'
echo '==> Validating source files with sha256sums...'; done
echo 'resolving dependencies...'; echo 'looking for conflicting packages...'
printf 'Packages (%s)' "$n"; for p in $P; do printf ' %s-1.0-1' "$p"; done; echo
echo ':: Retrieving packages...'
set -- $P; i=0; while [ $# -gt 0 ]; do g=''; k=0; while [ $# -gt 0 ] && [ $k -lt 3 ]; do g="$g $1"; shift; k=$((k+1)); done
for st in 1 2 3 4 5; do j=0; for p in $g; do j=$((j+1)); pc=$((st*25 - j*12)); [ $pc -lt 0 ] && pc=0; [ $st -eq 5 ] && pc=100; sz=$((4 + j*9)); printf ' %s-1.0-1-x86_64   %d.%d MiB  %d.%d MiB/s 00:0%d [######-----] %3d%%\r\n' "$p" "$((sz*pc/100))" "$((pc%10))" "$((2+j))" "$((st+j))" "$((5-st))" "$pc"; done
printf ' Total (%2d/%d)   %d.0 MiB  11.4 MiB/s 00:%02d [####-------] %3d%%\r\n' "$i" "$n" "$((i*13 + st*5))" "$(( (n-i)/2 ))" "$(( (i*100 + st*k*20)/n ))"; sleep 0.12; done; i=$((i+k)); done; echo
i=0; for p in $P; do i=$((i+1)); echo "($i/$n) checking package integrity"; done
echo ':: Processing package changes...'
i=0; for p in $P; do i=$((i+1)); echo "($i/$n) upgrading $p"; sleep 0.15; [ $i -eq 14 ] && sleep 4; done
echo ':: Running post-transaction hooks...'; echo '(1/2) Arming ConditionNeedsUpdate...'
for a in $A; do echo "==> Making package: $a 1.0-1"; echo '==> Checking runtime dependencies...'; echo '==> Retrieving sources...'; sleep 1; echo "==> Finished making: $a 1.0-1"; done
i=0; for a in $A; do i=$((i+1)); echo "($i/4) upgrading $a"; done
echo ':: Running post-transaction hooks...'; echo '(1/1) Updating desktop file MIME type cache...'"#;
const MIB: u64 = 1024 * 1024;
const DAY: i64 = 86_400;

fn pkg(repo: &str, name: &str, old: Option<&str>, new: &str, desc: &str, dl_kib: u64, size_mib: f64) -> Pkg {
    let mut p = Pkg::new(name, repo, old, new);
    p.desc = desc.into();
    p.download = dl_kib * 1024;
    p.size_new = (size_mib * MIB as f64) as u64;
    p.size_old = if old.is_some() { (size_mib * 0.97 * MIB as f64) as u64 } else { 0 };
    p
}

fn aur(name: &str, old: &str, new: &str, desc: &str, maintainer: Option<&str>, votes: u32, days_ago: i64) -> Pkg {
    let mut p = Pkg::new(name, "aur", Some(old), new);
    p.desc = desc.into();
    p.aur = Some(AurInfo {
        base: name.into(),
        maintainer: maintainer.map(Into::into),
        out_of_date: None,
        last_modified: date::now() - days_ago * DAY,
        votes,
        popularity: votes as f32 / 40.0,
    });
    p
}

static UPGRADED: AtomicBool = AtomicBool::new(false);

/// The made-up upgrade ran. The next check finds no updates, only what the upgrade left to do.
pub fn upgraded() -> After {
    UPGRADED.store(true, Ordering::Relaxed);
    after()
}

fn after() -> After {
    After {
        reboot: Some(["glibc", "linux", "systemd"].map(String::from).to_vec()),
        pacnew: vec!["/etc/pacman.conf.pacnew".into()],
        ..After::default()
    }
}

pub fn report() -> Report {
    let now = date::now();
    let mut r = Report::empty(Helper::Yay);
    r.checked = now;
    if UPGRADED.load(Ordering::Relaxed) {
        r.last_upgrade = Some(now);
        r.after = after();
        return r;
    }
    r.last_upgrade = Some(now - 26 * DAY);
    r.disk = Some(Disk { free: 182 * 1024 * MIB, total: 476 * 1024 * MIB });
    r.pacnew = vec!["/etc/pacman.d/mirrorlist.pacnew".into()];

    let mut openssl = pkg("core", "openssl", Some("3.6.5-1"), "4.1.0-1", "The Open Source toolkit for Secure Sockets Layer and Transport Layer Security", 6_420, 28.4);
    openssl.required_by = ["curl", "git", "openssh", "python", "php84-openssl", "systemd", "sudo"].map(String::from).to_vec();
    openssl.provides_old = vec!["libcrypto.so=3-64".into(), "libssl.so=3-64".into()];
    openssl.provides_new = vec!["libcrypto.so=4-64".into(), "libssl.so=4-64".into()];
    let mut openssl3 = pkg("core", "openssl-3", None, "3.6.5-1", "The Open Source toolkit for SSL and TLS, version 3 libraries", 2_900, 9.1);
    openssl3.provides_new = openssl.provides_old.clone();
    let mut icu = pkg("core", "icu", Some("77.1-1"), "78.1-1", "International Components for Unicode library", 11_200, 41.0);
    icu.required_by = ["libxml2", "harfbuzz-icu", "qt6-base", "zoom"].map(String::from).to_vec();
    icu.provides_old = vec!["libicuuc.so=77-64".into(), "libicui18n.so=77-64".into()];
    icu.provides_new = vec!["libicuuc.so=78-64".into(), "libicui18n.so=78-64".into()];
    let mut python = pkg("core", "python", Some("3.14.9-1"), "3.14.10-1", "The Python programming language", 18_900, 92.1);
    python.required_by = vec!["python-pipx".into(), "python-requests".into()];
    let mut pacman = pkg("core", "pacman", Some("7.1.0.r9.g54d9411-3"), "7.1.0.r9.g54d9411-4", "A library-based package manager with dependency support", 940, 4.6);
    pacman.modified = vec!["/etc/pacman.conf".into()];
    pacman.explicit = true;
    let mut mkinit = pkg("core", "mkinitcpio", Some("41-3"), "42-1", "Modular initramfs image creation utility", 52, 0.2);
    mkinit.explicit = true;
    let mut wireplumber = pkg("extra", "wireplumber", None, "0.5.13-1", "Session and policy manager implementation for PipeWire", 412, 2.1);
    wireplumber.replaces = vec!["pipewire-media-session".into()];
    let mut linux = pkg("core", "linux", Some("7.2.14.arch1-1"), "7.3.6.arch1-1", "The Linux kernel and modules", 148_200, 152.0);
    linux.explicit = true;

    r.pkgs = vec![
        openssl,
        icu,
        linux,
        pkg("core", "glibc", Some("2.44+r50+g1848099f063e-1"), "2.44+r78+gfcfb867c58ab-1", "GNU C Library", 10_630, 50.7),
        pkg("core", "systemd", Some("259.4-1"), "259.6-1", "system and service manager", 9_380, 32.2),
        mkinit,
        pacman,
        python,
        pkg("extra", "mesa", Some("1:26.2.6-1"), "1:26.3.1-3", "Open-source OpenGL drivers", 22_600, 118.0),
        pkg("extra", "hyprland", Some("0.57.1-1"), "0.57.2-2", "a highly customizable dynamic tiling Wayland compositor", 2_380, 9.8),
        wireplumber,
        openssl3,
        pkg("core", "linux-firmware", Some("20261019-1"), "20261124-1", "Firmware files for Linux", 412, 0.1),
        pkg("core", "linux-firmware-amdgpu", Some("20261019-1"), "20261124-1", "Firmware for AMD GPUs", 31_400, 44.0),
        pkg("core", "coreutils", Some("9.12-2"), "9.12-3", "The basic file, shell and text manipulation utilities", 2_600, 16.2),
        pkg("core", "curl", Some("8.23.0-1"), "8.23.0-2", "command line tool and library for transferring data with URLs", 1_310, 2.0),
        pkg("core", "fakeroot", Some("1:2.1.4-1"), "2:1.37.2-1", "Tool for simulating superuser privileges", 77, 0.1),
        pkg("extra", "ffmpeg", Some("2:9.0.2-2"), "2:9.1-2", "Complete solution to record, convert and stream audio and video", 11_900, 41.3),
        pkg("extra", "git", Some("2.56.0-1"), "2.56.1-1", "the fast distributed version control system", 7_400, 31.0),
        pkg("extra", "docker", Some("1:29.9.2-1"), "1:29.10.1-1", "Pack, ship and run any application as a lightweight container", 25_800, 98.7),
        pkg("extra", "github-cli", Some("2.102.1-1"), "2.106.0-1", "The GitHub CLI", 13_100, 48.2),
        pkg("extra", "go", Some("2:1.27.3-1"), "2:1.27.4-1", "Core compiler tools for the Go programming language", 64_100, 228.0),
        pkg("extra", "python-dateutil", Some("2.9.0-8"), "4.0.0-1", "Provides powerful extensions to the standard datetime module", 290, 1.4),
        pkg("extra", "clang", Some("23.1.4-1"), "23.1.5-1", "C language family frontend for LLVM", 31_300, 141.0),
        pkg("extra", "bluez", Some("5.87-2"), "5.88-1", "Daemons for the bluetooth protocol stack", 1_120, 4.1),
        pkg("extra", "dbus", Some("1.16.2-2"), "1.16.4-1", "Freedesktop.org message bus system", 290, 1.0),
        pkg("extra", "qt6-base", Some("6.11.1-1"), "6.11.2-1", "A cross-platform application and UI framework", 15_200, 66.0),
        pkg("extra", "vlc-plugin-ffmpeg", None, "4.0.0-1", "FFmpeg plugin for VLC", 610, 2.3),
        pkg("extra", "vlc-plugin-pulse", None, "4.0.0-1", "PulseAudio output plugin for VLC", 36, 0.1),
        pkg("extra", "waybar", Some("0.15.0-2"), "0.15.0-3", "Highly customizable Wayland bar", 360, 1.6),
        pkg("multilib", "lib32-mesa", Some("1:26.2.6-1"), "1:26.3.1-3", "Open-source OpenGL drivers (32-bit)", 19_800, 102.0),
        aur("brave-bin", "1:1.98.63-1", "1:1.100.59-1", "Web browser that blocks ads and trackers by default", Some("alerque"), 820, 5),
        aur("slack-desktop", "4.53.276-1", "4.53.292-1", "Slack Desktop (Beta) for Linux", Some("frealgagu"), 392, 9),
        aur("mailpit-bin", "1.31.1-1", "1.34.0-1", "An email and SMTP testing tool with API for developers", Some("dlh"), 9, 11),
        aur("sqlit", "1.6.5-1", "1.7.0-1", "A lightweight SQLite browser for the terminal", None, 3, 2),
    ];
    for p in &mut r.pkgs {
        if p.aur.is_some() {
            p.size_old = 80 * MIB;
            p.size_new = 82 * MIB;
        }
    }
    r.foreign_missing = vec!["my-scripts".into()];
    r.news = vec![
        News {
            title: "Mkinitcpio >=42 requires manual intervention for TPM2-based unlocking of LUKS devices".into(),
            link: "https://archlinux.org/news/mkinitcpio-42-requires-manual-intervention-for-tpm2-based-unlocking-of-luks-devices/".into(),
            date: now - 34 * DAY,
            summary: "Starting with package version 42-1, the sd-encrypt hook no longer pulls in TPM2 support. Add the tpm2 hook to HOOKS in mkinitcpio.conf before you upgrade.".into(),
            unread: false,
            pkgs: vec![],
        },
        News {
            title: "Update to ca-certificates-mozilla ≥ 3.131.1-1 to prevent man-in-the-middle attacks".into(),
            link: "https://archlinux.org/news/".into(),
            date: now - 40 * DAY,
            summary: String::new(),
            unread: false,
            pkgs: vec![],
        },
        News {
            title: "Active AUR malicious packages incident".into(),
            link: "https://archlinux.org/news/active-aur-malicious-packages-incident/".into(),
            date: now - 130 * DAY,
            summary: String::new(),
            unread: false,
            pkgs: vec![],
        },
    ];
    let foreign: HashSet<String> = ["php84-openssl", "zoom", "brave-bin", "slack-desktop", "mailpit-bin", "sqlit", "my-scripts"].map(String::from).into();
    risk::assess(&mut r, &foreign);
    r
}
