//! Replaces secret values in a byte stream with `***`. Each value is matched as it is and in its
//! base64, base64url, URL-encoded and hex forms. The stream holds back only bytes that could
//! start a match, so prompts without a secret show at once.

use data_encoding::{BASE64, BASE64_NOPAD, BASE64URL, BASE64URL_NOPAD, HEXLOWER, HEXUPPER};
use zeroize::Zeroizing;

/// Shorter values would hide ordinary output.
pub const MIN_LEN: usize = 4;

fn url_encode(s: &[u8], upper: bool) -> Vec<u8> {
    let mut out = vec![];
    for &b in s {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b);
        } else if upper {
            out.extend_from_slice(format!("%{b:02X}").as_bytes());
        } else {
            out.extend_from_slice(format!("%{b:02x}").as_bytes());
        }
    }
    out
}

/// Every form of every value, longest first, so a longer match wins.
pub fn patterns(values: &[&str]) -> Vec<Zeroizing<Vec<u8>>> {
    let mut out: Vec<Zeroizing<Vec<u8>>> = vec![];
    for v in values {
        let v = v.as_bytes();
        if v.len() < MIN_LEN {
            continue;
        }
        let forms = [
            v.to_vec(),
            BASE64.encode(v).into_bytes(),
            BASE64_NOPAD.encode(v).into_bytes(),
            BASE64URL.encode(v).into_bytes(),
            BASE64URL_NOPAD.encode(v).into_bytes(),
            url_encode(v, true),
            url_encode(v, false),
            HEXLOWER.encode(v).into_bytes(),
            HEXUPPER.encode(v).into_bytes(),
        ];
        for f in forms {
            if f.len() >= MIN_LEN && !out.iter().any(|p| **p == f) {
                out.push(Zeroizing::new(f));
            }
        }
    }
    out.sort_by_key(|p| std::cmp::Reverse(p.len()));
    out
}

pub struct Masker {
    patterns: Vec<Zeroizing<Vec<u8>>>,
    held: Zeroizing<Vec<u8>>,
}

impl Masker {
    pub fn new(values: &[&str]) -> Masker {
        Masker {
            patterns: patterns(values),
            held: Zeroizing::new(vec![]),
        }
    }

    /// Takes new bytes and returns what is safe to print now.
    pub fn push(&mut self, input: &[u8]) -> Vec<u8> {
        self.held.extend_from_slice(input);
        let (out, keep) = self.scan(false);
        let rest = Zeroizing::new(self.held[keep..].to_vec());
        self.held = rest;
        out
    }

    /// The end of the stream: prints what is held.
    pub fn finish(&mut self) -> Vec<u8> {
        let (out, _) = self.scan(true);
        self.held.clear();
        out
    }

    /// Returns the masked output and where the held part starts.
    fn scan(&self, end: bool) -> (Vec<u8>, usize) {
        let buf = &self.held[..];
        let mut out = vec![];
        let mut i = 0;
        'outer: while i < buf.len() {
            for p in &self.patterns {
                if buf[i..].starts_with(p) {
                    out.extend_from_slice(b"***");
                    i += p.len();
                    continue 'outer;
                }
            }
            // A partial match at the end may still grow into a secret.
            if !end
                && self
                    .patterns
                    .iter()
                    .any(|p| p.len() > buf.len() - i && p.starts_with(&buf[i..]))
            {
                return (out, i);
            }
            out.push(buf[i]);
            i += 1;
        }
        (out, buf.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(values: &[&str], chunks: &[&str]) -> String {
        let mut m = Masker::new(values);
        let mut out = vec![];
        for c in chunks {
            out.extend(m.push(c.as_bytes()));
        }
        out.extend(m.finish());
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn masks_every_form_across_chunks() {
        let s = "p@ss w/rd+1";
        assert_eq!(run(&[s], &["token=p@ss", " w/rd+1 done"]), "token=*** done");
        assert_eq!(
            run(&[s], &[&format!("b64 {}", BASE64.encode(s.as_bytes()))]),
            "b64 ***"
        );
        assert_eq!(
            run(
                &[s],
                &[&format!("u {}", BASE64URL_NOPAD.encode(s.as_bytes()))]
            ),
            "u ***"
        );
        assert_eq!(run(&[s], &["url p%40ss%20w%2Frd%2B1 x"]), "url *** x");
        assert_eq!(
            run(&[s], &[&format!("hex {}", HEXUPPER.encode(s.as_bytes()))]),
            "hex ***"
        );
        assert_eq!(run(&["abc"], &["abc"]), "abc");
    }

    #[test]
    fn prints_partial_prefix_at_once_only_when_safe() {
        let mut m = Masker::new(&["secretvalue"]);
        assert_eq!(m.push(b"Password: "), b"Password: ");
        assert_eq!(m.push(b"sec"), b"");
        assert_eq!(m.push(b"ond"), b"second");
        assert_eq!(m.finish(), b"");
    }
}
