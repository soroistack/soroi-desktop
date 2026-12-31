//! An unlocked account: the keyset, the vault keys and the opened items. Every write seals a new
//! item version and saves the local copy at once. Locking drops this; the keys zero on drop.

use std::collections::HashMap;

use soroi_secrets_crypto::{
    self as crypto, Code, CodeKind, Key, Keyset, Recipient, Zeroizing, b64, hkdf, open_sealed,
    open_sym, open_with, seal_sym, seal_to, unb64,
};

use crate::keystore;
use crate::model::{
    GrantRow, ItemData, ItemRow, VaultRow, VersionRow, item_context, new_id, now_iso, parse_iso,
};
use crate::store::{AccountFile, LocalCopy, Store};

pub const TRASH_DAYS: i64 = 30;

pub struct Entry {
    pub row: ItemRow,
    pub data: ItemData,
}

pub struct NewAccount {
    pub secret_key: Code,
    pub recovery_code: Code,
}

pub struct Session {
    pub store: Store,
    pub account: AccountFile,
    pub(crate) keyset: Keyset,
    pub(crate) secret_key: Zeroizing<[u8; 16]>,
    pub(crate) vault_keys: HashMap<(String, u32), Key>,
    pub(crate) inbox_keys: HashMap<(String, u32), Key>,
    pub copy: LocalCopy,
    pub entries: Vec<Entry>,
    pub vault_names: HashMap<String, String>,
    /// Items that did not open: a missing key or a damaged box. Shown, never dropped.
    pub broken: Vec<String>,
    /// A backup opened for reading. Nothing is written.
    read_only: bool,
}

fn local_key_context(account_id: &str) -> String {
    format!("local-secret-key:{account_id}")
}

/// Seals the secret key with a key from the master password alone. Only this device reads it.
fn local_key(k1: &[u8; 32], account_id: &str) -> Key {
    hkdf(
        k1,
        account_id.as_bytes(),
        "soroi-secrets/desktop/v1/local-secret-key",
    )
}

fn err(e: crypto::Error) -> String {
    e.to_string()
}

pub(crate) struct Unlocked {
    keyset: Keyset,
    auk: Key,
    secret_key: Zeroizing<[u8; 16]>,
}

pub(crate) fn open_with_password(a: &AccountFile, password: &str) -> Result<Unlocked, String> {
    let salt = unb64(&a.salt).map_err(err)?;
    let k1 = crypto::kdf(password, &salt).map_err(err)?;
    let sk_raw = open_sym(
        &local_key(&k1, &a.account_id),
        &a.secret_key_box,
        &local_key_context(&a.account_id),
    )
    .map_err(|_| "Wrong master password".to_string())?;
    let secret_key: [u8; 16] = sk_raw
        .as_slice()
        .try_into()
        .map_err(|_| "Damaged secret key box".to_string())?;
    let k2 = crypto::secret_key_part(&secret_key, &a.account_id);
    let auk = crypto::auk(&k1, &k2, &a.account_id);
    let json = open_sym(&auk, &a.keyset, &format!("keyset:{}", a.account_id))
        .map_err(|_| "Wrong master password".to_string())?;
    Ok(Unlocked {
        keyset: Keyset::from_json(&json).map_err(err)?,
        auk,
        secret_key: Zeroizing::new(secret_key),
    })
}

/// Builds the account fields for a password and secret key. Used on create, password change and recovery.
pub(crate) fn seal_account(
    a: &mut AccountFile,
    keyset: &Keyset,
    password: &str,
    secret_key: &[u8; 16],
) -> Result<Key, String> {
    let salt = unb64(&a.salt).map_err(err)?;
    let k1 = crypto::kdf(password, &salt).map_err(err)?;
    let k2 = crypto::secret_key_part(secret_key, &a.account_id);
    let auk = crypto::auk(&k1, &k2, &a.account_id);
    a.keyset = seal_sym(
        &auk,
        keyset.to_json().as_bytes(),
        &format!("keyset:{}", a.account_id),
    )
    .map_err(err)?;
    a.secret_key_box = seal_sym(
        &local_key(&k1, &a.account_id),
        secret_key,
        &local_key_context(&a.account_id),
    )
    .map_err(err)?;
    Ok(auk)
}

