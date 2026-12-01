//! Version rules: pacman's `vercmp`, dpkg's version order, and what kind of change an upgrade is.

use std::cmp::Ordering;

/// Compares two versions like pacman's `vercmp`: epoch, then version, then pkgrel.
pub fn vercmp(a: &str, b: &str) -> Ordering {
    if a == b {
        return Ordering::Equal;
    }
    let (ea, va, ra) = split_evr(a);
    let (eb, vb, rb) = split_evr(b);
    rpmvercmp(ea, eb).then_with(|| rpmvercmp(va, vb)).then_with(|| match (ra, rb) {
        (Some(x), Some(y)) => rpmvercmp(x, y),
        _ => Ordering::Equal,
    })
}

/// Compares with the rules of this machine's package manager.
pub fn compare(a: &str, b: &str) -> Ordering {
    if crate::pm::apt() { deb_vercmp(a, b) } else { vercmp(a, b) }
}

/// Compares two versions like `dpkg --compare-versions`: epoch, upstream version, then Debian revision.
pub fn deb_vercmp(a: &str, b: &str) -> Ordering {
    if a == b {
        return Ordering::Equal;
    }
    let (ea, va, ra) = split_evr(a);
    let (eb, vb, rb) = split_evr(b);
    let epoch = |e: &str| e.parse::<u64>().unwrap_or(0);
    epoch(ea).cmp(&epoch(eb)).then_with(|| verrevcmp(va, vb)).then_with(|| verrevcmp(ra.unwrap_or(""), rb.unwrap_or("")))
}

/// dpkg's sort weight of a character: `~` before the end, the end before letters, letters before other signs.
fn order(c: Option<u8>) -> i32 {
    match c {
        None => 0,
        Some(c) if c.is_ascii_digit() => 0,
        Some(c) if c.is_ascii_alphabetic() => c as i32,
        Some(b'~') => -1,
        Some(c) => c as i32 + 256,
    }
}

/// Port of dpkg's verrevcmp. Runs of non-digits compare by `order`, runs of digits by value.
fn verrevcmp(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0, 0);
    let digit = |s: &[u8], k: usize| s.get(k).is_some_and(u8::is_ascii_digit);
    while i < a.len() || j < b.len() {
        while (i < a.len() && !digit(a, i)) || (j < b.len() && !digit(b, j)) {
            let (ac, bc) = (order(a.get(i).copied()), order(b.get(j).copied()));
            if ac != bc {
                return ac.cmp(&bc);
            }
            i += 1;
            j += 1;
        }
        while a.get(i) == Some(&b'0') {
            i += 1;
        }
        while b.get(j) == Some(&b'0') {
            j += 1;
        }
        let mut first = Ordering::Equal;
        while digit(a, i) && digit(b, j) {
            if first == Ordering::Equal {
                first = a[i].cmp(&b[j]);
            }
            i += 1;
            j += 1;
        }
        if digit(a, i) {
            return Ordering::Greater;
        }
        if digit(b, j) {
            return Ordering::Less;
        }
        if first != Ordering::Equal {
            return first;
        }
    }
    Ordering::Equal
}

/// `1:2.3-4` gives `("1", "2.3", Some("4"))`. A missing epoch is `"0"`.
fn split_evr(evr: &str) -> (&str, &str, Option<&str>) {
    let digits = evr.bytes().take_while(u8::is_ascii_digit).count();
    let (epoch, rest) = if evr[digits..].starts_with(':') {
        let e = &evr[..digits];
        (if e.is_empty() { "0" } else { e }, &evr[digits + 1..])
    } else {
        ("0", evr)
    };
    match rest.rfind('-') {
        Some(i) => (epoch, &rest[..i], Some(&rest[i + 1..])),
        None => (epoch, rest, None),
    }
}

