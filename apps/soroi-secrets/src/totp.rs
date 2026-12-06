//! One-time codes (RFC 6238) from an `otpauth://totp/...` link or a bare base32 secret.

use hmac::{Hmac, KeyInit, Mac};
use zeroize::Zeroizing;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Algo {
    Sha1,
    Sha256,
    Sha512,
}

struct Params {
    secret: Zeroizing<Vec<u8>>,
    algo: Algo,
    digits: u32,
    period: u64,
}

fn base32(text: &str) -> Option<Vec<u8>> {
    let clean: String = text
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-' && *c != '=')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let mut out = vec![];
    let (mut buf, mut bits) = (0u32, 0);
    for c in clean.chars() {
        let v = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567".find(c)? as u32;
        buf = (buf << 5) | v;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    (!out.is_empty()).then_some(out)
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(b) =
                u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or(""), 16)
        {
            out.push(b);
            i += 3;
        } else {
            out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse(value: &str) -> Option<Params> {
    let value = value.trim();
    let mut p = Params {
        secret: Zeroizing::new(vec![]),
        algo: Algo::Sha1,
        digits: 6,
        period: 30,
    };
    if let Some(rest) = value.strip_prefix("otpauth://") {
        let (kind, rest) = rest.split_once('/')?;
        if !kind.eq_ignore_ascii_case("totp") {
            return None;
        }
        let query = rest.split_once('?')?.1;
        for pair in query.split('&') {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            let v = percent_decode(v);
            match k.to_ascii_lowercase().as_str() {
                "secret" => p.secret = Zeroizing::new(base32(&v)?),
                "algorithm" => {
                    p.algo = match v.to_ascii_uppercase().as_str() {
                        "SHA256" => Algo::Sha256,
                        "SHA512" => Algo::Sha512,
                        _ => Algo::Sha1,
                    }
                }
                "digits" => p.digits = v.parse().ok().filter(|d| (6..=10).contains(d))?,
                "period" => p.period = v.parse().ok().filter(|s| *s > 0)?,
                _ => {}
            }
        }
    } else {
        p.secret = Zeroizing::new(base32(value)?);
    }
    (!p.secret.is_empty()).then_some(p)
}

fn hmac<M: Mac + KeyInit>(key: &[u8], msg: &[u8]) -> Vec<u8> {
    let mut m = <M as KeyInit>::new_from_slice(key).expect("HMAC takes any key length");
    m.update(msg);
    m.finalize().into_bytes().to_vec()
}

fn code_at(p: &Params, unix: u64) -> String {
    let counter = (unix / p.period).to_be_bytes();
    let h = match p.algo {
        Algo::Sha1 => hmac::<Hmac<sha1::Sha1>>(&p.secret, &counter),
        Algo::Sha256 => hmac::<Hmac<sha2::Sha256>>(&p.secret, &counter),
        Algo::Sha512 => hmac::<Hmac<sha2::Sha512>>(&p.secret, &counter),
    };
    let o = (h[h.len() - 1] & 0x0f) as usize;
    let bin = u32::from_be_bytes([h[o] & 0x7f, h[o + 1], h[o + 2], h[o + 3]]) as u64;
    let code = bin % 10u64.pow(p.digits);
    format!("{code:0width$}", width = p.digits as usize)
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The current code and the seconds it stays valid. None when the value is not a TOTP secret.
pub fn current(value: &str) -> Option<(String, u64)> {
    let p = parse(value)?;
    let t = now();
    Some((code_at(&p, t), p.period - t % p.period))
}

pub fn valid(value: &str) -> bool {
    parse(value).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    // RFC 6238 appendix B, 8 digits.
    #[test]
    fn rfc_vectors() {
        let sha1 = data_encoding::BASE32_NOPAD.encode(b"12345678901234567890");
        let p = parse(&format!("otpauth://totp/x?secret={sha1}&digits=8")).unwrap();
        assert_eq!(code_at(&p, 59), "94287082");
        assert_eq!(code_at(&p, 1111111109), "07081804");
        let sha256 = data_encoding::BASE32_NOPAD.encode(b"12345678901234567890123456789012");
        let p = parse(&format!(
            "otpauth://totp/x?secret={sha256}&digits=8&algorithm=SHA256"
        ))
        .unwrap();
        assert_eq!(code_at(&p, 59), "46119246");
        let bare = parse(&sha1.to_lowercase()).unwrap();
        assert_eq!(code_at(&bare, 59), "287082");
        assert!(parse("otpauth://hotp/x?secret=ABC").is_none());
    }
}