pub(crate) fn seal_recovery(
    a: &mut AccountFile,
    keyset: &Keyset,
    code: &Code,
) -> Result<(), String> {
    let rk = crypto::recovery_key(&code.bytes, &a.account_id);
    a.recovery_keyset = seal_sym(
        &rk,
        keyset.to_json().as_bytes(),
        &format!("recovery-keyset:{}", a.account_id),
    )
    .map_err(err)?;
    Ok(())
}

/// Opens a keyset with the master password and secret key, for an account from the server.
pub(crate) fn open_keyset(
    a: &AccountFile,
    password: &str,
    secret_key: &[u8; 16],
) -> Result<Keyset, String> {
    let salt = unb64(&a.salt).map_err(err)?;
    let k1 = crypto::kdf(password, &salt).map_err(err)?;
    let k2 = crypto::secret_key_part(secret_key, &a.account_id);
    let auk = crypto::auk(&k1, &k2, &a.account_id);
    let json = open_sym(&auk, &a.keyset, &format!("keyset:{}", a.account_id))
        .map_err(|_| "Wrong master password or secret key".to_string())?;
    Keyset::from_json(&json).map_err(err)
}

pub fn check_password(password: &str) -> Result<(), String> {
    if password.chars().count() < 10 {
        return Err("Use at least 10 characters".into());
    }
    Ok(())
}

impl Session {
    /// A new account with a personal vault, saved locally. The codes go into the recovery kit.
    /// `user_id` is the Soroi user id when the account goes to Soroi next.
    pub fn create(
        store: Store,
        password: &str,
        user_id: Option<&str>,
    ) -> Result<(Session, NewAccount), String> {
        check_password(password)?;
        if store.has_account() {
            return Err("This computer already has a Secrets account".into());
        }
        let keyset = Keyset::new().map_err(err)?;
        let secret_key = Code::new(CodeKind::SecretKey).map_err(err)?;
        let recovery_code = Code::new(CodeKind::Recovery).map_err(err)?;
        let account_id = user_id.map_or_else(new_id, str::to_string);
        let enc_public = keyset.enc_public();
        let bundle = crypto::key_bundle_message(&account_id, &enc_public);
        let mut a = AccountFile {
            salt: b64(&crypto::random::<16>().map_err(err)?),
            enc_public: b64(&enc_public),
            sig_public: b64(&keyset.sig_public()),
            key_bundle_sig: b64(&crypto::sign(&keyset.sig_private, bundle.as_bytes())),
            keyset: String::new(),
            recovery_keyset: String::new(),
            secret_key_box: String::new(),
            local: true,
            created_at: now_iso(),
            account_id,
        };
        let auk = seal_account(&mut a, &keyset, password, &secret_key.bytes)?;
        seal_recovery(&mut a, &keyset, &recovery_code)?;

        let mut copy = LocalCopy::default();
        let me = keyset.recipient();
        new_vault(&mut copy, &a.account_id, &me, "personal", "Personal")?;
        store.save_copy(&copy)?;
        store.save_account(&a)?;
        let _ = keystore::put(&a.account_id, &auk, &secret_key.bytes);
        let session = Session::open(
            store,
            a,
            Unlocked {
                keyset,
                auk,
                secret_key: secret_key.bytes.clone(),
            },
            copy,
        )?;
        Ok((
            session,
            NewAccount {
                secret_key,
                recovery_code,
            },
        ))
    }

    pub fn unlock_password(store: Store, password: &str) -> Result<Session, String> {
        let a = store.load_account()?.ok_or("No account on this computer")?;
        let u = open_with_password(&a, password)?;
        let _ = keystore::put(&a.account_id, &u.auk, &u.secret_key);
        let copy = store.load_copy()?;
        Session::open(store, a, u, copy)
    }

