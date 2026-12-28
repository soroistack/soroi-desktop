//! Facts about this machine: the last upgrade and what it left to do, leftover .pacnew or .dpkg-dist files and free disk space.

use std::ffi::CString;
use std::path::Path;

use super::{After, Disk};
use crate::date;
use crate::risk;

pub fn has(prog: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| std::env::split_paths(&paths).any(|d| d.join(prog).is_file()))
}

/// Time of the last `pacman -Syu` that changed packages. Runs that stopped at the prompt do not count.
pub fn last_upgrade() -> Option<i64> {
    let log = std::fs::read_to_string("/var/log/pacman.log").ok()?;
    last_upgrade_in(&log)
}

fn last_upgrade_in(log: &str) -> Option<i64> {
    let mut found = None;
    let mut pending: Option<i64> = None;
    for line in log.lines() {
        if line.contains("[PACMAN] starting full system upgrade") {
            pending = line.strip_prefix('[').and_then(|l| l.split(']').next()).and_then(date::parse_log);
        } else if line.contains("[ALPM] transaction started") {
            if let Some(t) = pending.take() {
                found = Some(t);
            }
        } else if line.contains("[PACMAN] Running") {
            pending = None;
        }
    }
    found
}

/// What pacman's upgrades since `since` and since the last boot left to do.
pub fn after(since: i64) -> After {
    let (Ok(log), Some(boot)) = (std::fs::read_to_string("/var/log/pacman.log"), boot_time()) else { return After::default() };
    let login = login_time(boot).unwrap_or(boot);
    let mut a = after_in(&log, boot.max(since), login.max(since));
    a.pacnew.retain(|f| Path::new(f).exists());
    a
}

fn after_in(log: &str, boot: i64, login: i64) -> After {
    let mut a = After::default();
    let mut reboot = Vec::new();
    for line in log.lines().rev() {
        let Some((time, what)) = line.strip_prefix('[').and_then(|l| l.split_once("] [ALPM] ")) else { continue };
        let Some(t) = date::parse_log(time) else { continue };
        if t < boot {
            break;
        }
        if let Some(name) = what.strip_prefix("upgraded ").and_then(|w| w.split(' ').next()) {
            if risk::needs_reboot(name) {
                reboot.push(name.to_string());
            }
            if t >= login && risk::needs_relog(name) {
                a.relog.push(name.to_string());
            }
        } else if let Some((_, file)) = what.strip_prefix("warning: ").and_then(|w| w.split_once(" installed as "))
            && file.ends_with(".pacnew")
        {
            a.pacnew.push(file.to_string());
        }
    }
    for v in [&mut reboot, &mut a.relog, &mut a.pacnew] {
        v.sort();
        v.dedup();
    }
    a.reboot = Some(reboot).filter(|v| !v.is_empty());
    a
}

fn boot_time() -> Option<i64> {
    std::fs::read_to_string("/proc/stat").ok()?.lines().find_map(|l| l.strip_prefix("btime "))?.trim().parse().ok()
}

/// When this desktop session started: the start time of its first process.
fn login_time(boot: i64) -> Option<i64> {
    let id = std::env::var("XDG_SESSION_ID").ok()?;
    let out = std::process::Command::new("loginctl").args(["show-session", &id, "-p", "Leader", "--value"]).output().ok()?;
    let stat = std::fs::read_to_string(format!("/proc/{}/stat", String::from_utf8_lossy(&out.stdout).trim())).ok()?;
    // The name in the second field can have spaces. The start time is the 20th field after it, in clock ticks since boot.
    let ticks: i64 = stat.rsplit_once(')')?.1.split_whitespace().nth(19)?.parse().ok()?;
    // SAFETY: sysconf only reads a constant of the system.
    Some(boot + ticks / unsafe { libc::sysconf(libc::_SC_CLK_TCK) })
}

/// .pacnew files under /etc that wait for a merge.
pub fn pacnew_files() -> Vec<String> {
    leftover_files(&["pacnew"])
}

/// Files under /etc with one of these extensions, like the `.dpkg-dist` copies dpkg leaves.
pub fn leftover_files(exts: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    walk(Path::new("/etc"), exts, &mut out, 0);
    out.sort();
    out
}

fn walk(dir: &Path, exts: &[&str], out: &mut Vec<String>, depth: usize) {
    if depth > 8 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        let p = e.path();
        if ft.is_dir() {
            walk(&p, exts, out, depth + 1);
        } else if ft.is_file() && p.extension().and_then(|x| x.to_str()).is_some_and(|x| exts.contains(&x)) {
            out.push(p.to_string_lossy().into_owned());
        }
    }
}

pub fn disk(path: &str) -> Option<Disk> {
    let c = CString::new(path).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: statvfs reads the path and writes only into s.
    if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
        return None;
    }
    let bs = s.f_frsize as u64;
    Some(Disk { free: s.f_bavail as u64 * bs, total: s.f_blocks as u64 * bs })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_upgrades_that_changed_nothing() {
        let log = "\
[2026-11-04T21:56:18+0200] [PACMAN] starting full system upgrade
[2026-11-04T21:57:00+0200] [ALPM] transaction started
[2026-11-18T16:57:48+0200] [PACMAN] starting full system upgrade
[2026-11-18T16:58:00+0200] [PACMAN] Running 'pacman -S foo'
[2026-11-18T16:58:01+0200] [ALPM] transaction started
";
        let t = last_upgrade_in(log).unwrap();
        assert_eq!(date::day(t), "4 Nov 2026");
    }

    #[test]
    fn a_restart_and_a_login_clear_what_an_upgrade_left() {
        let log = "\
[2026-12-01T10:00:00+0000] [ALPM] upgraded glibc (2.43-1 -> 2.44-1)
[2026-12-02T10:00:00+0000] [ALPM] upgraded linux (7.2-1 -> 7.3-1)
[2026-12-02T10:00:01+0000] [ALPM] warning: /etc/pacman.conf installed as /etc/pacman.conf.pacnew
[2026-12-02T10:00:02+0000] [ALPM] upgraded mesa (26.2-1 -> 26.3-1)
[2026-12-02T10:00:03+0000] [ALPM] upgraded curl (8.22-1 -> 8.23-1)
[2026-12-02T10:00:04+0000] [ALPM] transaction completed
";
        let at = |s| date::parse_log(s).unwrap();
        let a = after_in(log, at("2026-12-02T08:00:00+0000"), at("2026-12-02T09:00:00+0000"));
        assert_eq!(a.reboot.as_deref(), Some(&["linux".to_string()][..]));
        assert_eq!(a.relog, ["mesa"]);
        assert_eq!(a.pacnew, ["/etc/pacman.conf.pacnew"]);
        assert!(after_in(log, at("2026-12-02T08:00:00+0000"), at("2026-12-02T11:00:00+0000")).relog.is_empty());
        assert_eq!(after_in(log, at("2026-12-02T11:00:00+0000"), at("2026-12-02T11:00:00+0000")), After::default());
    }
}
