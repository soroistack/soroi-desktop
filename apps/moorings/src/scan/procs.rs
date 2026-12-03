//! Processes from /proc: who owns a socket, the tree around it, its age, memory and CPU time.
//! On macOS the same data comes from libproc, see `mac.rs`.
#![cfg_attr(target_os = "macos", allow(dead_code))]

use std::collections::{HashMap, HashSet};
#[cfg(not(target_os = "macos"))]
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;

#[derive(Clone, Debug, Default)]
pub struct Info {
    pub pid: i32,
    pub ppid: i32,
    pub uid: u32,
    pub start: u64,
    /// User and system time in clock ticks.
    pub ticks: u64,
    pub rss: u64,
    pub args: Vec<String>,
    pub exe: PathBuf,
    pub cwd: PathBuf,
}

impl Info {
    pub fn exe_name(&self) -> &str {
        let n = self.exe.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        n.strip_suffix(" (deleted)").unwrap_or(n)
    }

    pub fn cmd(&self) -> String {
        self.args.join(" ")
    }
}

#[cfg(not(target_os = "macos"))]
fn pids() -> Vec<i32> {
    let Ok(dir) = std::fs::read_dir("/proc") else { return Vec::new() };
    dir.flatten().filter_map(|e| e.file_name().to_str()?.parse().ok()).collect()
}

/// Every process. Fields that need more rights stay empty.
#[cfg(target_os = "macos")]
pub fn all() -> HashMap<i32, Info> {
    let (boot, hz) = (boot_time(), ticks_per_second());
    super::mac::pids().into_iter().filter_map(|p| Some((p, super::mac::one(p, boot, hz)?))).collect()
}

/// Every process. Fields that need more rights stay empty.
#[cfg(not(target_os = "macos"))]
pub fn all() -> HashMap<i32, Info> {
    pids().into_iter().filter_map(|p| Some((p, one(p)?))).collect()
}

#[cfg(not(target_os = "macos"))]
fn one(pid: i32) -> Option<Info> {
    let dir = PathBuf::from(format!("/proc/{pid}"));
    let stat = std::fs::read_to_string(dir.join("stat")).ok()?;
    let mut i = parse_stat(pid, &stat)?;
    i.uid = std::fs::metadata(&dir).ok()?.uid();
    let raw = std::fs::read(dir.join("cmdline")).unwrap_or_default();
    i.args =
        raw.split(|&b| b == 0).filter(|a| !a.is_empty()).map(|a| String::from_utf8_lossy(a).into_owned()).collect();
    i.exe = std::fs::read_link(dir.join("exe")).unwrap_or_default();
    i.cwd = std::fs::read_link(dir.join("cwd")).unwrap_or_default();
    Some(i)
}

fn parse_stat(pid: i32, stat: &str) -> Option<Info> {
    // The command name is in parentheses and may hold spaces and parentheses.
    let rest = &stat[stat.rfind(')')? + 1..];
    let f: Vec<&str> = rest.split_whitespace().collect();
    let n = |i: usize| f.get(i).and_then(|v| v.parse::<u64>().ok());
    Some(Info {
        pid,
        ppid: f.get(1)?.parse().ok()?,
        ticks: n(11)? + n(12)?,
        start: n(19)?,
        rss: n(21)? * page_size(),
        ..Info::default()
    })
}

fn page_size() -> u64 {
    // SAFETY: sysconf takes no pointers.
    unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(1) as u64
}

pub fn ticks_per_second() -> u64 {
    // SAFETY: sysconf takes no pointers.
    unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as u64
}

pub fn my_uid() -> u32 {
    // SAFETY: getuid cannot fail and takes no pointers.
    unsafe { libc::getuid() }
}

/// The start time of a running process, in the same ticks as `Info::start`. None for a zombie.
#[cfg(target_os = "macos")]
pub fn live_start(pid: i32) -> Option<u64> {
    super::mac::live_start(pid, boot_time(), ticks_per_second())
}

