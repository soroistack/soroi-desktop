//! Facts about this machine: the last upgrade, leftover .pacnew or .dpkg-dist files and free disk space.

use std::ffi::CString;
use std::path::Path;

use super::Disk;
use crate::date;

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
}
