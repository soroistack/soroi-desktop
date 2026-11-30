const KIB: f64 = 1024.0;

/// `812 KiB`, `48.2 MiB`, `1.24 GiB`.
pub fn size(b: u64) -> String {
    let b = b as f64;
    if b < KIB {
        format!("{b:.0} B")
    } else if b < KIB * KIB {
        format!("{:.0} KiB", b / KIB)
    } else if b < KIB * KIB * KIB {
        let m = b / (KIB * KIB);
        if m < 100.0 { format!("{m:.1} MiB") } else { format!("{m:.0} MiB") }
    } else {
        let g = b / (KIB * KIB * KIB);
        if g < 10.0 {
            format!("{g:.2} GiB")
        } else if g < 100.0 {
            format!("{g:.1} GiB")
        } else {
            format!("{g:.0} GiB")
        }
    }
}

/// Short size for table cells: `812K`, `48.2M`, `1.20G`. Zero is empty.
pub fn size_short(b: u64) -> String {
    if b == 0 {
        return String::new();
    }
    let b = b as f64;
    if b < KIB * KIB {
        format!("{:.0}K", (b / KIB).max(1.0))
    } else if b < KIB * KIB * KIB {
        let m = b / (KIB * KIB);
        if m < 100.0 { format!("{m:.1}M") } else { format!("{m:.0}M") }
    } else {
        format!("{:.2}G", b / (KIB * KIB * KIB))
    }
}

/// Signed size change: `+12.4 MiB`, `-800 KiB`.
pub fn delta(d: i64) -> String {
    let s = size(d.unsigned_abs());
    if d < 0 { format!("-{s}") } else { format!("+{s}") }
}

/// Parses pacman's `Download Size : 10.38 MiB`.
pub fn parse_size(s: &str) -> u64 {
    let mut it = s.split_whitespace();
    let Some(n) = it.next().and_then(|n| n.parse::<f64>().ok()) else { return 0 };
    let k = match it.next().unwrap_or("B") {
        "KiB" => KIB,
        "MiB" => KIB * KIB,
        "GiB" => KIB * KIB * KIB,
        _ => 1.0,
    };
    (n * k).max(0.0) as u64
}

/// `1 package`, `3 packages`.
pub fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(parse_size("10.38 MiB"), 10_884_218);
        assert_eq!(parse_size("77.31 KiB"), 79_165);
        assert_eq!(parse_size("0.00 B"), 0);
        assert_eq!(size(1536), "2 KiB");
        assert_eq!(size(10_884_218), "10.4 MiB");
        assert_eq!(delta(-2048), "-2 KiB");
        assert_eq!(size_short(0), "");
        assert_eq!(count(1, "package", "packages"), "1 package");
    }
}
