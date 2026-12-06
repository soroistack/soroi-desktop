use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroizing;

use crate::{Error, Key, b64, hkdf, random, unb64};

const SEAL_INFO: &str = "soroi-secrets/v1/seal";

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

/// `s1.` box with a given ephemeral private key and nonce. Only tests pick them.
pub fn seal_to_with(
    recipient: &[u8; 32],
    plaintext: &[u8],
    context: &str,
    eph_private: [u8; 32],
    nonce: [u8; 24],
) -> String {
    let eph = StaticSecret::from(eph_private);
    let eph_public = PublicKey::from(&eph).to_bytes();
    let shared = Zeroizing::new(eph.diffie_hellman(&PublicKey::from(*recipient)).to_bytes());
    let key = seal_key(&shared, &eph_public, recipient);
    let mut body = eph_public.to_vec();
    body.extend_from_slice(&nonce);
    body.extend(encrypt(&key, &nonce, plaintext, context));
    format!("s1.{}", b64(&body))
}

pub fn seal_to(recipient: &[u8; 32], plaintext: &[u8], context: &str) -> Result<String, Error> {
    let eph = Zeroizing::new(random::<32>()?);
    Ok(seal_to_with(recipient, plaintext, context, *eph, random()?))
}

pub fn open_sealed(
    private: &[u8; 32],
    sealed: &str,
    context: &str,
) -> Result<Zeroizing<Vec<u8>>, Error> {
    let body = unb64(
        sealed
            .strip_prefix("s1.")
            .ok_or(Error::Format("s1 prefix"))?,
    )?;
    if body.len() < 32 + 24 + 16 {
        return Err(Error::Format("s1 length"));
    }
    let eph_public: [u8; 32] = body[..32].try_into().expect("32 bytes");
    let secret = StaticSecret::from(*private);
    let recipient = PublicKey::from(&secret).to_bytes();
    let shared = Zeroizing::new(
        secret
            .diffie_hellman(&PublicKey::from(eph_public))
            .to_bytes(),
    );
    let key = seal_key(&shared, &eph_public, &recipient);
    decrypt(&key, &body[32..56], &body[56..], context)
}

/// Opens an item blob: `x1.` with the vault key, `s1.` (an agent write) with the inbox private key.
pub fn open_with(
    vault_key: &[u8; 32],
    inbox_private: Option<&[u8; 32]>,
    sealed: &str,
    context: &str,
) -> Result<Zeroizing<Vec<u8>>, Error> {
    if sealed.starts_with("s1.") {
        open_sealed(inbox_private.ok_or(Error::Open)?, sealed, context)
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
        let sealed = seal_to(&me.enc_public(), b"vault key", "vault-key:v:1").unwrap();
        assert_eq!(
            &open_sealed(&me.enc_private, &sealed, "vault-key:v:1").unwrap()[..],
            b"vault key"
        );
        assert_eq!(
            open_sealed(&other.enc_private, &sealed, "vault-key:v:1"),
            Err(Error::Open)
        );
        assert_eq!(
            open_sealed(&me.enc_private, &sealed, "vault-key:v:2"),
            Err(Error::Open)
        );
    }
}