    /// The daily unlock from the OS keyring. None when it holds nothing valid.
    pub fn unlock_quick(store: Store) -> Option<Result<Session, String>> {
        let a = store.load_account().ok()??;
        let q = keystore::get(&a.account_id)?;
        let json = match open_sym(&q.auk, &a.keyset, &format!("keyset:{}", a.account_id)) {
            Ok(j) => j,
            Err(_) => {
                keystore::forget(&a.account_id);
                return None;
            }
        };
        Some((|| {
            let keyset = Keyset::from_json(&json).map_err(err)?;
            let copy = store.load_copy()?;
            Session::open(
                store,
                a,
                Unlocked {
                    keyset,
                    auk: q.auk,
                    secret_key: q.secret_key,
                },
                copy,
            )
        })())
    }

    pub fn has_quick(store: &Store) -> bool {
        store
            .load_account()
            .ok()
            .flatten()
            .is_some_and(|a| keystore::get(&a.account_id).is_some())
    }

    /// Opens the account with the recovery kit and sets a new master password.
    pub fn recover(
        store: Store,
        secret_key: &str,
        recovery_code: &str,
        new_password: &str,
    ) -> Result<Session, String> {
        check_password(new_password)?;
        let mut a = store.load_account()?.ok_or("No account on this computer")?;
        let sk = Code::parse(CodeKind::SecretKey, secret_key)
            .map_err(|_| "That is not a secret key (A1-…)".to_string())?;
        let rc = Code::parse(CodeKind::Recovery, recovery_code)
            .map_err(|_| "That is not a recovery code (R1-…)".to_string())?;
        let rk = crypto::recovery_key(&rc.bytes, &a.account_id);
        let json = open_sym(
            &rk,
            &a.recovery_keyset,
            &format!("recovery-keyset:{}", a.account_id),
        )
        .map_err(|_| "The recovery code does not open this account".to_string())?;
        let keyset = Keyset::from_json(&json).map_err(err)?;
        let auk = seal_account(&mut a, &keyset, new_password, &sk.bytes)?;
        store.save_account(&a)?;
        let _ = keystore::put(&a.account_id, &auk, &sk.bytes);
        let copy = store.load_copy()?;
        Session::open(
            store,
            a,
            Unlocked {
                keyset,
                auk,
                secret_key: sk.bytes.clone(),
            },
            copy,
        )
    }

    /// A session for an account that was just written to `store`.
    pub(crate) fn open_new(
        store: Store,
        account: AccountFile,
        keyset: Keyset,
        secret_key: Zeroizing<[u8; 16]>,
        auk: Key,
    ) -> Result<Session, String> {
        let _ = keystore::put(&account.account_id, &auk, &secret_key);
        let copy = store.load_copy()?;
        Session::open(
            store,
            account,
            Unlocked {
                keyset,
                auk,
                secret_key,
            },
            copy,
        )
    }

    fn open(
        store: Store,
        account: AccountFile,
        u: Unlocked,
        copy: LocalCopy,
    ) -> Result<Session, String> {
        let mut s = Session {
            store,
            account,
            keyset: u.keyset,
            secret_key: u.secret_key,
            vault_keys: HashMap::new(),
            inbox_keys: HashMap::new(),
            copy,
            entries: vec![],
            vault_names: HashMap::new(),
            broken: vec![],
            read_only: false,
        };
        drop(u.auk);
        s.load_keys();
        s.purge_old_trash();
        s.open_items()?;
        Ok(s)
    }

