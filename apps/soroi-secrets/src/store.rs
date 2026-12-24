//! The local copy in ~/.local/share/soroi-secrets. It holds only ciphertext, in the server's shape:
//! `account.json` (the account row plus the local secret key box) and `vault.json` (vaults,
//! grants, items and item history).

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::model::{GrantRow, ItemRow, VaultRow, VersionRow};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountFile {
    /// The Soroi user id once connected. Before that a local id, replaced on connect.
    pub account_id: String,
    pub salt: String,
    pub enc_public: String,
    pub sig_public: String,
    pub key_bundle_sig: String,
    pub keyset: String,
    pub recovery_keyset: String,
    /// The secret key, sealed with a key from the master password alone. The unlock needs the
    /// secret key before it can make the account unlock key.
    pub secret_key_box: String,
    /// True until the account is connected to Soroi.
    #[serde(default)]
    pub local: bool,
    pub created_at: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalCopy {
    #[serde(default)]
    pub vaults: Vec<VaultRow>,
    #[serde(default)]
    pub grants: Vec<GrantRow>,
    #[serde(default)]
    pub items: Vec<ItemRow>,
    #[serde(default)]
    pub versions: Vec<VersionRow>,
    /// Sync state per vault. A vault missing here is not on the server yet.
    #[serde(default)]
    pub remote: BTreeMap<String, RemoteVault>,
    /// The newest version of each item that the server has. Newer local versions wait for a push.
    #[serde(default)]
    pub synced: BTreeMap<String, u32>,
    /// Items deleted from the trash here. A full pull does not bring them back.
    #[serde(default)]
    pub purged: Vec<String>,
    /// Projects on the server that wait for their move to end-to-end encryption on the web.
    #[serde(default)]
    pub waiting: Vec<String>,
    /// The keyset and recovery keyset the server has. A password change or a new kit differs.
    #[serde(default)]
    pub sent_keyset: String,
    /// The first `sigPublic` seen for each person (trust on first use). A changed key is refused.
    #[serde(default)]
    pub pins: BTreeMap<String, String>,
    /// The server has the account's ML-KEM key, so every device of this person opens `s2.` boxes.
    #[serde(default)]
    pub kem_sent: bool,
}

/// What the last pull said about a vault, past the fields a backup keeps.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteVault {
    pub cursor: u64,
    pub can_edit: bool,
    #[serde(default)]
    pub rotate_due: bool,
    #[serde(default)]
    pub member_ids: Vec<String>,
    /// People with access and keys of their own, but no copy of the current vault key.
    #[serde(default)]
    pub pending_members: Vec<Member>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub user_id: String,
    pub enc_public: String,
    pub sig_public: String,
    pub key_bundle_sig: String,
    #[serde(default)]
    pub kem_public: Option<String>,
    #[serde(default)]
    pub kem_sig: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Store {
    pub dir: PathBuf,
}

impl Store {
    /// `SOROI_SECRETS_HOME` moves the store, for tests and screenshots.
    pub fn default_dir() -> PathBuf {
        if let Some(dir) = std::env::var_os("SOROI_SECRETS_HOME") {
            return PathBuf::from(dir);
        }
        dirs::data_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("soroi-secrets")
    }

    pub fn open() -> Store {
        Store {
            dir: Store::default_dir(),
        }
    }

    pub fn at(dir: &Path) -> Store {
        Store {
            dir: dir.to_path_buf(),
        }
    }

    fn account_path(&self) -> PathBuf {
        self.dir.join("account.json")
    }

    fn vault_path(&self) -> PathBuf {
        self.dir.join("vault.json")
    }

    pub fn has_account(&self) -> bool {
        self.account_path().exists()
    }

    pub fn load_account(&self) -> Result<Option<AccountFile>, String> {
        read_json(&self.account_path())
    }

    pub fn save_account(&self, a: &AccountFile) -> Result<(), String> {
        write_json(&self.account_path(), a)
    }

    pub fn load_copy(&self) -> Result<LocalCopy, String> {
        Ok(read_json(&self.vault_path())?.unwrap_or_default())
    }

    pub fn save_copy(&self, c: &LocalCopy) -> Result<(), String> {
        write_json(&self.vault_path(), c)
    }
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<Option<T>, String> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Writes a temp file and renames it, so a crash never leaves half a file. Owner-only rights.
pub fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let dir = path.parent().ok_or("no parent folder")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    let write = || -> std::io::Result<()> {
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
        let mut f = opts.open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    };
    write().map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{}: {e}", path.display())
    })
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    write_private(path, &bytes)
}
