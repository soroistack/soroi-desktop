//! The sidebar: the Places list and mounted drives.

use std::ffi::CString;
use std::path::{Path, PathBuf};

use crate::fs::percent_decode;
use crate::theme::parts::Icon;

#[derive(Clone, Debug)]
pub struct Place {
    pub label: String,
    pub path: PathBuf,
    pub icon: Icon,
}

#[derive(Clone, Debug)]
pub struct Drive {
    pub label: String,
    pub mount: PathBuf,
    pub total: u64,
    pub free: u64,
}

impl Drive {
    pub fn used_frac(&self) -> f32 {
        if self.total == 0 { 0.0 } else { 1.0 - self.free as f32 / self.total as f32 }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Places {
    pub places: Vec<Place>,
    pub drives: Vec<Drive>,
}

/// The sidebar for the saved list of paths, or for the default places when nothing is saved.
pub fn load(home: &Path, trash_files: &Path, saved: Option<&[PathBuf]>) -> Places {
    Places { places: list(home, trash_files, saved), drives: drives() }
}

pub fn list(home: &Path, trash_files: &Path, saved: Option<&[PathBuf]>) -> Vec<Place> {
    let paths = saved.map_or_else(|| defaults(home, trash_files), <[PathBuf]>::to_vec);
    paths.iter().map(|p| place(p, home, trash_files)).collect()
}

/// Home, the XDG folders that exist, Trash, then the GTK bookmarks that are not in the list yet.
/// The GTK bookmarks keep the folders that the old Bookmarks section showed.
pub fn defaults(home: &Path, trash_files: &Path) -> Vec<PathBuf> {
    let mut out = vec![home.to_path_buf()];
    out.extend(xdg(home).into_iter().map(|(p, _)| p).filter(|p| p != home && p.is_dir()));
    out.push(trash_files.to_path_buf());
    for b in gtk_bookmarks() {
        if !out.contains(&b) {
            out.push(b);
        }
    }
    out
}

fn xdg(home: &Path) -> [(PathBuf, Icon); 6] {
    [
        (dirs::desktop_dir().unwrap_or_else(|| home.join("Desktop")), Icon::Desktop),
        (dirs::document_dir().unwrap_or_else(|| home.join("Documents")), Icon::Doc),
        (dirs::download_dir().unwrap_or_else(|| home.join("Downloads")), Icon::Download),
        (dirs::picture_dir().unwrap_or_else(|| home.join("Pictures")), Icon::Picture),
        (dirs::audio_dir().unwrap_or_else(|| home.join("Music")), Icon::Music),
        (dirs::video_dir().unwrap_or_else(|| home.join("Videos")), Icon::Video),
    ]
}

fn place(path: &Path, home: &Path, trash_files: &Path) -> Place {
    let name = || path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
    let (label, icon) = if path == home {
        ("Home".to_string(), Icon::Home)
    } else if path == trash_files {
        ("Trash".to_string(), Icon::Trash)
    } else {
        (name(), xdg(home).into_iter().find(|(p, _)| p == path).map_or(Icon::Folder, |(_, ic)| ic))
    };
    Place { label, path: path.to_path_buf(), icon }
}

/// The places of a made-up home folder, for `--demo`. Drives are made up too, so screenshots show no real disks.
pub fn demo(home: &Path, trash_files: &Path) -> Places {
    let mut places = vec![place(home, home, trash_files)];
    for (name, icon) in [
        ("Desktop", Icon::Desktop),
        ("Documents", Icon::Doc),
        ("Downloads", Icon::Download),
        ("Pictures", Icon::Picture),
        ("Music", Icon::Music),
        ("Videos", Icon::Video),
    ] {
        places.push(Place { label: name.into(), path: home.join(name), icon });
    }
    for p in [trash_files.to_path_buf(), home.join("Code/soroi-desktop"), home.join("Documents/Invoices")] {
        places.push(place(&p, home, trash_files));
    }
    let gib = 1u64 << 30;
    Places {
        places,
        drives: vec![
            Drive { label: "System".into(), mount: "/".into(), total: 952 * gib, free: 412 * gib },
            Drive { label: "Photos".into(), mount: "/run/media/demo/Photos".into(), total: 1863 * gib, free: 141 * gib },
        ],
    }
}

/// GTK bookmarks, the ones Nautilus and the GTK file chooser share. Lines are `file:///path Label`.
fn gtk_bookmarks() -> Vec<PathBuf> {
    let Some(cfg) = dirs::config_dir() else { return Vec::new() };
    let text = std::fs::read_to_string(cfg.join("gtk-3.0/bookmarks")).unwrap_or_default();
    text.lines()
        .filter_map(|l| {
            let uri = l.split_once(' ').map_or(l, |(u, _)| u);
            Some(PathBuf::from(percent_decode(uri.strip_prefix("file://")?)))
        })
        .collect()
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
const REAL_FS: [&str; 12] = ["ext4", "ext3", "btrfs", "xfs", "f2fs", "zfs", "vfat", "exfat", "ntfs", "ntfs3", "fuseblk", "bcachefs"];

/// The system drive and every volume in `/Volumes` that is mounted on its own device.
#[cfg(target_os = "macos")]
pub fn drives() -> Vec<Drive> {
    use std::os::unix::fs::MetadataExt;
    let root_dev = std::fs::metadata("/").map(|m| m.dev()).unwrap_or(0);
    let mut out = Vec::new();
    if let Some((total, free)) = statvfs(Path::new("/")) {
        out.push(Drive { label: "System".into(), mount: "/".into(), total, free });
    }
    let Ok(rd) = std::fs::read_dir("/Volumes") else { return out };
    let mut vols: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    vols.sort();
    for v in vols {
        let Ok(m) = std::fs::metadata(&v) else { continue };
        if !m.is_dir() || m.dev() == root_dev {
            continue;
        }
        let Some((total, free)) = statvfs(&v) else { continue };
        let label = v.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        out.push(Drive { label, mount: v, total, free });
    }
    out
}

/// Mounted drives the user can browse. Boot partitions are left out. A device mounted twice, like btrfs subvolumes, shows once.
#[cfg(not(target_os = "macos"))]
pub fn drives() -> Vec<Drive> {
    let text = std::fs::read_to_string("/proc/self/mounts").unwrap_or_default();
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for l in text.lines() {
        let mut f = l.split_whitespace();
        let (Some(dev), Some(mount), Some(fs)) = (f.next(), f.next(), f.next()) else { continue };
        let mount = unescape(mount);
        if !REAL_FS.contains(&fs) || mount.starts_with("/boot") || mount == "/efi" || seen.contains(&dev) {
            continue;
        }
        seen.push(dev);
        let Some((total, free)) = statvfs(Path::new(&mount)) else { continue };
        let label = match mount.as_str() {
            "/" => "System".to_string(),
            "/home" => "Home drive".to_string(),
            m => m.rsplit('/').next().unwrap_or(m).to_string(),
        };
        out.push(Drive { label, mount: mount.into(), total, free });
    }
    out
}

/// /proc/mounts writes spaces and tabs as octal escapes: `\040`.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\'
            && i + 4 <= b.len()
            && b[i + 1..i + 4].iter().all(|c| (b'0'..=b'7').contains(c))
            && let Ok(v) = u8::from_str_radix(&s[i + 1..i + 4], 8)
        {
            out.push(v);
            i += 4;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Total and free bytes of the drive that holds `path`. Free means free for this user.
pub fn statvfs(path: &Path) -> Option<(u64, u64)> {
    let c = CString::new(path.as_os_str().as_encoded_bytes()).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: c is a valid C string and s is our own struct.
    if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
        return None;
    }
    let k = s.f_frsize as u64;
    Some((s.f_blocks as u64 * k, s.f_bavail as u64 * k))
}

/// The drive that holds `path`: the one with the longest mount point that is a prefix.
pub fn drive_for<'a>(drives: &'a [Drive], path: &Path) -> Option<&'a Drive> {
    drives.iter().filter(|d| path.starts_with(&d.mount)).max_by_key(|d| d.mount.as_os_str().len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mount_escapes() {
        assert_eq!(unescape("/run/media/u/My\\040Disk"), "/run/media/u/My Disk");
        assert_eq!(unescape("/plain"), "/plain");
        assert_eq!(unescape("/end\\04"), "/end\\04");
    }
}