/// Port of libalpm's rpmvercmp. Segments are runs of digits or letters; digits beat letters.
fn rpmvercmp(a: &str, b: &str) -> Ordering {
    if a == b {
        return Ordering::Equal;
    }
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        let (si, sj) = (i, j);
        while i < a.len() && !a[i].is_ascii_alphanumeric() {
            i += 1;
        }
        while j < b.len() && !b[j].is_ascii_alphanumeric() {
            j += 1;
        }
        if i >= a.len() || j >= b.len() {
            break;
        }
        if i - si != j - sj {
            return (i - si).cmp(&(j - sj));
        }
        let (start_i, start_j) = (i, j);
        let num = a[i].is_ascii_digit();
        let same = |c: u8| if num { c.is_ascii_digit() } else { c.is_ascii_alphabetic() };
        while i < a.len() && same(a[i]) {
            i += 1;
        }
        while j < b.len() && same(b[j]) {
            j += 1;
        }
        if j == start_j {
            return if num { Ordering::Greater } else { Ordering::Less };
        }
        let mut x = &a[start_i..i];
        let mut y = &b[start_j..j];
        if num {
            while x.first() == Some(&b'0') {
                x = &x[1..];
            }
            while y.first() == Some(&b'0') {
                y = &y[1..];
            }
            match x.len().cmp(&y.len()) {
                Ordering::Equal => {}
                o => return o,
            }
        }
        match x.cmp(y) {
            Ordering::Equal => {}
            o => return o,
        }
    }
    let (ra, rb) = (&a[i.min(a.len())..], &b[j.min(b.len())..]);
    if ra.is_empty() && rb.is_empty() {
        return Ordering::Equal;
    }
    let alpha = |s: &[u8]| s.first().is_some_and(u8::is_ascii_alphabetic);
    if (ra.is_empty() && !alpha(rb)) || alpha(ra) { Ordering::Less } else { Ordering::Greater }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Change {
    /// Same version, new pkgrel: a rebuild.
    Rebuild,
    Patch,
    Minor,
    Major,
    /// The epoch changed, so the version scheme changed.
    Epoch,
    /// Not installed yet.
    New,
}

impl Change {
    pub fn label(self) -> &'static str {
        match self {
            Change::Rebuild => "rebuild",
            Change::Patch => "patch",
            Change::Minor => "minor",
            Change::Major => "major",
            Change::Epoch => "epoch",
            Change::New => "new",
        }
    }
}

fn segments(v: &str) -> Vec<&str> {
    v.split(|c: char| !c.is_ascii_alphanumeric()).filter(|s| !s.is_empty()).collect()
}

/// Pacman pkgrels like `1` to `2` and Debian binNMUs like `+b7` to `+b13` only rebuild.
/// A Debian revision like `9+deb12u14` or `0ubuntu8.12` carries patches.
fn packaging_only(old: Option<&str>, new: Option<&str>) -> bool {
    let strip = |r: &str| {
        r.rsplit_once("+b").filter(|(_, n)| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit())).map_or(r, |(a, _)| a).to_string()
    };
    let plain = |r: &str| r.bytes().all(|c| c.is_ascii_digit() || c == b'.');
    match (old, new) {
        (Some(o), Some(n)) => {
            let (o, n) = (strip(o), strip(n));
            o == n || (plain(&o) && plain(&n))
        }
        _ => true,
    }
}

/// The kind of upgrade from `old` to `new`.
pub fn change(old: Option<&str>, new: &str) -> Change {
    let Some(old) = old else { return Change::New };
    let (eo, vo, ro) = split_evr(old);
    let (en, vn, rn) = split_evr(new);
    if eo != en {
        return Change::Epoch;
    }
    if vo == vn {
        return if packaging_only(ro, rn) { Change::Rebuild } else { Change::Patch };
    }
    let (so, sn) = (segments(vo), segments(vn));
    let first = so.iter().zip(&sn).position(|(a, b)| a != b).unwrap_or(so.len().min(sn.len()));
    // Snapshot versions like 20261124 have one long number. Each release is routine.
    let snapshot = so.first().is_some_and(|s| s.len() >= 6 && s.bytes().all(|c| c.is_ascii_digit()));
    match first {
        0 if snapshot => Change::Minor,
        0 => Change::Major,
        1 => Change::Minor,
        _ => Change::Patch,
    }
}

/// Major and minor parts, like `3.14` for `3.14.10-1`. Used for libraries whose minor version is the ABI.
pub fn major_minor(v: &str) -> String {
    let (_, ver, _) = split_evr(v);
    segments(ver).into_iter().take(2).collect::<Vec<_>>().join(".")
}

