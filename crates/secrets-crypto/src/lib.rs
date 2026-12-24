//! Soroi Secrets end-to-end format, v1. The contract is SPEC.md in the soroi repo
//! (`packages/secrets-crypto/SPEC.md`). The TypeScript package and this crate must pass the
//! same `test-vectors.json`.

mod codes;
mod keys;
pub mod passkey;
mod seal;

pub use codes::{Code, CodeKind, b64, crockford, unb64};
pub use keys::{
    KemSeed, Keyset, auk, fingerprint, hkdf, inbox_kem_seed, kdf, kem_bundle_message, kem_public,
    key_bundle_message, recovery_key, secret_key_part, sign, unlock_key, verify, x25519_public,
};
pub use passkey::PasskeyKey;
pub use seal::{
    Recipient, SealRandom, is_hybrid, is_sealed, open_sealed, open_sym, open_with, seal_sym,
    seal_sym_with, seal_to, seal_to_with,
};
pub use zeroize::Zeroizing;

pub type Key = Zeroizing<[u8; 32]>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The text is not a box, a code or base64url the format allows.
    Format(&'static str),
    /// Wrong key, wrong context or a changed ciphertext.
    Open,
    /// The system gave no random bytes.
    Random,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Format(what) => write!(f, "bad format: {what}"),
            Error::Open => f.write_str("cannot open: wrong key or changed data"),
            Error::Random => f.write_str("no random bytes from the system"),
        }
    }
}

impl std::error::Error for Error {}

pub fn random<const N: usize>() -> Result<[u8; N], Error> {
    let mut out = [0u8; N];
    getrandom::fill(&mut out).map_err(|_| Error::Random)?;
    Ok(out)
}

pub fn random_key() -> Result<Key, Error> {
    Ok(Zeroizing::new(random::<32>()?))
}
