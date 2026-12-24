use argon2::{Algorithm, Argon2, Params, Version};
use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use hkdf::Hkdf;
use ml_kem::{DecapsulationKey768, KeyExport};
use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroizing;

use crate::seal::Recipient;
use crate::{Error, Key, b64, crockford, unb64};

/// The 64-byte seed of an ML-KEM-768 key.
pub type KemSeed = Zeroizing<[u8; 64]>;

fn hkdf_n<const N: usize>(ikm: &[u8], salt: &[u8], info: &str) -> Zeroizing<[u8; N]> {
    let mut out = Zeroizing::new([0u8; N]);
    Hkdf::<Sha256>::new(Some(salt), ikm)
        .expand(info.as_bytes(), &mut out[..])
        .expect("a valid HKDF length");
    out
}

/// HKDF-SHA256 with a 32-byte output.
pub fn hkdf(ikm: &[u8], salt: &[u8], info: &str) -> Key {
    hkdf_n(ikm, salt, info)
}

/// Argon2id (m = 64 MiB, t = 3, p = 1) over the NFKC form of the master password.
pub fn kdf(master_password: &str, salt: &[u8]) -> Result<Key, Error> {
    let password: Zeroizing<String> = Zeroizing::new(master_password.nfkc().collect());
    let params = Params::new(65536, 3, 1, Some(32)).map_err(|_| Error::Format("argon2 params"))?;
    let mut out = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, &mut out[..])
        .map_err(|_| Error::Format("argon2 salt"))?;
    Ok(out)
}

/// `k2` in the spec: the secret key's half of the account unlock key.
pub fn secret_key_part(secret_key: &[u8; 16], account_id: &str) -> Key {
    hkdf(
        secret_key,
        account_id.as_bytes(),
        "soroi-secrets/v1/secret-key",
    )
}

/// The account unlock key from `k1 = kdf(...)` and `k2 = secret_key_part(...)`.
pub fn auk(k1: &[u8; 32], k2: &[u8; 32], account_id: &str) -> Key {
    let mut ikm = Zeroizing::new([0u8; 64]);
    ikm[..32].copy_from_slice(k1);
    ikm[32..].copy_from_slice(k2);
    hkdf(&ikm[..], account_id.as_bytes(), "soroi-secrets/v1/auk")
}

/// The full unlock: master password + secret key + account salt.
pub fn unlock_key(
    master_password: &str,
    secret_key: &[u8; 16],
    salt: &[u8],
    account_id: &str,
) -> Result<Key, Error> {
    let k1 = kdf(master_password, salt)?;
    let k2 = secret_key_part(secret_key, account_id);
    Ok(auk(&k1, &k2, account_id))
}

pub fn recovery_key(recovery_code: &[u8; 16], account_id: &str) -> Key {
    hkdf(
        recovery_code,
        account_id.as_bytes(),
        "soroi-secrets/v1/recovery",
    )
}

/// The account's X25519 (`enc`) and Ed25519 (`sig`) private keys.
#[derive(Clone)]
pub struct Keyset {
    pub enc_private: Zeroizing<[u8; 32]>,
    pub sig_private: Zeroizing<[u8; 32]>,
}

impl Keyset {
    pub fn new() -> Result<Keyset, Error> {
        Ok(Keyset {
            enc_private: crate::random_key()?,
            sig_private: crate::random_key()?,
        })
    }

    pub fn enc_public(&self) -> [u8; 32] {
        x25519_public(&self.enc_private)
    }

    pub fn sig_public(&self) -> [u8; 32] {
        SigningKey::from_bytes(&self.sig_private)
            .verifying_key()
            .to_bytes()
    }

    /// The ML-KEM key comes from the signing seed, so every device and the recovery kit have it.
    pub fn kem_seed(&self) -> KemSeed {
        hkdf_n(&self.sig_private[..], &[], "soroi-secrets/v2/account-kem")
    }

    pub fn recipient(&self) -> Recipient {
        Recipient {
            public: self.enc_public(),
            kem: Some(kem_public(&self.kem_seed())),
        }
    }

