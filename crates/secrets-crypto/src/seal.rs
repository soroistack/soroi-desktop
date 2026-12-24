use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use ml_kem::{Decapsulate, DecapsulationKey768, EncapsulationKey768, KeyExport};
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroizing;

use crate::{Error, Key, b64, hkdf, random, random_key, unb64};

const SEAL_INFO: &str = "soroi-secrets/v1/seal";
const HYBRID_INFO: &str = "soroi-secrets/v2/seal";
const KEM_CT: usize = 1088;

fn encrypt(key: &[u8; 32], nonce: &[u8; 24], plaintext: &[u8], context: &str) -> Vec<u8> {
    let cipher = XChaCha20Poly1305::new_from_slice(key).expect("32-byte key");
    cipher
        .encrypt(
            &XNonce::from(*nonce),
            Payload {
                msg: plaintext,
                aad: context.as_bytes(),
            },
        )
        .expect("XChaCha20-Poly1305 encrypt does not fail on in-memory data")
}

fn decrypt(
    key: &[u8; 32],
    nonce: &[u8],
    ct: &[u8],
    context: &str,
) -> Result<Zeroizing<Vec<u8>>, Error> {
    let nonce: [u8; 24] = nonce.try_into().map_err(|_| Error::Format("nonce"))?;
    let cipher = XChaCha20Poly1305::new_from_slice(key).expect("32-byte key");
    cipher
        .decrypt(
            &XNonce::from(nonce),
            Payload {
                msg: ct,
                aad: context.as_bytes(),
            },
        )
        .map(Zeroizing::new)
        .map_err(|_| Error::Open)
}

/// `x1.` box with a given nonce. Only tests and test vectors pick the nonce.
pub fn seal_sym_with(key: &[u8; 32], plaintext: &[u8], context: &str, nonce: [u8; 24]) -> String {
    let mut body = nonce.to_vec();
    body.extend(encrypt(key, &nonce, plaintext, context));
    format!("x1.{}", b64(&body))
}

pub fn seal_sym(key: &[u8; 32], plaintext: &[u8], context: &str) -> Result<String, Error> {
    Ok(seal_sym_with(key, plaintext, context, random()?))
}

pub fn open_sym(key: &[u8; 32], sealed: &str, context: &str) -> Result<Zeroizing<Vec<u8>>, Error> {
    let body = unb64(
        sealed
            .strip_prefix("x1.")
            .ok_or(Error::Format("x1 prefix"))?,
    )?;
    if body.len() < 24 + 16 {
        return Err(Error::Format("x1 length"));
    }
    decrypt(key, &body[..24], &body[24..], context)
}

fn seal_key(shared: &[u8; 32], eph_public: &[u8; 32], recipient: &[u8; 32]) -> Key {
    let mut salt = [0u8; 64];
    salt[..32].copy_from_slice(eph_public);
    salt[32..].copy_from_slice(recipient);
    hkdf(shared, &salt, SEAL_INFO)
}

/// Who a box is for. Without `kem` the box is `s1.`, which a quantum computer could open.
#[derive(Clone, Debug, PartialEq)]
pub struct Recipient {
    pub public: [u8; 32],
    pub kem: Option<Vec<u8>>,
}

/// The random parts of a box. Only tests and test vectors pick them.
pub struct SealRandom {
    pub eph_private: Zeroizing<[u8; 32]>,
    pub nonce: [u8; 24],
    pub kem: Zeroizing<[u8; 32]>,
}

// Both secrets go into the key, so an attacker has to break X25519 and ML-KEM.
fn hybrid_key(dh: &[u8; 32], kem_shared: &[u8], public_parts: [&[u8]; 4]) -> Key {
    let mut ikm = Zeroizing::new(dh.to_vec());
    ikm.reserve_exact(kem_shared.len());
    ikm.extend_from_slice(kem_shared);
    let salt = Sha256::digest(public_parts.concat());
    hkdf(&ikm, &salt, HYBRID_INFO)
}

pub fn seal_to_with(
    recipient: &Recipient,
    plaintext: &[u8],
    context: &str,
    random: &SealRandom,
) -> Result<String, Error> {
    let eph = StaticSecret::from(*random.eph_private);
    let eph_public = PublicKey::from(&eph).to_bytes();
    let shared = Zeroizing::new(
        eph.diffie_hellman(&PublicKey::from(recipient.public))
            .to_bytes(),
    );
    let mut body = eph_public.to_vec();
    let (prefix, key) = match &recipient.kem {
        None => ("s1.", seal_key(&shared, &eph_public, &recipient.public)),
        Some(kem) => {
            let bad = |_| Error::Format("ML-KEM key");
            let to = EncapsulationKey768::new(&kem.as_slice().try_into().map_err(bad)?)
                .map_err(|_| Error::Format("ML-KEM key"))?;
            let (ct, kem_shared) = to.encapsulate_deterministic(&(*random.kem).into());
            let kem_shared = Zeroizing::new(<[u8; 32]>::from(kem_shared));
            body.extend_from_slice(&ct);
            let parts = [&eph_public[..], &recipient.public, &ct, kem];
            ("s2.", hybrid_key(&shared, &kem_shared[..], parts))
        }
    };
    body.extend_from_slice(&random.nonce);
    body.extend(encrypt(&key, &random.nonce, plaintext, context));
    Ok(format!("{prefix}{}", b64(&body)))
}

