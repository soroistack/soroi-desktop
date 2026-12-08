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

/// True when both values hold the same key, so an import does not add a code twice.
pub fn same_key(a: &str, b: &str) -> bool {
    matches!((parse(a), parse(b)), (Some(x), Some(y)) if *x.secret == *y.secret)
}

/// One code from a Google Authenticator export.
pub struct Imported {
    pub link: String,
    pub issuer: String,
    pub account: String,
}

fn link_part(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~@".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn link(secret: &[u8], algo: Algo, digits: u32, issuer: &str, account: &str) -> String {
    let label = if issuer.is_empty() {
        link_part(account)
    } else {
        format!("{}:{}", link_part(issuer), link_part(account))
    };
    let mut out = format!(
        "otpauth://totp/{label}?secret={}",
        data_encoding::BASE32_NOPAD.encode(secret)
    );
    if !issuer.is_empty() {
        out.push_str(&format!("&issuer={}", link_part(issuer)));
    }
    match algo {
        Algo::Sha256 => out.push_str("&algorithm=SHA256"),
        Algo::Sha512 => out.push_str("&algorithm=SHA512"),
        Algo::Sha1 => {}
    }
    if digits != 6 {
        out.push_str(&format!("&digits={digits}"));
    }
    out
}

/// Protocol Buffers fields: (number, varint, bytes). Only what the export uses.
fn proto(mut b: &[u8]) -> Option<Vec<(u64, u64, &[u8])>> {
    fn varint(b: &mut &[u8]) -> Option<u64> {
        let mut v = 0u64;
        for shift in (0..64).step_by(7) {
            let (&byte, rest) = b.split_first()?;
            *b = rest;
            v |= u64::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return Some(v);
            }
        }
        None
    }
    let mut out = vec![];
    while !b.is_empty() {
        let key = varint(&mut b)?;
        match key & 7 {
            0 => out.push((key >> 3, varint(&mut b)?, &[][..])),
            2 => {
                let n = usize::try_from(varint(&mut b)?).ok()?;
                let (v, rest) = (b.get(..n)?, b.get(n..)?);
                b = rest;
                out.push((key >> 3, 0, v));
            }
            1 => b = b.get(8..)?,
            5 => b = b.get(4..)?,
            _ => return None,
        }
    }
    Some(out)
}

/// Reads an `otpauth-migration://offline?data=...` link from a Google Authenticator export QR
/// code. Returns the TOTP codes and how many entries were skipped (HOTP or unknown).
pub fn parse_migration(value: &str) -> Option<(Vec<Imported>, usize)> {
    let rest = value.trim().strip_prefix("otpauth-migration://")?;
    let query = rest.split_once('?')?.1;
    let data = query
        .split('&')
        .find_map(|p| p.strip_prefix("data="))
        .map(percent_decode)?;
    let data = data.replace([' ', '-'], "+").replace('_', "/");
    let data = data.trim_end_matches('=');
    let bytes = data_encoding::BASE64_NOPAD.decode(data.as_bytes()).ok()?;
    let (mut codes, mut skipped) = (vec![], 0);
    for (n, _, entry) in proto(&bytes)? {
        if n != 1 {
            continue;
        }
        let (mut secret, mut name, mut issuer) = (vec![], String::new(), String::new());
        let (mut algo, mut digits, mut kind) = (1, 1, 2);
        for (f, v, b) in proto(entry)? {
            match f {
                1 => secret = b.to_vec(),
                2 => name = String::from_utf8_lossy(b).into_owned(),
                3 => issuer = String::from_utf8_lossy(b).into_owned(),
                4 => algo = v,
                5 => digits = v,
                6 => kind = v,
                _ => {}
            }
        }
        let algo = match algo {
            0 | 1 => Some(Algo::Sha1),
            2 => Some(Algo::Sha256),
            3 => Some(Algo::Sha512),
            _ => None,
        };
        let Some(algo) = algo.filter(|_| kind == 2 && !secret.is_empty()) else {
            skipped += 1;
            continue;
        };
        // Google Authenticator keeps "Issuer:account" in the name when the issuer is empty.
        let (from_name, account) = match name.split_once(':') {
            Some((i, a)) => (i.trim().to_string(), a.trim().to_string()),
            None => (String::new(), name.trim().to_string()),
        };
        if issuer.is_empty() {
            issuer = from_name;
        }
        let digits = if digits == 2 { 8 } else { 6 };
        codes.push(Imported {
            link: link(&secret, algo, digits, &issuer, &account),
            issuer,
            account,
        });
    }
    Some((codes, skipped))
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

    fn field(n: u8, b: &[u8]) -> Vec<u8> {
        let mut v = vec![n << 3 | 2, b.len() as u8];
        v.extend_from_slice(b);
        v
    }

    // The same payload as `totp.test.ts` in the web repo, so both apps read it the same way.
    #[test]
    fn google_export() {
        let mut gh = field(1, b"12345678901234567890");
        gh.extend(field(2, b"kaarel@example.com"));
        gh.extend(field(3, b"GitHub"));
        gh.extend([4 << 3, 1, 5 << 3, 1, 6 << 3, 2]);
        let mut ex = field(1, b"12345678901234567890");
        ex.extend(field(2, b"Example:me"));
        ex.extend([4 << 3, 1, 5 << 3, 2, 6 << 3, 2]);
        let mut hotp = field(1, b"abc");
        hotp.extend([6 << 3, 1]);
        let mut payload = field(1, &gh);
        payload.extend(field(1, &ex));
        payload.extend(field(1, &hotp));
        let data = data_encoding::BASE64
            .encode(&payload)
            .replace('+', "%2B")
            .replace('/', "%2F")
            .replace('=', "%3D");
        let (codes, skipped) =
            parse_migration(&format!("otpauth-migration://offline?data={data}")).unwrap();
        assert_eq!(skipped, 1);
        assert_eq!(codes.len(), 2);
        assert_eq!(codes[0].issuer, "GitHub");
        assert_eq!(codes[0].account, "kaarel@example.com");
        assert_eq!(code_at(&parse(&codes[0].link).unwrap(), 59), "287082");
        assert_eq!(codes[1].issuer, "Example");
        assert_eq!(codes[1].account, "me");
        assert_eq!(code_at(&parse(&codes[1].link).unwrap(), 59), "94287082");
        assert!(parse_migration("otpauth://totp/x?secret=ABC").is_none());
    }
}
