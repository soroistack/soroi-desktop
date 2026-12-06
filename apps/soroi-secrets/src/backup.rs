//! Daily encrypted backup files (SPEC.md "Backups"): the pull payload plus the account fields.
//! The master password and the secret key open one with no server. Keeps the newest 30.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use soroi_secrets_crypto::{Keyset, b64, key_bundle_message, sign};

use crate::model::{GrantRow, ItemRow, VaultRow};
use crate::store::{AccountFile, LocalCopy};
use crate::vault::Session;

pub const KEEP: usize = 30;
const PREFIX: &str = "secrets-backup-";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Backup {
    pub format: String,
    pub version: u32,
    pub account_id: String,
    pub salt: String,
    pub keyset: String,
    pub vaults: Vec<VaultRow>,
    pub grants: Vec<GrantRow>,
    pub items: Vec<ItemRow>,
}

impl Backup {
    pub fn of(s: &Session) -> Backup {
        Backup {
            format: "soroi-secrets-backup".into(),
            version: 1,
            account_id: s.account.account_id.clone(),
            salt: s.account.salt.clone(),
            keyset: s.account.keyset.clone(),
            vaults: s.copy.vaults.clone(),
            grants: s.copy.grants.clone(),
            items: s.copy.items.clone(),
        }
    }

    pub fn read(path: &Path) -> Result<Backup, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let b: Backup = serde_json::from_slice(&bytes)
            .map_err(|e| format!("{}: not a Secrets backup ({e})", path.display()))?;
        if b.format != "soroi-secrets-backup" || b.version != 1 {
            return Err(format!(
                "{}: unknown backup format {} v{}",
                path.display(),
                b.format,
                b.version
            ));
        }
        Ok(b)
    }

    /// The account and local copy in this app's shape. The backup has no recovery keyset and no
    /// public keys: the public keys come from the keyset once open, the recovery keyset from a new kit.
    pub fn parts(&self) -> (AccountFile, LocalCopy) {
        let account = AccountFile {
            account_id: self.account_id.clone(),
            salt: self.salt.clone(),
            enc_public: String::new(),
            sig_public: String::new(),
            key_bundle_sig: String::new(),
            keyset: self.keyset.clone(),
            recovery_keyset: String::new(),
            secret_key_box: String::new(),
            local: true,
            created_at: crate::model::now_iso(),
        };
        let copy = LocalCopy {
            cursor: None,
            vaults: self.vaults.clone(),
            grants: self.grants.clone(),
            items: self.items.clone(),
            versions: vec![],
            pending: vec![],
        };
        (account, copy)
    }
}

/// Fills the public key fields of a restored account from its keyset.
pub fn complete_account(a: &mut AccountFile, keyset: &Keyset) {
    let enc = keyset.enc_public();
    a.enc_public = b64(&enc);
    a.sig_public = b64(&keyset.sig_public());
    a.key_bundle_sig = b64(&sign(
        &keyset.sig_private,
        key_bundle_message(&a.account_id, &enc).as_bytes(),
    ));
}

fn files(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with(PREFIX) && n.ends_with(".json"))
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

pub fn newest(dir: &Path) -> Option<PathBuf> {
    files(dir).pop()
}

/// Writes today's backup unless one exists, then removes all but the newest 30.
/// Returns the new file, or None when today's was there already.
pub fn daily(s: &Session, dir: &Path) -> Result<Option<PathBuf>, String> {
    let name = format!("{PREFIX}{}.json", chrono::Local::now().format("%Y-%m-%d"));
    let path = dir.join(name);
    if path.exists() {
        return Ok(None);
    }
    write(s, &path)?;
    let all = files(dir);
    for old in all.iter().take(all.len().saturating_sub(KEEP)) {
        let _ = std::fs::remove_file(old);
    }
    Ok(Some(path))
}

pub fn write(s: &Session, path: &Path) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(&Backup::of(s)).map_err(|e| e.to_string())?;
    crate::store::write_private(path, &bytes)
}

/// The plain export `backup open` prints: every vault with its items, trash included.
pub fn export(s: &Session) -> Value {
    let vaults: Vec<Value> = s
        .copy
        .vaults
        .iter()
        .map(|v| {
            let items: Vec<Value> = s
                .entries
                .iter()
                .filter(|e| e.row.vault_id == v.id)
                .map(|e| {
                    let mut item = serde_json::to_value(&e.data).unwrap_or_default();
                    item["id"] = json!(e.row.id);
                    item["updatedAt"] = json!(e.row.updated_at);
                    item["deletedAt"] = json!(e.row.deleted_at);
                    item
                })
                .collect();
            json!({ "id": v.id, "kind": v.kind, "name": s.vault_names.get(&v.id), "items": items })
        })
        .collect();
    json!({
        "format": "soroi-secrets-export",
        "accountId": s.account.account_id,
        "exportedAt": crate::model::now_iso(),
        "vaults": vaults,
        "unreadableItems": s.broken,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::tests::{login, temp_store};

    #[test]
    fn backup_opens_without_the_store_and_restores() {
        let store = temp_store("backup");
        let (mut s, kit) = Session::create(store.clone(), "correct horse battery").unwrap();
        s.add(None, login("GitHub", "https://github.com", "kaarel", "pw1"))
            .unwrap();
        let dir = store.dir.join("backups");
        let path = daily(&s, &dir).unwrap().unwrap();
        assert!(daily(&s, &dir).unwrap().is_none());
        drop(s);

        let b = Backup::read(&path).unwrap();
        let (account, copy) = b.parts();
        assert!(
            Session::open_backup(
                account.clone(),
                copy.clone(),
                "wrong password!!",
                &kit.secret_key.text()
            )
            .is_err()
        );
        let opened = Session::open_backup(
            account.clone(),
            copy.clone(),
            "correct horse battery",
            &kit.secret_key.text(),
        )
        .unwrap();
        let out = export(&opened);
        assert_eq!(out["vaults"][0]["name"], "Personal");
        assert_eq!(out["vaults"][0]["items"][0]["fields"][0]["value"], "pw1");

        let fresh = temp_store("backup-restore");
        let restored = Session::restore(
            fresh.clone(),
            account,
            copy,
            "correct horse battery",
            &kit.secret_key.text(),
        )
        .unwrap();
        assert_eq!(restored.entries.len(), 1);
        assert!(!restored.account.enc_public.is_empty());
        let _ = std::fs::remove_dir_all(&store.dir);
        let _ = std::fs::remove_dir_all(&fresh.dir);
    }

    #[test]
    fn keeps_the_newest_thirty() {
        let dir = std::env::temp_dir().join(format!("soroi-secrets-prune-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for d in 1..=35 {
            std::fs::write(dir.join(format!("{PREFIX}2026-01-{d:02}.json")), "{}").unwrap();
        }
        let all = files(&dir);
        for old in all.iter().take(all.len().saturating_sub(KEEP)) {
            std::fs::remove_file(old).unwrap();
        }
        assert_eq!(files(&dir).len(), KEEP);
        assert!(
            newest(&dir)
                .unwrap()
                .ends_with("secrets-backup-2026-01-35.json")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