    /// `{"encPrivate": b64, "sigPrivate": b64}`, the plaintext of `keyset` and `recoveryKeyset`.
    pub fn to_json(&self) -> Zeroizing<String> {
        Zeroizing::new(format!(
            "{{\"encPrivate\":\"{}\",\"sigPrivate\":\"{}\"}}",
            b64(&self.enc_private[..]),
            b64(&self.sig_private[..])
        ))
    }

    pub fn from_json(json: &[u8]) -> Result<Keyset, Error> {
        let v: serde_json::Value =
            serde_json::from_slice(json).map_err(|_| Error::Format("keyset json"))?;
        let field = |name: &'static str| -> Result<Zeroizing<[u8; 32]>, Error> {
            let raw = Zeroizing::new(unb64(
                v.get(name)
                    .and_then(|x| x.as_str())
                    .ok_or(Error::Format(name))?,
            )?);
            let arr: [u8; 32] = raw.as_slice().try_into().map_err(|_| Error::Format(name))?;
            Ok(Zeroizing::new(arr))
        };
        Ok(Keyset {
            enc_private: field("encPrivate")?,
            sig_private: field("sigPrivate")?,
        })
    }
}

impl std::fmt::Debug for Keyset {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Keyset(***)")
    }
}

/// The X25519 public key of a private key. Vault inbox keys use it.
pub fn x25519_public(private: &[u8; 32]) -> [u8; 32] {
    PublicKey::from(&StaticSecret::from(*private)).to_bytes()
}

/// The ML-KEM-768 public key of a seed, 1184 bytes.
pub fn kem_public(seed: &[u8; 64]) -> Vec<u8> {
    DecapsulationKey768::from_seed((*seed).into())
        .encapsulation_key()
        .to_bytes()
        .to_vec()
}

/// Everyone who holds the vault key can make the inbox's ML-KEM key, so nothing extra is stored.
pub fn inbox_kem_seed(vault_key: &[u8; 32], vault_id: &str, key_version: u32) -> KemSeed {
    hkdf_n(
        vault_key,
        format!("vault-inbox:{vault_id}:{key_version}").as_bytes(),
        "soroi-secrets/v2/inbox-kem",
    )
}

pub fn kem_bundle_message(account_id: &str, enc_public: &[u8; 32], kem_public: &[u8]) -> String {
    format!(
        "soroi-secrets/v2/key-bundle:{account_id}:{}:{}",
        b64(enc_public),
        b64(kem_public)
    )
}

pub fn key_bundle_message(account_id: &str, enc_public: &[u8; 32]) -> String {
    format!(
        "soroi-secrets/v1/key-bundle:{account_id}:{}",
        b64(enc_public)
    )
}

pub fn sign(sig_private: &[u8; 32], message: &[u8]) -> [u8; 64] {
    SigningKey::from_bytes(sig_private).sign(message).to_bytes()
}

pub fn verify(sig_public: &[u8; 32], message: &[u8], signature: &[u8]) -> bool {
    let Ok(key) = VerifyingKey::from_bytes(sig_public) else {
        return false;
    };
    let Ok(sig) = ed25519_dalek::Signature::from_slice(signature) else {
        return false;
    };
    key.verify_strict(message, &sig).is_ok()
}

/// First 8 bytes of SHA-256 of `sigPublic`, Crockford base32. People compare it out of band.
pub fn fingerprint(sig_public: &[u8; 32]) -> String {
    crockford(&Sha256::digest(sig_public)[..8])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyset_json_round_trip() {
        let ks = Keyset::new().unwrap();
        let back = Keyset::from_json(ks.to_json().as_bytes()).unwrap();
        assert_eq!(back.enc_public(), ks.enc_public());
        assert_eq!(back.sig_public(), ks.sig_public());
    }

    #[test]
    fn key_bundle_signature_verifies() {
        let ks = Keyset::new().unwrap();
        let msg = key_bundle_message("0b6c1a4e-0000-4000-8000-000000000001", &ks.enc_public());
        let sig = sign(&ks.sig_private, msg.as_bytes());
        assert!(verify(&ks.sig_public(), msg.as_bytes(), &sig));
        assert!(!verify(&ks.sig_public(), b"other", &sig));
    }

    #[test]
    fn nfkc_password_matches() {
        let salt = [7u8; 16];
        assert_eq!(*kdf("ﬁ", &salt).unwrap(), *kdf("fi", &salt).unwrap());
    }
}
