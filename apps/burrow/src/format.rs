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

/// `1 item`, `3 items`.
pub fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(size(512), "512 B");
        assert_eq!(size(1536), "2 KiB");
        assert_eq!(size(10_884_218), "10.4 MiB");
        assert_eq!(count(1, "item", "items"), "1 item");
    }
}