/// Unix seconds of the last boot.
#[cfg(target_os = "macos")]
pub fn boot_time() -> i64 {
    super::mac::boot_time()
}

/// Unix seconds of the last boot.
#[cfg(not(target_os = "macos"))]
pub fn boot_time() -> i64 {
    std::fs::read_to_string("/proc/stat")
        .ok()
        .and_then(|t| t.lines().find_map(|l| l.strip_prefix("btime ")?.trim().parse().ok()))
        .unwrap_or(0)
}

/// The PIDs that hold each of these sockets, as `lsof` saw them in this scan.
#[cfg(target_os = "macos")]
pub fn owners(inodes: &HashSet<u64>) -> HashMap<u64, Vec<i32>> {
    super::mac::owners().into_iter().filter(|(i, _)| inodes.contains(i)).collect()
}

/// The PIDs that hold each of these socket inodes. Other users' processes cannot be read.
#[cfg(not(target_os = "macos"))]
pub fn owners(inodes: &HashSet<u64>) -> HashMap<u64, Vec<i32>> {
    let mut out: HashMap<u64, Vec<i32>> = HashMap::new();
    for pid in pids() {
        let Ok(fds) = std::fs::read_dir(format!("/proc/{pid}/fd")) else { continue };
        for fd in fds.flatten() {
            let Ok(link) = std::fs::read_link(fd.path()) else { continue };
            let inode = link.to_str().and_then(|l| l.strip_prefix("socket:[")?.strip_suffix(']')?.parse().ok());
            if let Some(i) = inode.filter(|i| inodes.contains(i)) {
                let v = out.entry(i).or_default();
                if !v.contains(&pid) {
                    v.push(pid);
                }
            }
        }
    }
    out
}

/// The process and everything below it, parents first, with the depth of each.
pub fn tree(root: i32, all: &HashMap<i32, Info>) -> Vec<(i32, usize)> {
    let mut kids: HashMap<i32, Vec<i32>> = HashMap::new();
    for i in all.values() {
        kids.entry(i.ppid).or_default().push(i.pid);
    }
    kids.values_mut().for_each(|v| v.sort_unstable());
    let mut out = Vec::new();
    let mut stack = vec![(root, 0)];
    while let Some((pid, depth)) = stack.pop() {
        if !all.contains_key(&pid) {
            continue;
        }
        out.push((pid, depth));
        for k in kids.get(&pid).into_iter().flatten().rev() {
            stack.push((*k, depth + 1));
        }
    }
    out
}

/// The user name of a uid.
#[cfg(target_os = "macos")]
pub fn user(uid: u32) -> String {
    super::mac::user(uid)
}

/// The user name of a uid, from /etc/passwd.
#[cfg(not(target_os = "macos"))]
pub fn user(uid: u32) -> String {
    let text = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
    text.lines()
        .find_map(|l| {
            let mut f = l.split(':');
            let name = f.next()?;
            (f.nth(1)?.parse() == Ok(uid)).then(|| name.to_string())
        })
        .unwrap_or_else(|| uid.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_with_odd_names() {
        let s = "42 (a) b (c)) S 7 1 1 0 -1 4 1 0 0 0 30 12 0 0 20 0 1 0 5555 1000 3 18446744073709551615";
        let i = parse_stat(42, s).unwrap();
        assert_eq!((i.ppid, i.ticks, i.start), (7, 42, 5555));
        assert_eq!(i.rss, 3 * page_size());
    }

    #[test]
    fn tree_lists_parents_first() {
        let p = |pid, ppid| (pid, Info { pid, ppid, ..Info::default() });
        let all = HashMap::from([p(1, 0), p(10, 1), p(11, 10), p(12, 10), p(13, 11), p(20, 1)]);
        assert_eq!(tree(10, &all), vec![(10, 0), (11, 1), (13, 2), (12, 1)]);
    }
}