    pub(crate) fn load_keys(&mut self) {
        self.vault_keys.clear();
        self.inbox_keys.clear();
        self.vault_names.clear();
        let me = self.account.account_id.clone();
        let kem_seed = self.keyset.kem_seed();
        for g in self.copy.grants.iter().filter(|g| g.user_id == me) {
            let context = format!("vault-key:{}:{}", g.vault_id, g.key_version);
            if let Ok(raw) = open_sealed(&self.keyset.enc_private, &kem_seed, &g.grant, &context)
                && let Ok(key) = <[u8; 32]>::try_from(raw.as_slice())
            {
                self.vault_keys
                    .insert((g.vault_id.clone(), g.key_version), Zeroizing::new(key));
            }
        }
        for v in &self.copy.vaults {
            // Each older key is sealed with the one above it.
            let mut history: Vec<_> = v.history.iter().collect();
            history.sort_by_key(|h| std::cmp::Reverse(h.key_version));
            for h in history {
                let Some(above) = self
                    .vault_keys
                    .get(&(v.id.clone(), h.key_version + 1))
                    .cloned()
                else {
                    continue;
                };
                let context = format!("vault-key-history:{}:{}", v.id, h.key_version);
                if let Ok(raw) = open_sym(&above, &h.key, &context)
                    && let Ok(key) = <[u8; 32]>::try_from(raw.as_slice())
                {
                    self.vault_keys
                        .insert((v.id.clone(), h.key_version), Zeroizing::new(key));
                }
            }
            let current = self.vault_keys.get(&(v.id.clone(), v.key_version)).cloned();
            if let Some(current) = &current
                && let Ok(raw) = open_sym(
                    current,
                    &v.inbox_private,
                    &format!("vault-inbox:{}:{}", v.id, v.key_version),
                )
                && let Ok(key) = <[u8; 32]>::try_from(raw.as_slice())
            {
                self.inbox_keys
                    .insert((v.id.clone(), v.key_version), Zeroizing::new(key));
            }
            let name = if v.name.starts_with("x1.") {
                current
                    .and_then(|k| open_sym(&k, &v.name, &format!("vault-name:{}", v.id)).ok())
                    .map(|n| String::from_utf8_lossy(&n).into_owned())
                    .unwrap_or_else(|| "Vault".into())
            } else {
                v.name.clone()
            };
            self.vault_names.insert(v.id.clone(), name);
        }
    }

    /// Where this account's own vault keys go. Another device may be too old for ML-KEM until the
    /// server has the key.
    pub(crate) fn me(&self) -> Recipient {
        let mut me = self.keyset.recipient();
        if !self.account.local && !self.copy.kem_sent {
            me.kem = None;
        }
        me
    }

    /// True when the vault is on the server and this account may change it.
    pub fn can_edit(&self, vault_id: &str) -> bool {
        self.copy
            .remote
            .get(vault_id)
            .is_none_or(|r| r.can_edit && !r.rotate_due)
    }

    /// Local versions newer than the server's, waiting for a push.
    pub fn unsynced(&self, row: &ItemRow) -> bool {
        row.version > self.copy.synced.get(&row.id).copied().unwrap_or(0)
    }

    pub(crate) fn open_blob(
        &self,
        vault_id: &str,
        item_id: &str,
        version: u32,
        key_version: u32,
        blob: &str,
    ) -> Result<ItemData, String> {
        let key = self
            .vault_keys
            .get(&(vault_id.to_string(), key_version))
            .ok_or("No key for this vault version")?;
        let inbox = self.inbox_keys.get(&(vault_id.to_string(), key_version));
        let kem_seed = crypto::inbox_kem_seed(key, vault_id, key_version);
        let json = open_with(
            key,
            inbox.map(|k| (&**k, &*kem_seed)),
            blob,
            &item_context(vault_id, item_id, version),
        )
        .map_err(err)?;
        serde_json::from_slice(&json).map_err(|e| e.to_string())
    }

    pub(crate) fn open_items(&mut self) -> Result<(), String> {
        self.entries.clear();
        self.broken.clear();
        let mut agent_writes = vec![];
        for row in self.copy.items.clone() {
            match self.open_blob(
                &row.vault_id,
                &row.id,
                row.version,
                row.key_version,
                &row.blob,
            ) {
                Ok(data) => {
                    if crypto::is_sealed(&row.blob) {
                        agent_writes.push(row.id.clone());
                    }
                    self.entries.push(Entry { row, data });
                }
                Err(_) => self.broken.push(row.id.clone()),
            }
        }
        // Agent writes are sealed to the inbox key. Re-seal them with the vault key as a new version.
        if self.read_only {
            return Ok(());
        }
        for id in agent_writes {
            let Some(e) = self.entries.iter().find(|e| e.row.id == id) else {
                continue;
            };
            if !self.can_edit(&e.row.vault_id) {
                continue;
            }
            let (data, source, deleted) = (
                e.data.clone(),
                e.row.source.clone(),
                e.row.deleted_at.clone(),
            );
            self.write_version(&id, data, &source, deleted, false)?;
        }
        Ok(())
    }

