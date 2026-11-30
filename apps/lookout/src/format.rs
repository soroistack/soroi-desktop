const KIB: f64 = 1024.0;

/// Short size for table cells, like htop: `812K`, `48.2M`, `1.20G`.
pub fn bytes_short(b: u64) -> String {
    let b = b as f64;
    if b < KIB * KIB {
        format!("{:.0}K", b / KIB)
    } else if b < KIB * KIB * KIB {
        let m = b / (KIB * KIB);
        if m < 100.0 { format!("{m:.1}M") } else { format!("{m:.0}M") }
    } else {
        format!("{:.2}G", b / (KIB * KIB * KIB))
    }
}

pub fn gib(b: u64) -> String {
    let g = b as f64 / (KIB * KIB * KIB);
    if g < 10.0 { format!("{g:.2} GiB") } else { format!("{g:.1} GiB") }
}

/// Used and total size like htop's meters: `9.7 / 15.2 GiB`.
pub fn used_of(used: u64, total: u64) -> String {
    let g = |b: u64| b as f64 / (KIB * KIB * KIB);
    format!("{:.1} / {:.1} GiB", g(used), g(total))
}

/// CPU time like htop's TIME+ column: `m:ss.cc` under an hour, `h:mm:ss` after.
pub fn cpu_time(ms: u64) -> String {
    let total_s = ms / 1000;
    let (h, m, s) = (total_s / 3600, (total_s / 60) % 60, total_s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}.{:02}", (ms % 1000) / 10)
    }
}

pub fn uptime(secs: u64) -> String {
    let (d, h, m) = (secs / 86_400, (secs / 3600) % 24, (secs / 60) % 60);
    match (d, h) {
        (0, 0) => format!("{m}m"),
        (0, _) => format!("{h}h {m}m"),
        _ => format!("{d}d {h}h {m}m"),
    }
}

/// A working folder that names a project, with the home folder as `~`: `~/Code/shop`.
/// The root and home folders name no project, so they give `None`. So do `/proc` folders,
/// where browser sandboxes put their processes.
pub fn project_folder(path: &str, home: Option<&str>) -> Option<String> {
    if path == "/" || Some(path) == home || path.starts_with("/proc/") {
        return None;
    }
    match home.and_then(|h| path.strip_prefix(h)) {
        Some(rest) if rest.starts_with('/') => Some(format!("~{rest}")),
        _ => Some(path.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(bytes_short(812 * 1024), "812K");
        assert_eq!(bytes_short(48 * 1024 * 1024 + 200 * 1024), "48.2M");
        assert_eq!(bytes_short(3 * 1024 * 1024 * 1024 / 2), "1.50G");
        assert_eq!(gib(16 * 1024 * 1024 * 1024), "16.0 GiB");
        assert_eq!(used_of(9 * 1024 * 1024 * 1024 + 700 * 1024 * 1024, 16 * 1024 * 1024 * 1024), "9.7 / 16.0 GiB");
    }

    #[test]
    fn times() {
        assert_eq!(cpu_time(83_450), "1:23.45");
        assert_eq!(cpu_time(3_725_000), "1:02:05");
        assert_eq!(uptime(59), "0m");
        assert_eq!(uptime(3 * 86_400 + 4 * 3600 + 12 * 60), "3d 4h 12m");
    }

    #[test]
    fn folders() {
        let home = Some("/home/me");
        assert_eq!(project_folder("/home/me/Code/shop", home).as_deref(), Some("~/Code/shop"));
        assert_eq!(project_folder("/home/menu", home).as_deref(), Some("/home/menu"));
        assert_eq!(project_folder("/srv/app", None).as_deref(), Some("/srv/app"));
        assert_eq!(project_folder("/home/me", home), None);
        assert_eq!(project_folder("/", home), None);
        assert_eq!(project_folder("/proc/905706/fdinfo", home), None);
    }
}
