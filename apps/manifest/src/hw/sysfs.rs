//! Small readers for sysfs and procfs files. Every reader returns None when the file is missing.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub fn read(p: impl AsRef<Path>) -> Option<String> {
    let s = std::fs::read_to_string(p).ok()?;
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_string())
}

pub fn num<T: std::str::FromStr>(p: impl AsRef<Path>) -> Option<T> {
    read(p)?.parse().ok()
}

/// Reads "0x8086" or "8086".
pub fn hex(p: impl AsRef<Path>) -> Option<u32> {
    let s = read(p)?;
    u32::from_str_radix(s.trim_start_matches("0x"), 16).ok()
}

/// The last part of the path a link points to, like the driver name of `<dev>/driver`.
pub fn link_name(p: impl AsRef<Path>) -> Option<String> {
    let target = std::fs::read_link(p).ok()?;
    target.file_name().map(|n| n.to_string_lossy().into_owned())
}

pub fn subsystem(dev: &Path) -> Option<String> {
    link_name(dev.join("subsystem"))
}

pub fn name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The entries of a sysfs class folder, as real device paths, sorted by name.
pub fn class(name: &str) -> Vec<(String, PathBuf)> {
    let Ok(dir) = std::fs::read_dir(Path::new("/sys/class").join(name)) else {
        return Vec::new();
    };
    let mut v: Vec<(String, PathBuf)> =
        dir.flatten().filter_map(|e| Some((e.file_name().to_string_lossy().into_owned(), std::fs::canonicalize(e.path()).ok()?))).collect();
    v.sort_by(|a, b| natural(&a.0, &b.0));
    v
}

/// "KEY=value" lines, as in uevent files and the udev database.
pub fn keyvals(text: &str, prefix: &str) -> HashMap<String, String> {
    text.lines().filter_map(|l| l.strip_prefix(prefix)?.split_once('=')).map(|(k, v)| (k.to_string(), v.trim().to_string())).collect()
}

/// Properties udev stored for a block or char device, like ID_FS_TYPE and ID_FS_LABEL.
pub fn udev_props(kind: char, dev: &str) -> HashMap<String, String> {
    std::fs::read_to_string(format!("/run/udev/data/{kind}{dev}")).map(|t| keyvals(&t, "E:")).unwrap_or_default()
}

/// Sorts "video10" after "video9".
pub fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let split = |s: &str| {
        let i = s.trim_end_matches(|c: char| c.is_ascii_digit()).len();
        (s[..i].to_string(), s[i..].parse::<u64>().unwrap_or(0))
    };
    split(a).cmp(&split(b)).then_with(|| a.cmp(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_order() {
        let mut v = vec!["video10", "video2", "video1", "card1-DP-1"];
        v.sort_by(|a, b| natural(a, b));
        assert_eq!(v, ["card1-DP-1", "video1", "video2", "video10"]);
    }

    #[test]
    fn keyvals_strip_prefix() {
        let m = keyvals("S:disk\nE:ID_FS_TYPE=ext4\nE:ID_FS_LABEL=root\n", "E:");
        assert_eq!(m.get("ID_FS_TYPE").map(String::as_str), Some("ext4"));
        assert_eq!(m.len(), 2);
    }
}