    fn purge_old_trash(&mut self) {
        let now = chrono::Utc::now();
        let old: Vec<String> = self
            .copy
            .items
            .iter()
            .filter(|r| {
                r.deleted_at
                    .as_deref()
                    .and_then(parse_iso)
                    .is_some_and(|d| (now - d).num_days() >= TRASH_DAYS)
            })
            .map(|r| r.id.clone())
            .collect();
        for id in old {
            self.copy.items.retain(|r| r.id != id);
            self.copy.versions.retain(|v| v.item_id != id);
        }
    }

    pub fn account_id(&self) -> &str {
        &self.account.account_id
    }

    pub fn fingerprint(&self) -> String {
        crypto::fingerprint(&self.keyset.sig_public())
    }

    pub fn secret_key_text(&self) -> Zeroizing<String> {
        Code::from_bytes(CodeKind::SecretKey, *self.secret_key).text()
    }

    pub fn personal_vault(&self) -> Option<&VaultRow> {
        self.copy
            .vaults
            .iter()
            .find(|v| v.kind == "personal")
            .or(self.copy.vaults.first())
    }

    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.row.id == id)
    }

    pub(crate) fn save(&self) -> Result<(), String> {
        if self.read_only {
            return Err("A backup opens read-only".into());
        }
        self.store.save_copy(&self.copy)
    }

    /// Opens a backup's account fields and copy with the master password and the secret key.
    /// Nothing is written. Used by `backup open` and by restore.
    pub fn open_backup(
        account: AccountFile,
        copy: LocalCopy,
        password: &str,
        secret_key: &str,
    ) -> Result<Session, String> {
        let sk = Code::parse(CodeKind::SecretKey, secret_key)
            .map_err(|_| "That is not a secret key (A1-…)".to_string())?;
        let salt = unb64(&account.salt).map_err(err)?;
        let k1 = crypto::kdf(password, &salt).map_err(err)?;
        let k2 = crypto::secret_key_part(&sk.bytes, &account.account_id);
        let auk = crypto::auk(&k1, &k2, &account.account_id);
        let json = open_sym(
            &auk,
            &account.keyset,
            &format!("keyset:{}", account.account_id),
        )
        .map_err(|_| "Wrong master password or secret key".to_string())?;
        let keyset = Keyset::from_json(&json).map_err(err)?;
        let mut s = Session {
            store: Store::at(std::path::Path::new("/nonexistent")),
            account,
            keyset,
            secret_key: sk.bytes.clone(),
            vault_keys: HashMap::new(),
            inbox_keys: HashMap::new(),
            copy,
            entries: vec![],
            vault_names: HashMap::new(),
            broken: vec![],
            read_only: true,
        };
        s.load_keys();
        s.open_items()?;
        Ok(s)
    }

    /// Makes this computer's account from a backup: a new device or a lost local copy.
    pub fn restore(
        store: Store,
        mut account: AccountFile,
        copy: LocalCopy,
        password: &str,
        secret_key: &str,
    ) -> Result<Session, String> {
        if store.has_account() {
            return Err("This computer already has a Secrets account".into());
        }
        let opened = Session::open_backup(account.clone(), copy.clone(), password, secret_key)?;
        let auk = seal_account(&mut account, &opened.keyset, password, &opened.secret_key)?;
        crate::backup::complete_account(&mut account, &opened.keyset);
        drop(opened);
        store.save_copy(&copy)?;
        store.save_account(&account)?;
        let _ = keystore::put(
            &account.account_id,
            &auk,
            &Code::parse(CodeKind::SecretKey, secret_key)
                .map_err(err)?
                .bytes,
        );
        Session::unlock_password(store, password)
    }

    /// A new item in the personal vault (or `vault_id`). Returns its id.
    pub fn add(&mut self, vault_id: Option<&str>, data: ItemData) -> Result<String, String> {
        let vault = match vault_id {
            Some(id) => self.copy.vaults.iter().find(|v| v.id == id),
            None => self.personal_vault(),
        }
        .ok_or("No vault")?
        .clone();
        if !self.can_edit(&vault.id) {
            return Err("You can read this vault, but not change it".into());
        }
        let key = self
            .vault_keys
            .get(&(vault.id.clone(), vault.key_version))
            .ok_or("No key for this vault")?;
        let id = new_id();
        let now = now_iso();
        let me = self.account.account_id.clone();
        let blob = seal_sym(
            key,
            data.to_json().as_bytes(),
            &item_context(&vault.id, &id, 1),
        )
        .map_err(err)?;
        let row = ItemRow {
            id: id.clone(),
            vault_id: vault.id.clone(),
            version: 1,
            key_version: vault.key_version,
            created_at: now.clone(),
            created_by: me.clone(),
            updated_at: now.clone(),
            updated_by: me,
            source: "user".into(),
            deleted_at: None,
            value_changed_at: now,
            blob,
        };
        let mut version = version_row(&row);
        version.value_changed = true;
        self.copy.versions.push(version);
        self.copy.items.push(row.clone());
        self.save()?;
        self.entries.push(Entry { row, data });
        Ok(id)
    }

    /// Writes `data` as the next version of an item.
    pub fn update(&mut self, id: &str, data: ItemData) -> Result<(), String> {
        let deleted = self.entry(id).and_then(|e| e.row.deleted_at.clone());
        self.write_version(id, data, "user", deleted, true)
    }

    /// Seals `data` as the next version. `check` refuses vaults this account may only read.
    pub(crate) fn write_version(
        &mut self,
        id: &str,
        data: ItemData,
        source: &str,
        deleted_at: Option<String>,
        check: bool,
    ) -> Result<(), String> {
        let i = self
            .copy
            .items
            .iter()
            .position(|r| r.id == id)
            .ok_or("No such item")?;
        let mut row = self.copy.items[i].clone();
        if check && !self.can_edit(&row.vault_id) {
            return Err("You can read this vault, but not change it".into());
        }
        let vault = self
            .copy
            .vaults
            .iter()
            .find(|v| v.id == row.vault_id)
            .ok_or("No vault")?;
        let key = self
            .vault_keys
            .get(&(vault.id.clone(), vault.key_version))
            .ok_or("No key for this vault")?;
        let changed = self.entry(id).is_none_or(|e| e.data.secrets_differ(&data));
        row.version += 1;
        row.key_version = vault.key_version;
        row.blob = seal_sym(
            key,
            data.to_json().as_bytes(),
            &item_context(&row.vault_id, id, row.version),
        )
        .map_err(err)?;
        row.updated_at = now_iso();
        row.updated_by = self.account.account_id.clone();
        row.source = source.into();
        row.deleted_at = deleted_at;
        if changed {
            row.value_changed_at = row.updated_at.clone();
        }
        let mut version = version_row(&row);
        version.value_changed = changed;
        self.copy.versions.push(version);
        self.copy.items[i] = row.clone();
        self.save()?;
        match self.entries.iter_mut().find(|e| e.row.id == id) {
            Some(e) => *e = Entry { row, data },
            None => self.entries.push(Entry { row, data }),
        }
        Ok(())
    }

    /// Moves to trash, or back out of it. Both are a new version, as on the server.
    pub fn set_trashed(&mut self, id: &str, trashed: bool) -> Result<(), String> {
        let e = self.entry(id).ok_or("No such item")?;
        let data = e.data.clone();
        let at = if trashed {
            Some(e.row.deleted_at.clone().unwrap_or_else(now_iso))
        } else {
            None
        };
        self.write_version(id, data, "user", at, true)
    }

    /// Deletes an item from trash and its history, on this computer.
    pub fn purge(&mut self, id: &str) -> Result<(), String> {
        if !self.copy.purged.iter().any(|p| p == id) {
            self.copy.purged.push(id.to_string());
        }
        self.copy.synced.remove(id);
        self.copy.items.retain(|r| r.id != id);
        self.copy.versions.retain(|v| v.item_id != id);
        self.entries.retain(|e| e.row.id != id);
        self.save()
    }

    /// Every version, newest first. A version that does not open comes back as an error.
    pub fn history(&self, id: &str) -> Vec<(VersionRow, Result<ItemData, String>)> {
        let Some(row) = self.copy.items.iter().find(|r| r.id == id) else {
            return vec![];
        };
        let mut out: Vec<(VersionRow, Result<ItemData, String>)> = self
            .copy
            .versions
            .iter()
            .filter(|v| v.item_id == id)
            .map(|v| {
                (
                    v.clone(),
                    self.open_blob(&row.vault_id, id, v.version, v.key_version, &v.blob),
                )
            })
            .collect();
        out.sort_by_key(|v| std::cmp::Reverse(v.0.version));
        out
    }

    /// Writes an old version again as the newest.
    pub fn restore_version(&mut self, id: &str, version: u32) -> Result<(), String> {
        let data = self
            .history(id)
            .into_iter()
            .find(|(v, _)| v.version == version)
            .ok_or("No such version")?
            .1?;
        self.update(id, data)
    }

    pub fn change_password(&mut self, current: &str, new: &str) -> Result<(), String> {
        check_password(new)?;
        open_with_password(&self.account, current)?;
        let mut a = self.account.clone();
        let auk = seal_account(&mut a, &self.keyset, new, &self.secret_key)?;
        self.store.save_account(&a)?;
        self.account = a;
        let _ = keystore::put(&self.account.account_id, &auk, &self.secret_key);
        Ok(())
    }

    /// A new recovery code. The old one stops working.
    pub fn new_recovery_code(&mut self) -> Result<Code, String> {
        let code = Code::new(CodeKind::Recovery).map_err(err)?;
        let mut a = self.account.clone();
        seal_recovery(&mut a, &self.keyset, &code)?;
        self.store.save_account(&a)?;
        self.account = a;
        Ok(code)
    }

    /// Locks now and forgets the keyring unlock, so the next unlock needs the master password.
    pub fn forget_quick(&self) {
        keystore::forget(&self.account.account_id);
    }
}

