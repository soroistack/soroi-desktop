//! Mounted filesystems with their size and free space, for the start screen.
#![cfg_attr(target_os = "macos", allow(dead_code))]

use std::ffi::CString;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub struct Mount {
    pub path: PathBuf,
    pub device: String,
    pub fstype: String,
    pub total: u64,
    pub free: u64,
}

impl Mount {
    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.free)
    }

    pub fn frac(&self) -> f32 {
        if self.total == 0 { 0.0 } else { self.used() as f32 / self.total as f32 }
    }
}

/// Filesystems that hold files on a disk or a network share. Memory and kernel filesystems are left out.
const REAL: [&str; 16] = [
    "ext2", "ext3", "ext4", "btrfs", "xfs", "f2fs", "zfs", "bcachefs", "vfat", "exfat", "ntfs", "ntfs3", "fuseblk",
    "nfs", "nfs4", "cifs",
];

/// Mounted volumes from `getmntinfo`. `/System/Volumes/*` hold the sealed system and its
/// firmlinked data volume, which `/` already shows, so they are left out.
#[cfg(target_os = "macos")]
pub fn list() -> Vec<Mount> {
    const MAC_REAL: [&str; 8] = ["apfs", "hfs", "exfat", "msdos", "ntfs", "smbfs", "nfs", "afpfs"];
    let mut buf: *mut libc::statfs = std::ptr::null_mut();
    // SAFETY: getmntinfo points `buf` at a static array that holds `n` entries.
    let n = unsafe { libc::getmntinfo(&mut buf, libc::MNT_NOWAIT) };
    if n <= 0 || buf.is_null() {
        return Vec::new();
    }
    // SAFETY: `buf` holds `n` initialised entries, see above.
    let rows = unsafe { std::slice::from_raw_parts(buf, n as usize) };
    let text = |chars: &[libc::c_char]| {
        let bytes: Vec<u8> = chars.iter().take_while(|&&c| c != 0).map(|&c| c as u8).collect();
        String::from_utf8_lossy(&bytes).into_owned()
    };
    let mut out: Vec<Mount> = Vec::new();
    for r in rows {
        let path = PathBuf::from(text(&r.f_mntonname));
        let fstype = text(&r.f_fstypename);
        let hidden_mac = path.starts_with("/System/Volumes") || r.f_flags & libc::MNT_DONTBROWSE as u32 != 0;
        if !MAC_REAL.contains(&fstype.as_str()) || hidden_mac || out.iter().any(|m| m.path == path) {
            continue;
        }
        let Some((total, free)) = statvfs(&path) else { continue };
        if total == 0 {
            continue;
        }
        out.push(Mount { path, device: text(&r.f_mntfromname), fstype, total, free });
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

#[cfg(not(target_os = "macos"))]
pub fn list() -> Vec<Mount> {
    let text = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    let mut out: Vec<Mount> = Vec::new();
    for (path, fstype, device) in parse(&text) {
        if !REAL.contains(&fstype.as_str()) || hidden(&path) || out.iter().any(|m| m.path == path) {
            continue;
        }
        let Some((total, free)) = statvfs(&path) else { continue };
        if total == 0 {
            continue;
        }
        out.push(Mount { path, device, fstype, total, free });
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

/// The disk to scan when the user names none: the one that holds the home folder.
/// `/boot` and other small mounts come later in the list, so the first mount is often the wrong pick.
pub fn default_disk(mounts: &[Mount]) -> PathBuf {
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
    holding(mounts, &home).map_or_else(|| PathBuf::from("/"), |m| m.path.clone())
}

/// The mount that holds `path`: the deepest mount point above it.
pub fn holding<'a>(mounts: &'a [Mount], path: &std::path::Path) -> Option<&'a Mount> {
    mounts.iter().filter(|m| path.starts_with(&m.path)).max_by_key(|m| m.path.as_os_str().len())
}

/// Mounts that only a container runtime or a package format uses.
fn hidden(path: &std::path::Path) -> bool {
    let s = path.to_string_lossy();
    ["/var/lib/docker", "/var/lib/containers", "/snap", "/var/snap"].iter().any(|p| s.starts_with(p))
}

/// `(mount point, filesystem type, device)` for each line of `/proc/self/mountinfo`.
fn parse(text: &str) -> Vec<(PathBuf, String, String)> {
    text.lines()
        .filter_map(|line| {
            let (left, right) = line.split_once(" - ")?;
            let point = left.split(' ').nth(4)?;
            let mut r = right.split(' ');
            let fstype = r.next()?.to_string();
            let device = r.next()?.to_string();
            Some((PathBuf::from(unescape(point)), fstype, unescape(&device)))
        })
        .collect()
}

/// mountinfo writes a space as `\040`, a tab as `\011` and so on.
fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 3 < b.len() && b[i + 1..i + 4].iter().all(|c| (b'0'..=b'7').contains(c)) {
            out.push((b[i + 1] - b'0') * 64 + (b[i + 2] - b'0') * 8 + (b[i + 3] - b'0'));
            i += 4;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `(total, free for this user)` in bytes.
pub fn statvfs(path: &std::path::Path) -> Option<(u64, u64)> {
    let c = CString::new(path.as_os_str().as_encoded_bytes()).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: `c` is a valid C string and `s` is a writable statvfs.
    if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
        return None;
    }
    let unit = s.f_frsize as u64;
    Some((s.f_blocks as u64 * unit, s.f_bavail as u64 * unit))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mountinfo() {
        let text = "29 1 0:26 / / rw,relatime shared:1 - btrfs /dev/nvme0n1p2 rw,subvol=/@\n\
                    40 29 0:37 / /run/media/k/My\\040Disk rw - exfat /dev/sda1 rw\n\
                    22 29 0:21 / /proc rw - proc proc rw";
        let rows = parse(text);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0], (PathBuf::from("/"), "btrfs".into(), "/dev/nvme0n1p2".into()));
        assert_eq!(rows[1].0, PathBuf::from("/run/media/k/My Disk"));
    }

    #[test]
    fn default_disk_holds_home_not_boot() {
        let m = |p: &str| Mount { path: PathBuf::from(p), device: String::new(), fstype: String::new(), total: 1, free: 0 };
        let home = dirs::home_dir().unwrap();
        let mounts = [m("/"), m("/boot"), m("/nowhere/else")];
        assert_eq!(default_disk(&mounts), PathBuf::from("/"));
        let mounts = [m("/"), m("/boot"), m(&home.to_string_lossy())];
        assert_eq!(default_disk(&mounts), home);
    }

    #[test]
    fn holding_picks_the_deepest_mount() {
        let m = |p: &str| Mount { path: PathBuf::from(p), device: String::new(), fstype: String::new(), total: 1, free: 0 };
        let mounts = [m("/"), m("/home"), m("/home2")];
        let at = |p: &str| holding(&mounts, std::path::Path::new(p)).map(|m| m.path.clone());
        assert_eq!(at("/home/k/Code"), Some(PathBuf::from("/home")));
        assert_eq!(at("/home2"), Some(PathBuf::from("/home2")));
        assert_eq!(at("/var"), Some(PathBuf::from("/")));
        assert_eq!(holding(&mounts[1..], std::path::Path::new("/var")), None);
    }

    #[test]
    fn root_has_a_size() {
        let (total, free) = statvfs(std::path::Path::new("/")).unwrap();
        assert!(total > 0 && free <= total);
    }
}
