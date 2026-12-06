//! Random passwords from the system random source, with no modulo bias.

use zeroize::Zeroizing;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Recipe {
    pub length: usize,
    pub digits: bool,
    pub symbols: bool,
}

impl Default for Recipe {
    fn default() -> Self {
        Recipe {
            length: 20,
            digits: true,
            symbols: true,
        }
    }
}

const LOWER: &str = "abcdefghijkmnopqrstuvwxyz";
const UPPER: &str = "ABCDEFGHJKLMNPQRSTUVWXYZ";
const DIGITS: &str = "23456789";
const SYMBOLS: &str = "!#$%&*+-=?@^_";

fn pick(n: usize) -> usize {
    let limit = u32::MAX - u32::MAX % n as u32;
    loop {
        let v = u32::from_le_bytes(soroi_secrets_crypto::random::<4>().expect("system random"));
        if v < limit {
            return (v % n as u32) as usize;
        }
    }
}

/// A password with at least one character of each chosen set.
pub fn password(r: Recipe) -> Zeroizing<String> {
    let mut sets = vec![LOWER, UPPER];
    if r.digits {
        sets.push(DIGITS);
    }
    if r.symbols {
        sets.push(SYMBOLS);
    }
    let all: Vec<char> = sets.concat().chars().collect();
    let len = r.length.clamp(8, 128);
    loop {
        let out: Zeroizing<String> =
            Zeroizing::new((0..len).map(|_| all[pick(all.len())]).collect());
        if sets.iter().all(|s| out.chars().any(|c| s.contains(c))) {
            return out;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_each_set_and_length() {
        let p = password(Recipe {
            length: 12,
            digits: true,
            symbols: false,
        });
        assert_eq!(p.chars().count(), 12);
        assert!(p.chars().any(|c| c.is_ascii_digit()));
        assert!(!p.chars().any(|c| SYMBOLS.contains(c)));
        assert_ne!(*password(Recipe::default()), *password(Recipe::default()));
    }
}