pub fn seal_to(recipient: &Recipient, plaintext: &[u8], context: &str) -> Result<String, Error> {
    let random = SealRandom {
        eph_private: random_key()?,
        nonce: random()?,
        kem: random_key()?,
    };
    seal_to_with(recipient, plaintext, context, &random)
}

/// Opens an `s1.` or `s2.` box.
pub fn open_sealed(
    private: &[u8; 32],
    kem_seed: &[u8; 64],
    sealed: &str,
    context: &str,
) -> Result<Zeroizing<Vec<u8>>, Error> {
    let hybrid = is_hybrid(sealed);
    if !is_sealed(sealed) {
        return Err(Error::Format("s1 or s2 prefix"));
    }
    let body = unb64(&sealed[3..])?;
    let kem_len = if hybrid { KEM_CT } else { 0 };
    if body.len() < 32 + kem_len + 24 + 16 {
        return Err(Error::Format("sealed box length"));
    }
    let (head, rest) = body.split_at(32 + kem_len);
    let (eph_public, kem_ct) = head.split_at(32);
    let eph_public: [u8; 32] = eph_public.try_into().expect("32 bytes");
    let secret = StaticSecret::from(*private);
    let recipient = PublicKey::from(&secret).to_bytes();
    let shared = Zeroizing::new(
        secret
            .diffie_hellman(&PublicKey::from(eph_public))
            .to_bytes(),
    );
    let key = if hybrid {
        let kem = DecapsulationKey768::from_seed((*kem_seed).into());
        let ct = kem_ct.try_into().expect("an ML-KEM-768 ciphertext");
        let kem_shared = Zeroizing::new(<[u8; 32]>::from(kem.decapsulate(&ct)));
        let kem_public = kem.encapsulation_key().to_bytes();
        let parts = [&eph_public[..], &recipient, kem_ct, &kem_public];
        hybrid_key(&shared, &kem_shared[..], parts)
    } else {
        seal_key(&shared, &eph_public, &recipient)
    };
    decrypt(&key, &rest[..24], &rest[24..], context)
}

pub fn is_hybrid(sealed: &str) -> bool {
    sealed.starts_with("s2.")
}

pub fn is_sealed(sealed: &str) -> bool {
    sealed.starts_with("s1.") || is_hybrid(sealed)
}

/// Opens an item blob: `x1.` with the vault key, a sealed box (an agent write) with the inbox keys.
pub fn open_with(
    vault_key: &[u8; 32],
    inbox: Option<(&[u8; 32], &[u8; 64])>,
    sealed: &str,
    context: &str,
) -> Result<Zeroizing<Vec<u8>>, Error> {
    if is_sealed(sealed) {
        let (private, kem_seed) = inbox.ok_or(Error::Open)?;
        open_sealed(private, kem_seed, sealed, context)
    } else {
        open_sym(vault_key, sealed, context)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Keyset;

    #[test]
    fn sym_box_needs_same_context() {
        let key = [9u8; 32];
        let sealed = seal_sym(&key, b"hello", "item:a:b:1").unwrap();
        assert!(sealed.starts_with("x1."));
        assert_eq!(
            &open_sym(&key, &sealed, "item:a:b:1").unwrap()[..],
            b"hello"
        );
        assert_eq!(open_sym(&key, &sealed, "item:a:b:2"), Err(Error::Open));
        assert_eq!(
            open_sym(&[8u8; 32], &sealed, "item:a:b:1"),
            Err(Error::Open)
        );
    }

    #[test]
    fn public_box_opens_for_recipient_only() {
        let me = Keyset::new().unwrap();
        let other = Keyset::new().unwrap();
        let old = Recipient {
            public: me.enc_public(),
            kem: None,
        };
        for (to, prefix) in [(old, "s1."), (me.recipient(), "s2.")] {
            let sealed = seal_to(&to, b"vault key", "vault-key:v:1").unwrap();
            assert!(sealed.starts_with(prefix));
            let open = |who: &Keyset, kem: &Keyset, context: &str| {
                open_sealed(&who.enc_private, &kem.kem_seed(), &sealed, context)
            };
            assert_eq!(&open(&me, &me, "vault-key:v:1").unwrap()[..], b"vault key");
            assert_eq!(open(&other, &other, "vault-key:v:1"), Err(Error::Open));
            assert_eq!(open(&me, &me, "vault-key:v:2"), Err(Error::Open));
            // The X25519 key alone, which a quantum computer could find, does not open `s2.`.
            assert_eq!(open(&me, &other, "vault-key:v:1").is_ok(), prefix == "s1.");
        }
    }
}