pub(crate) fn version_row(row: &ItemRow) -> VersionRow {
    VersionRow {
        item_id: row.id.clone(),
        version: row.version,
        key_version: row.key_version,
        blob: row.blob.clone(),
        updated_at: row.updated_at.clone(),
        updated_by: row.updated_by.clone(),
        source: row.source.clone(),
        deleted: row.deleted_at.is_some(),
        value_changed: false,
    }
}

/// A vault with key version 1, a grant for the account and an inbox key for agent writes.
pub(crate) fn new_vault(
    copy: &mut LocalCopy,
    account_id: &str,
    me: &Recipient,
    kind: &str,
    name: &str,
) -> Result<String, String> {
    let id = new_id();
    let key = crypto::random_key().map_err(err)?;
    let inbox_private = crypto::random_key().map_err(err)?;
    copy.vaults.push(VaultRow {
        id: id.clone(),
        kind: kind.into(),
        name: name.into(),
        key_version: 1,
        inbox_public: b64(&crypto::x25519_public(&inbox_private)),
        inbox_private: seal_sym(&key, &inbox_private[..], &format!("vault-inbox:{id}:1"))
            .map_err(err)?,
        history: vec![],
    });
    copy.grants.push(GrantRow {
        vault_id: id.clone(),
        user_id: account_id.into(),
        key_version: 1,
        role: "edit".into(),
        grant: seal_to(me, &key[..], &format!("vault-key:{id}:1")).map_err(err)?,
    });
    Ok(id)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::model::{Field, Kind};

    pub fn temp_store(name: &str) -> Store {
        let dir =
            std::env::temp_dir().join(format!("soroi-secrets-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // SAFETY: tests that use the keyring set this once; no other thread reads it meanwhile.
        unsafe { std::env::set_var("SOROI_SECRETS_NO_KEYRING", "1") };
        Store::at(&dir)
    }

    pub fn login(name: &str, url: &str, user: &str, pw: &str) -> ItemData {
        let mut d = ItemData::new(Kind::Login);
        d.name = name.into();
        d.urls = vec![url.into()];
        d.username = user.into();
        d.fields = vec![Field::new("password", "Password", "secret", pw)];
        d
    }

    #[test]
    fn create_unlock_edit_history_trash() {
        let store = temp_store("flow");
        let (mut s, kit) = Session::create(store.clone(), "correct horse battery", None).unwrap();
        let id = s
            .add(None, login("GitHub", "https://github.com", "kaarel", "pw1"))
            .unwrap();
        let mut d = s.entry(&id).unwrap().data.clone();
        d.fields[0].value = "pw2".into();
        s.update(&id, d).unwrap();
        s.set_trashed(&id, true).unwrap();
        drop(s);

        assert!(Session::unlock_password(store.clone(), "wrong password!").is_err());
        let mut s = Session::unlock_password(store.clone(), "correct horse battery").unwrap();
        let e = s.entry(&id).unwrap();
        assert_eq!(e.data.password(), Some("pw2"));
        assert!(e.row.deleted_at.is_some());
        let h = s.history(&id);
        assert_eq!(h.len(), 3, "trash is a version too");
        assert!(h[0].0.deleted);
        assert_eq!(h[2].1.as_ref().unwrap().password(), Some("pw1"));
        s.restore_version(&id, 1).unwrap();
        assert_eq!(s.entry(&id).unwrap().data.password(), Some("pw1"));
        assert_eq!(s.entry(&id).unwrap().row.version, 4);
        drop(s);

        let s = Session::recover(
            store.clone(),
            &kit.secret_key.text(),
            &kit.recovery_code.text(),
            "a new master password",
        )
        .unwrap();
        assert_eq!(s.entries.len(), 1);
        drop(s);
        assert!(Session::unlock_password(store.clone(), "correct horse battery").is_err());
        let mut s = Session::unlock_password(store.clone(), "a new master password").unwrap();
        s.change_password("a new master password", "third password here")
            .unwrap();
        s.purge(&id).unwrap();
        assert!(s.entries.is_empty());
        let _ = std::fs::remove_dir_all(&store.dir);
    }

    #[test]
    fn agent_write_is_resealed() {
        let store = temp_store("agent");
        let (s, _) = Session::create(store.clone(), "correct horse battery", None).unwrap();
        let v = s.personal_vault().unwrap().clone();
        let mut copy = s.copy.clone();
        let vault_key = &s.vault_keys[&(v.id.clone(), 1)];
        let inbox = Recipient {
            public: unb64(&v.inbox_public).unwrap().try_into().unwrap(),
            kem: Some(crypto::kem_public(&crypto::inbox_kem_seed(
                vault_key, &v.id, 1,
            ))),
        };
        drop(s);
        let id = new_id();
        let data = login("AWS", "https://aws.amazon.com", "root", "agent-made");
        let blob = seal_to(
            &inbox,
            data.to_json().as_bytes(),
            &item_context(&v.id, &id, 1),
        )
        .unwrap();
        let now = now_iso();
        copy.items.push(ItemRow {
            id: id.clone(),
            vault_id: v.id.clone(),
            version: 1,
            key_version: 1,
            created_at: now.clone(),
            created_by: "agent".into(),
            updated_at: now.clone(),
            updated_by: "agent".into(),
            source: "agent:s1".into(),
            deleted_at: None,
            value_changed_at: now,
            blob,
        });
        store.save_copy(&copy).unwrap();
        let s = Session::unlock_password(store.clone(), "correct horse battery").unwrap();
        let e = s.entry(&id).unwrap();
        assert_eq!(e.data.password(), Some("agent-made"));
        assert!(e.row.blob.starts_with("x1."));
        assert_eq!(e.row.version, 2);
        assert_eq!(e.row.source, "agent:s1");
        let _ = std::fs::remove_dir_all(&store.dir);
    }
}