/// Byte index in `new` where it starts to differ from `old`, moved back to the start of that segment.
pub fn diff_start(old: &str, new: &str) -> usize {
    let common = old.bytes().zip(new.bytes()).take_while(|(a, b)| a == b).count();
    if common == new.len() && common == old.len() {
        return new.len();
    }
    new[..common].rfind(|c: char| !c.is_ascii_alphanumeric()).map_or(0, |i| i + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Ordering::*;

    #[test]
    fn matches_pacman_vercmp() {
        // Expected values come from `vercmp a b` on Arch.
        let cases = [
            ("1.0", "1.0", Equal),
            ("1.0", "1.1", Less),
            ("1.0a", "1.0", Less),
            ("1.0", "1.0.1", Less),
            ("1.0rc1", "1.0", Less),
            ("1.0.a", "1.0.1", Less),
            ("1:1.0", "2.0", Greater),
            ("1.0-1", "1.0-2", Less),
            ("1.0-1", "1.0", Equal),
            ("2.44+r50+g1848099f063e-1", "2.44+r78+gfcfb867c58ab-1", Less),
            ("1:2.1.4-1", "2:1.37.2-1", Less),
            ("7.2.14.arch1-1", "7.3.6.arch1-1", Less),
            ("1.001", "1.1", Equal),
            ("1.0.0", "1.0", Greater),
            ("1..0", "1.0", Greater),
            ("1.0~rc1", "1.0", Greater),
            ("20261019-1", "20261124-1", Less),
            ("1.0a", "1.0b", Less),
            ("1.0", "1.0a", Greater),
        ];
        for (a, b, want) in cases {
            assert_eq!(vercmp(a, b), want, "vercmp {a} {b}");
            assert_eq!(vercmp(b, a), want.reverse(), "vercmp {b} {a}");
        }
    }

    #[test]
    fn matches_dpkg_compare_versions() {
        // Expected values come from `dpkg --compare-versions a lt b` on Debian 12.
        let cases = [
            ("1.0", "1.0", Equal),
            ("1.0~rc1", "1.0", Less),
            ("1.0~rc1", "1.0~rc2", Less),
            ("1.0~~", "1.0~", Less),
            ("1.0", "1.0a", Less),
            ("1.0a", "1.0+", Less),
            ("1.0+dfsg", "1.0.1", Less),
            ("1:1.0", "2.0", Greater),
            ("2.36-9+deb12u7", "2.36-9+deb12u14", Less),
            ("1.5.4+dfsg2-5", "1.5.4+dfsg2-5+deb12u1", Less),
            ("2.39-0ubuntu8.8", "2.39-0ubuntu8.12", Less),
            ("1:1.3.dfsg-3.1ubuntu2.2", "1:1.3.dfsg-3.1ubuntu2.3", Less),
            ("5.6.1+really5.4.5-1ubuntu0.3", "5.6.1+really5.4.5-1ubuntu0.4", Less),
            ("1.001", "1.1", Equal),
            ("1.0", "1.0-0", Equal),
            ("1.0-1", "1.0", Greater),
            ("1.2.3-1~bpo12+1", "1.2.3-1", Less),
            ("6.1.0-28", "6.1.0-3", Greater),
            ("2:9.0.1378-2", "2:9.0.1378-2+deb12u2", Less),
            ("10.0.0", "9.99", Greater),
        ];
        for (a, b, want) in cases {
            assert_eq!(deb_vercmp(a, b), want, "deb_vercmp {a} {b}");
            assert_eq!(deb_vercmp(b, a), want.reverse(), "deb_vercmp {b} {a}");
        }
    }

    #[test]
    fn debian_change_kinds() {
        assert_eq!(change(Some("2.36-9+deb12u7"), "2.36-9+deb12u14"), Change::Patch);
        assert_eq!(change(Some("5.2.15-2+b7"), "5.2.15-2+b13"), Change::Rebuild);
        assert_eq!(change(Some("2.39-0ubuntu8.8"), "2.39-0ubuntu8.12"), Change::Patch);
        assert_eq!(change(Some("1:1.3.dfsg-3.1ubuntu2.2"), "1:1.3.dfsg-3.1ubuntu2.3"), Change::Patch);
        assert_eq!(change(Some("2.8.3"), "2.8.4ubuntu0.1"), Change::Patch);
        assert_eq!(change(Some("12.4+deb12u14"), "12.4+deb12u15"), Change::Patch);
    }

    #[test]
    fn change_kinds() {
        assert_eq!(change(Some("3.6.5-1"), "4.1.0-1"), Change::Major);
        assert_eq!(change(Some("3.14.9-1"), "3.14.10-1"), Change::Patch);
        assert_eq!(change(Some("1.92.0-1"), "1.92.0-2"), Change::Rebuild);
        assert_eq!(change(Some("2.102.1-1"), "2.106.0-1"), Change::Minor);
        assert_eq!(change(Some("1:2.1.4-1"), "2:1.37.2-1"), Change::Epoch);
        assert_eq!(change(Some("20261019-1"), "20261124-1"), Change::Minor);
        assert_eq!(change(Some("2.44+r50+g1848-1"), "2.44+r78+gfcfb-1"), Change::Patch);
        assert_eq!(change(None, "1.0-1"), Change::New);
    }

    #[test]
    fn major_minor_and_diff() {
        assert_eq!(major_minor("3.14.10-1"), "3.14");
        assert_eq!(major_minor("1:26.3.1-3"), "26.3");
        assert_eq!(diff_start("3.14.9-1", "3.14.10-1"), 5);
        assert_eq!(diff_start("3.6.5-1", "4.1.0-1"), 0);
        assert_eq!(diff_start("1.92.0-1", "1.92.0-2"), 7);
        assert_eq!(diff_start("1.0-1", "1.0-1"), 5);
    }
}
