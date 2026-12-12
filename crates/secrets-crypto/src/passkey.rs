//! WebAuthn passkeys in login items (SPEC.md "Passkeys"). ES256 only. The bytes match the
//! TypeScript package: RFC 6979 nonces and low-S DER signatures.

use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::Error;

pub const ES256: i64 = -7;

/// The authenticator id sites see. The same for every Soroi Secrets client.
pub const AAGUID: [u8; 16] = [
    0xa3, 0xc0, 0xbe, 0xd8, 0xea, 0x11, 0x4e, 0x0b, 0x9b, 0x34, 0x96, 0xab, 0xd8, 0x81, 0xa5, 0x31,
];

pub const USER_PRESENT: u8 = 0x01;
pub const USER_VERIFIED: u8 = 0x04;
pub const BACKUP_ELIGIBLE: u8 = 0x08;
pub const BACKED_UP: u8 = 0x10;
pub const ATTESTED: u8 = 0x40;
pub const ASSERT_FLAGS: u8 = USER_PRESENT | USER_VERIFIED | BACKUP_ELIGIBLE | BACKED_UP;
pub const CREATE_FLAGS: u8 = ASSERT_FLAGS | ATTESTED;

const PKCS8_HEAD: [u8; 36] = [
    0x30, 0x81, 0x87, 0x02, 0x01, 0x00, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02,
    0x01, 0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x04, 0x6d, 0x30, 0x6b, 0x02,
    0x01, 0x01, 0x04, 0x20,
];
const PKCS8_MID: [u8; 5] = [0xa1, 0x44, 0x03, 0x42, 0x00];
const PKCS8_SHORT_HEAD: [u8; 35] = [
    0x30, 0x41, 0x02, 0x01, 0x00, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01,
    0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x04, 0x27, 0x30, 0x25, 0x02, 0x01,
    0x01, 0x04, 0x20,
];
const SPKI_HEAD: [u8; 26] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a,
    0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
];

/// A P-256 signing key, read from or written as PKCS#8.
pub struct PasskeyKey(SigningKey);

impl PasskeyKey {
    pub fn generate() -> Result<PasskeyKey, Error> {
        loop {
            let scalar = Zeroizing::new(crate::random::<32>()?);
            if let Ok(k) = PasskeyKey::from_scalar(&scalar) {
                return Ok(k);
            }
        }
    }

    pub fn from_scalar(scalar: &[u8; 32]) -> Result<PasskeyKey, Error> {
        SigningKey::from_slice(scalar)
            .map(PasskeyKey)
            .map_err(|_| Error::Format("P-256 key"))
    }

    /// The long form (WebCrypto's export) or the form without the public point.
    pub fn from_pkcs8(der: &[u8]) -> Result<PasskeyKey, Error> {
        let long = PKCS8_HEAD.len() + 32 + PKCS8_MID.len() + 65;
        let start = if der.len() == long && der.starts_with(&PKCS8_HEAD) {
            PKCS8_HEAD.len()
        } else if der.len() == PKCS8_SHORT_HEAD.len() + 32 && der.starts_with(&PKCS8_SHORT_HEAD) {
            PKCS8_SHORT_HEAD.len()
        } else {
            return Err(Error::Format("not a P-256 PKCS#8 key"));
        };
        let scalar: Zeroizing<[u8; 32]> = Zeroizing::new(
            der[start..start + 32]
                .try_into()
                .map_err(|_| Error::Format("P-256 key"))?,
        );
        PasskeyKey::from_scalar(&scalar)
    }

    pub fn to_pkcs8(&self) -> Zeroizing<Vec<u8>> {
        let mut out = Zeroizing::new(Vec::with_capacity(138));
        out.extend_from_slice(&PKCS8_HEAD);
        out.extend_from_slice(&self.0.to_bytes());
        out.extend_from_slice(&PKCS8_MID);
        out.extend_from_slice(&self.public_key());
        out
    }

    /// The uncompressed point: 0x04, x, y.
    pub fn public_key(&self) -> [u8; 65] {
        let point = self.0.verifying_key().to_sec1_point(false);
        point
            .as_bytes()
            .try_into()
            .expect("an uncompressed P-256 point is 65 bytes")
    }

    pub fn spki(&self) -> Vec<u8> {
        [&SPKI_HEAD[..], &self.public_key()].concat()
    }

    /// COSE_Key `{1: 2, 3: -7, -1: 1, -2: x, -3: y}` in canonical CBOR.
    pub fn cose_key(&self) -> Vec<u8> {
        let p = self.public_key();
        let mut out = vec![0xa5, 0x01, 0x02, 0x03, 0x26, 0x20, 0x01, 0x21, 0x58, 0x20];
        out.extend_from_slice(&p[1..33]);
        out.extend_from_slice(&[0x22, 0x58, 0x20]);
        out.extend_from_slice(&p[33..65]);
        out
    }

    /// ECDSA over `authData || clientDataHash`, as DER.
    pub fn sign(&self, auth_data: &[u8], client_data_hash: &[u8]) -> Vec<u8> {
        let msg = [auth_data, client_data_hash].concat();
        let sig: Signature = self.0.sign(&msg);
        sig.normalize_s().to_der().as_bytes().to_vec()
    }
}

/// `credential` is the id and the key for a create; None for a sign-in.
pub fn authenticator_data(
    rp_id: &str,
    flags: u8,
    sign_count: u32,
    credential: Option<(&[u8], &PasskeyKey)>,
) -> Vec<u8> {
    let mut out = Sha256::digest(rp_id.as_bytes()).to_vec();
    out.push(flags);
    out.extend_from_slice(&sign_count.to_be_bytes());
    if let Some((id, key)) = credential {
        out.extend_from_slice(&AAGUID);
        out.extend_from_slice(&(id.len() as u16).to_be_bytes());
        out.extend_from_slice(id);
        out.extend_from_slice(&key.cose_key());
    }
    out
}

/// `{"fmt": "none", "attStmt": {}, "authData": authData}` in canonical CBOR.
pub fn attestation_object(auth_data: &[u8]) -> Vec<u8> {
    let mut out = vec![0xa3, 0x63];
    out.extend_from_slice(b"fmt");
    out.push(0x64);
    out.extend_from_slice(b"none");
    out.push(0x67);
    out.extend_from_slice(b"attStmt");
    out.extend_from_slice(&[0xa0, 0x68]);
    out.extend_from_slice(b"authData");
    let n = auth_data.len();
    if n < 24 {
        out.push(0x40 + n as u8);
    } else if n < 256 {
        out.extend_from_slice(&[0x58, n as u8]);
    } else {
        out.extend_from_slice(&[0x59, (n >> 8) as u8, n as u8]);
    }
    out.extend_from_slice(auth_data);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_round_trip_through_pkcs8() {
        let k = PasskeyKey::generate().unwrap();
        let back = PasskeyKey::from_pkcs8(&k.to_pkcs8()).unwrap();
        assert_eq!(back.public_key(), k.public_key());
        assert!(PasskeyKey::from_pkcs8(&[0u8; 32]).is_err());
        let sig = k.sign(b"auth", b"hash");
        assert_eq!(sig[0], 0x30);
    }
}
