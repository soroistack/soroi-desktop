use data_encoding::{BASE64URL_NOPAD, Encoding, Specification};
use std::sync::LazyLock;
use zeroize::Zeroizing;

use crate::Error;

pub fn b64(bytes: &[u8]) -> String {
    BASE64URL_NOPAD.encode(bytes)
}

pub fn unb64(text: &str) -> Result<Vec<u8>, Error> {
    BASE64URL_NOPAD
        .decode(text.as_bytes())
        .map_err(|_| Error::Format("base64url"))
}

static CROCKFORD: LazyLock<Encoding> = LazyLock::new(|| {
    let mut spec = Specification::new();
    spec.symbols.push_str("0123456789ABCDEFGHJKMNPQRSTVWXYZ");
    spec.encoding().expect("valid Crockford alphabet")
});

/// Crockford base32, upper case, no padding. Bits run from the first byte's high bit.
pub fn crockford(bytes: &[u8]) -> String {
    CROCKFORD.encode(bytes)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeKind {
    /// `A1-`: the secret key. Never sent to the server.
    SecretKey,
    /// `R1-`: the recovery code from the recovery kit.
    Recovery,
}

impl CodeKind {
    fn prefix(self) -> &'static str {
        match self {
            CodeKind::SecretKey => "A1",
            CodeKind::Recovery => "R1",
        }
    }
}

/// A secret key or recovery code: 16 random bytes shown as `A1-XXXXXX-XXXXXX-XXXXXX-XXXXXX-XX`.
#[derive(Clone)]
pub struct Code {
    pub kind: CodeKind,
    pub bytes: Zeroizing<[u8; 16]>,
}

impl Code {
    pub fn new(kind: CodeKind) -> Result<Code, Error> {
        Ok(Code {
            kind,
            bytes: Zeroizing::new(crate::random::<16>()?),
        })
    }

    pub fn from_bytes(kind: CodeKind, bytes: [u8; 16]) -> Code {
        Code {
            kind,
            bytes: Zeroizing::new(bytes),
        }
    }

    pub fn text(&self) -> Zeroizing<String> {
        let body = Zeroizing::new(crockford(&self.bytes[..]));
        let mut out = Zeroizing::new(String::from(self.kind.prefix()));
        for (i, c) in body.chars().enumerate() {
            if i % 6 == 0 {
                out.push('-');
            }
            out.push(c);
        }
        out
    }

    /// Reads a code as typed. Dashes, spaces and case are ignored.
    pub fn parse(kind: CodeKind, text: &str) -> Result<Code, Error> {
        let clean: Zeroizing<String> = Zeroizing::new(
            text.chars()
                .filter(|c| *c != '-' && !c.is_whitespace())
                .map(|c| c.to_ascii_uppercase())
                .collect(),
        );
        let body = clean
            .strip_prefix(kind.prefix())
            .ok_or(Error::Format("code prefix"))?;
        if body.len() != 26 {
            return Err(Error::Format("code length"));
        }
        // Crockford reads I and L as 1, O as 0, so a misread printed kit still opens.
        let body: Zeroizing<String> = Zeroizing::new(
            body.chars()
                .map(|c| match c {
                    'I' | 'L' => '1',
                    'O' => '0',
                    c => c,
                })
                .collect(),
        );
        let raw = Zeroizing::new(
            CROCKFORD
                .decode(body.as_bytes())
                .map_err(|_| Error::Format("code characters"))?,
        );
        let bytes: [u8; 16] = raw
            .as_slice()
            .try_into()
            .map_err(|_| Error::Format("code length"))?;
        Ok(Code::from_bytes(kind, bytes))
    }
}

impl std::fmt::Debug for Code {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Code({:?}, ***)", self.kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_round_trip_and_groups() {
        let code = Code::from_bytes(CodeKind::SecretKey, [0xab; 16]);
        let text = code.text();
        assert_eq!(text.len(), 3 + 26 + 4);
        let parts: Vec<&str> = text.split('-').collect();
        assert_eq!(
            parts.iter().map(|p| p.len()).collect::<Vec<_>>(),
            vec![2, 6, 6, 6, 6, 2]
        );
        let typed = text.to_lowercase().replace('-', " ");
        assert_eq!(
            *Code::parse(CodeKind::SecretKey, &typed).unwrap().bytes,
            [0xab; 16]
        );
        assert!(Code::parse(CodeKind::Recovery, &text).is_err());
        let zero = Code::from_bytes(CodeKind::Recovery, [0; 16])
            .text()
            .replace('0', "o");
        assert_eq!(
            *Code::parse(CodeKind::Recovery, &zero).unwrap().bytes,
            [0; 16]
        );
    }

    #[test]
    fn crockford_known_value() {
        assert_eq!(crockford(&[0xff]), "ZW");
        assert_eq!(crockford(&[0; 16]), "0".repeat(26));
    }
}
