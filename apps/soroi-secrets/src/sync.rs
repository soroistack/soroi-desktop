//! Two-way sync with Soroi Secrets (`e2e.sync.*`). The server stores only what this app sealed.
//!
//! The steps are split so the app can run each network call on a worker thread and do the
//! crypto on its own thread: `cursors` → pull → `apply_pull` → `plan_push` → push → `apply_push`.
//! `Session::sync` chains them for tests and for one-shot use.

use std::collections::{BTreeMap, HashSet};

use serde_json::{Map, Value};
use soroi_secrets_crypto::{
    self as crypto, Code, CodeKind, Recipient, b64, open_sym, seal_sym, seal_to, unb64,
};

use crate::api::{
    ApiError, Grant, NewVault, PulledItem, PulledVault, PushItem, Pushed, Remote, Rotate,
    RotateItem, ServerAccount, UpgradeKey,
};
use crate::model::{GrantRow, ItemData, ItemRow, KeyHistoryRow, VaultRow, item_context};
use crate::store::{AccountFile, LocalCopy, Member, RemoteVault, Store};
use crate::vault::{Session, version_row};

pub struct Previous {
    pub account_id: String,
    pub items: Vec<ItemData>,
}

fn sent_marker(a: &AccountFile) -> String {
    format!("{}|{}", a.keyset, a.recovery_keyset)
}

#[derive(Debug, Default, PartialEq)]
pub struct Report {
    pub pulled: usize,
    pub pushed: usize,
    pub conflicts: usize,
    /// Problems to show: a rejected item, a changed key of a person, a vault that did not rotate.
    pub notes: Vec<String>,
}

/// What a vault needs from a person who holds its key.
#[derive(Debug, PartialEq)]
pub enum Upkeep {
    /// Seal the current key for people who got access.
    Grant {
        vault_id: String,
        key_version: u32,
        grants: Vec<Grant>,
    },
    /// This account's own copy of a vault key, from before ML-KEM.
    Upgrade(UpgradeKey),
    /// A revoke happened: fetch these people's keys, then `plan_rotate`.
    Rotate {
        vault_id: String,
        member_ids: Vec<String>,
    },
}

fn inbox_kem_public(vault_key: &crypto::Key, vault_id: &str, key_version: u32) -> String {
    let seed = crypto::inbox_kem_seed(vault_key, vault_id, key_version);
    b64(&crypto::kem_public(&seed))
}

fn arr32(text: &str) -> Option<[u8; 32]> {
    unb64(text).ok()?.as_slice().try_into().ok()
}

/// Checks the key signatures and the pinned `sigPublic`. An error means: do not trust this key.
fn trusted(pins: &mut BTreeMap<String, String>, m: &Member) -> Result<Recipient, String> {
    let (Some(enc), Some(sig)) = (arr32(&m.enc_public), arr32(&m.sig_public)) else {
        return Err(format!("The keys of {} are damaged", m.user_id));
    };
    let signed = |message: String, signature: &str| {
        let signature = unb64(signature).unwrap_or_default();
        crypto::verify(&sig, message.as_bytes(), &signature)
    };
    let kem = match (&m.kem_public, &m.kem_sig) {
        (Some(public), Some(kem_sig)) => {
            let public = unb64(public).unwrap_or_default();
            let message = crypto::kem_bundle_message(&m.user_id, &enc, &public);
            Some((public, signed(message, kem_sig)))
        }
        _ => None,
    };
    let message = crypto::key_bundle_message(&m.user_id, &enc);
    if !signed(message, &m.key_bundle_sig) || kem.as_ref().is_some_and(|(_, ok)| !ok) {
        return Err(format!(
            "The keys of {} are not signed by them. Not shared.",
            m.user_id
        ));
    }
    let recipient = Recipient {
        public: enc,
        kem: kem.map(|(public, _)| public),
    };
    match pins.get(&m.user_id) {
        Some(pinned) if *pinned != m.sig_public => Err(format!(
            "The signing key of {} changed since this computer first saw it. Not shared. Check their fingerprint on the web.",
            m.user_id
        )),
        Some(_) => Ok(recipient),
        None => {
            pins.insert(m.user_id.clone(), m.sig_public.clone());
            Ok(recipient)
        }
    }
}

fn as_object(d: &ItemData) -> Map<String, Value> {
    match serde_json::to_value(d) {
        Ok(Value::Object(m)) => m,
        _ => Map::new(),
    }
}

/// Lists merged per entry, by the entry's id key.
const LISTS: [(&str, &str); 2] = [("fields", "id"), ("passkeys", "credentialId")];

/// Merges an item changed here (`mine`) and on the server (`theirs`) since `base`, per field. A
/// field changed on one side takes that side. Changed on both, the newer write wins.
pub fn merge(
    base: Option<&ItemData>,
    mine: &ItemData,
    theirs: &ItemData,
    mine_newer: bool,
) -> ItemData {
    let b = base.map(as_object).unwrap_or_default();
    let (m, t) = (as_object(mine), as_object(theirs));
    let pick =
        |key: &str, mv: Option<&Value>, tv: Option<&Value>, bv: Option<&Value>| -> Option<Value> {
            let mine_changed = mv != bv;
            let theirs_changed = tv != bv;
            let _ = key;
            if mine_changed && (!theirs_changed || mine_newer) {
                mv.cloned()
            } else {
                tv.cloned()
            }
        };
    let mut out = Map::new();
    let keys: Vec<String> = t.keys().chain(m.keys()).cloned().collect::<Vec<_>>();
    let mut seen = HashSet::new();
    for k in keys {
        if !seen.insert(k.clone()) || LISTS.iter().any(|(list, _)| *list == k) {
            continue;
        }
        if let Some(v) = pick(&k, m.get(&k), t.get(&k), b.get(&k)) {
            out.insert(k, v);
        }
    }
    for (list, id_key) in LISTS {
        let entries = |o: &Map<String, Value>| -> Vec<Value> {
            o.get(list)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        };
        let by_id = |entries: &[Value], id: &str| entries.iter().find(|f| f[id_key] == id).cloned();
        let (be, me, te) = (entries(&b), entries(&m), entries(&t));
        let mut ids: Vec<String> = vec![];
        for f in te.iter().chain(me.iter()) {
            if let Some(id) = f[id_key].as_str()
                && !ids.iter().any(|i| i == id)
            {
                ids.push(id.to_string());
            }
        }
        let merged: Vec<Value> = ids
            .iter()
            .filter_map(|id| {
                pick(
                    id,
                    by_id(&me, id).as_ref(),
                    by_id(&te, id).as_ref(),
                    by_id(&be, id).as_ref(),
                )
            })
            .collect();
        if list == "fields" || !merged.is_empty() {
            out.insert(list.into(), Value::Array(merged));
        }
    }
    serde_json::from_value(Value::Object(out)).unwrap_or_else(|_| mine.clone())
}

fn row_of(vault_id: &str, it: &PulledItem) -> ItemRow {
    ItemRow {
        id: it.id.clone(),
        vault_id: vault_id.to_string(),
        version: it.version,
        key_version: it.key_version,
        created_at: it.created_at.clone(),
        created_by: it.created_by.clone(),
        updated_at: it.updated_at.clone(),
        updated_by: it.updated_by.clone(),
        source: it.source.clone(),
        deleted_at: it.deleted_at.clone(),
        value_changed_at: it.value_changed_at.clone(),
        blob: it.blob.clone(),
    }
}

impl Session {
    pub fn cursors(&self) -> BTreeMap<String, u64> {
        self.copy
            .remote
            .iter()
            .map(|(id, r)| (id.clone(), r.cursor))
            .collect()
    }

    /// How many items have local versions that wait for a push.
    pub fn unsynced_count(&self) -> usize {
        self.copy
            .items
            .iter()
            .filter(|r| {
                self.copy.remote.contains_key(&r.vault_id)
                    && self.can_edit(&r.vault_id)
                    && self.unsynced(r)
            })
            .count()
    }

    #[cfg(test)]
    pub fn has_unsynced(&self) -> bool {
        self.unsynced_count() > 0
    }

    /// Takes one pull. Rebases local edits on server changes and keeps the result as new local versions.
    pub fn apply_pull(
        &mut self,
        vaults: Vec<PulledVault>,
        report: &mut Report,
    ) -> Result<(), String> {
        let me = self.account.account_id.clone();
        self.copy.waiting = vaults
            .iter()
            .filter(|v| v.key_version.is_none())
            .map(|v| v.name.clone())
            .collect();
        let live: HashSet<&str> = vaults
            .iter()
            .filter(|v| v.key_version.is_some())
            .map(|v| v.id.as_str())
            .collect();
        let lost: Vec<String> = self
            .copy
            .remote
            .keys()
            .filter(|id| !live.contains(id.as_str()))
            .cloned()
            .collect();
        for id in lost {
            self.drop_vault(&id);
            report.notes.push(
                "You no longer have access to a vault. Its copy on this computer is gone.".into(),
            );
        }
        let mut incoming = vec![];
        for pv in vaults {
            let Some(kv) = pv.key_version else { continue };
            let current = pv.keys.iter().find(|k| k.key_version == kv);
            let row = VaultRow {
                id: pv.id.clone(),
                kind: pv.kind.clone(),
                name: if pv.kind == "personal" {
                    "Personal".into()
                } else {
                    pv.name.clone()
                },
                key_version: kv,
                inbox_public: current.map(|k| k.inbox_public.clone()).unwrap_or_default(),
                inbox_private: current.map(|k| k.inbox_private.clone()).unwrap_or_default(),
                history: pv
                    .keys
                    .iter()
                    .filter_map(|k| {
                        Some(KeyHistoryRow {
                            key_version: k.key_version.checked_sub(1)?,
                            key: k.previous_key.clone()?,
                        })
                    })
                    .collect(),
            };
            match self.copy.vaults.iter_mut().find(|v| v.id == pv.id) {
                Some(v) => *v = row,
                None => self.copy.vaults.push(row),
            }
            self.copy
                .grants
                .retain(|g| !(g.vault_id == pv.id && g.user_id == me));
            for k in &pv.keys {
                if let Some(grant) = &k.my_grant {
                    self.copy.grants.push(GrantRow {
                        vault_id: pv.id.clone(),
                        user_id: me.clone(),
                        key_version: k.key_version,
                        role: if pv.can_edit {
                            "edit".into()
                        } else {
                            "read".into()
                        },
                        grant: grant.clone(),
                    });
                }
            }
            self.copy.remote.insert(
                pv.id.clone(),
                RemoteVault {
                    cursor: pv.cursor,
                    can_edit: pv.can_edit,
                    rotate_due: pv.rotate_due,
                    member_ids: pv.member_ids.clone(),
                    pending_members: pv.pending_members.clone(),
                },
            );
            incoming.extend(pv.items.into_iter().map(|it| (pv.id.clone(), it)));
        }
        self.load_keys();
        let mut rebased = vec![];
        for (vault_id, it) in incoming {
            if self.copy.purged.contains(&it.id) {
                continue;
            }
            report.pulled += 1;
            if let Some(r) = self.take_server_item(&vault_id, &it) {
                rebased.push(r);
            }
        }
        self.open_items()?;
        for (id, data, deleted) in rebased {
            report.conflicts += 1;
            self.write_version(&id, data, "user", deleted, false)?;
        }
        self.save()
    }

    fn drop_vault(&mut self, id: &str) {
        let items: HashSet<String> = self
            .copy
            .items
            .iter()
            .filter(|r| r.vault_id == id)
            .map(|r| r.id.clone())
            .collect();
        self.copy.items.retain(|r| r.vault_id != id);
        self.copy.versions.retain(|v| !items.contains(&v.item_id));
        self.copy.synced.retain(|i, _| !items.contains(i));
        self.copy.vaults.retain(|v| v.id != id);
        self.copy.grants.retain(|g| g.vault_id != id);
        self.copy.remote.remove(id);
    }

    /// Stores a server version. Returns the merged item when this computer had edits on top of an older one.
    fn take_server_item(
        &mut self,
        vault_id: &str,
        it: &PulledItem,
    ) -> Option<(String, ItemData, Option<String>)> {
        let synced = self.copy.synced.get(&it.id).copied().unwrap_or(0);
        if it.version <= synced && self.copy.items.iter().any(|r| r.id == it.id) {
            return None;
        }
        let row = row_of(vault_id, it);
        let mut version = version_row(&row);
        version.value_changed = it.value_changed_at == it.updated_at;
        let local = self.copy.items.iter().position(|r| r.id == it.id);
        let mut out = None;
        if let Some(i) = local {
            let mine = self.copy.items[i].clone();
            if mine.version > synced {
                let open = |s: &Session, v: u32| {
                    s.copy
                        .versions
                        .iter()
                        .find(|x| x.item_id == it.id && x.version == v)
                        .and_then(|x| {
                            s.open_blob(&mine.vault_id, &it.id, x.version, x.key_version, &x.blob)
                                .ok()
                        })
                };
                let base = (synced > 0).then(|| open(self, synced)).flatten();
                let base_deleted = self
                    .copy
                    .versions
                    .iter()
                    .find(|x| x.item_id == it.id && x.version == synced)
                    .map(|x| x.deleted);
                let mine_data = self
                    .open_blob(
                        &mine.vault_id,
                        &mine.id,
                        mine.version,
                        mine.key_version,
                        &mine.blob,
                    )
                    .ok();
                let theirs = self
                    .open_blob(vault_id, &it.id, it.version, it.key_version, &it.blob)
                    .ok();
                if let (Some(m), Some(t)) = (mine_data, theirs) {
                    let mine_newer = mine.updated_at >= it.updated_at;
                    let merged = merge(base.as_ref(), &m, &t, mine_newer);
                    let deleted = if base_deleted.is_some_and(|d| d != mine.deleted_at.is_some()) {
                        mine.deleted_at.clone()
                    } else {
                        it.deleted_at.clone()
                    };
                    if merged != t || deleted.is_some() != it.deleted_at.is_some() {
                        out = Some((it.id.clone(), merged, deleted));
                    }
                }
                self.copy
                    .versions
                    .retain(|x| !(x.item_id == it.id && x.version > synced));
            }
            self.copy.items[i] = row;
        } else {
            self.copy.items.push(row);
        }
        self.copy
            .versions
            .retain(|x| !(x.item_id == it.id && x.version == it.version));
        self.copy.versions.push(version);
        self.copy.synced.insert(it.id.clone(), it.version);
        out
    }

    /// The next local version of each item that waits, sealed with the vault's current key.
    pub fn plan_push(&mut self, only: Option<&str>) -> Vec<PushItem> {
        let mut out = vec![];
        let ids: Vec<String> = self
            .copy
            .items
            .iter()
            .filter(|r| only.is_none_or(|o| o == r.id))
            .filter(|r| {
                self.copy.remote.contains_key(&r.vault_id)
                    && self.can_edit(&r.vault_id)
                    && self.unsynced(r)
            })
            .map(|r| r.id.clone())
            .collect();
        for id in ids {
            let Some(row) = self.copy.items.iter().find(|r| r.id == id).cloned() else {
                continue;
            };
            let next = self.copy.synced.get(&id).copied().unwrap_or(0) + 1;
            let Some(vault) = self
                .copy
                .vaults
                .iter()
                .find(|v| v.id == row.vault_id)
                .cloned()
            else {
                continue;
            };
            let Some(vi) = self
                .copy
                .versions
                .iter()
                .position(|x| x.item_id == id && x.version == next)
            else {
                continue;
            };
            let mut v = self.copy.versions[vi].clone();
            if crypto::is_sealed(&v.blob) {
                continue;
            }
            if v.key_version != vault.key_version {
                // The vault got a new key since this version was sealed. Seal it again.
                let ctx = item_context(&row.vault_id, &id, v.version);
                let (Some(old), Some(new)) = (
                    self.vault_keys.get(&(vault.id.clone(), v.key_version)),
                    self.vault_keys.get(&(vault.id.clone(), vault.key_version)),
                ) else {
                    continue;
                };
                let Ok(plain) = open_sym(old, &v.blob, &ctx) else {
                    continue;
                };
                let Ok(blob) = seal_sym(new, &plain, &ctx) else {
                    continue;
                };
                v.blob = blob;
                v.key_version = vault.key_version;
                self.copy.versions[vi] = v.clone();
                if row.version == v.version
                    && let Some(r) = self.copy.items.iter_mut().find(|r| r.id == id)
                {
                    r.blob = v.blob.clone();
                    r.key_version = v.key_version;
                }
            }
            out.push(PushItem {
                id: id.clone(),
                vault_id: row.vault_id.clone(),
                base_version: next - 1,
                key_version: v.key_version,
                blob: v.blob.clone(),
                value_changed: v.value_changed,
                deleted: v.deleted,
            });
        }
        out
    }

    /// Records what the server took. Returns how many conflicted.
    pub fn apply_push(
        &mut self,
        results: &[(String, Pushed)],
        report: &mut Report,
    ) -> Result<usize, String> {
        let mut conflicts = 0;
        for (id, r) in results {
            match r {
                Pushed::Accepted(v) => {
                    self.copy.synced.insert(id.clone(), *v);
                    report.pushed += 1;
                }
                Pushed::Conflict(_) => conflicts += 1,
                Pushed::Rejected(reason) => {
                    let name = self
                        .entry(id)
                        .map_or("An item".to_string(), |e| format!("\"{}\"", e.data.name));
                    report.notes.push(format!("{name} did not sync: {reason}"));
                }
            }
        }
        self.save()?;
        Ok(conflicts)
    }

    /// This account's vault keys that are still sealed without ML-KEM.
    fn plan_upgrades(&self) -> Vec<Upkeep> {
        let me = self.me();
        if me.kem.is_none() {
            return vec![];
        }
        self.copy
            .grants
            .iter()
            .filter(|g| g.user_id == self.account.account_id && !crypto::is_hybrid(&g.grant))
            .filter(|g| self.copy.remote.contains_key(&g.vault_id))
            .filter_map(|g| {
                let key = self.vault_keys.get(&(g.vault_id.clone(), g.key_version))?;
                let context = format!("vault-key:{}:{}", g.vault_id, g.key_version);
                Some(Upkeep::Upgrade(UpgradeKey {
                    vault_id: g.vault_id.clone(),
                    key_version: g.key_version,
                    my_grant: seal_to(&me, &key[..], &context).ok()?,
                    inbox_kem_public: inbox_kem_public(key, &g.vault_id, g.key_version),
                }))
            })
            .collect()
    }

    /// Key work that vaults need from this account, as far as it can be done without the network.
    pub fn plan_upkeep(&mut self, report: &mut Report) -> Vec<Upkeep> {
        let mut out = self.plan_upgrades();
        let remote: Vec<(String, RemoteVault)> = self
            .copy
            .remote
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        for (vault_id, r) in remote {
            let Some(vault) = self.copy.vaults.iter().find(|v| v.id == vault_id).cloned() else {
                continue;
            };
            let Some(key) = self
                .vault_keys
                .get(&(vault_id.clone(), vault.key_version))
                .cloned()
            else {
                continue;
            };
            if r.rotate_due {
                if r.can_edit {
                    out.push(Upkeep::Rotate {
                        vault_id: vault_id.clone(),
                        member_ids: r.member_ids.clone(),
                    });
                }
                continue;
            }
            let mut grants = vec![];
            for m in &r.pending_members {
                match trusted(&mut self.copy.pins, m) {
                    Ok(to) => {
                        let ctx = format!("vault-key:{}:{}", vault_id, vault.key_version);
                        if let Ok(sealed) = seal_to(&to, &key[..], &ctx) {
                            grants.push(Grant {
                                user_id: m.user_id.clone(),
                                sealed,
                            });
                        }
                    }
                    Err(e) => report.notes.push(e),
                }
            }
            if !grants.is_empty() {
                out.push(Upkeep::Grant {
                    vault_id,
                    key_version: vault.key_version,
                    grants,
                });
            }
        }
        out
    }

    /// A new vault key after a revoke: sealed for this account and every remaining member, with
    /// every item of the vault (trash too) sealed again on top of its server version.
    pub fn plan_rotate(
        &mut self,
        vault_id: &str,
        members: &[Member],
        report: &mut Report,
    ) -> Result<Rotate, String> {
        let vault = self
            .copy
            .vaults
            .iter()
            .find(|v| v.id == vault_id)
            .cloned()
            .ok_or("No vault")?;
        let old = self
            .vault_keys
            .get(&(vault.id.clone(), vault.key_version))
            .cloned()
            .ok_or("No key for this vault")?;
        let key_version = vault.key_version + 1;
        let new_key = crypto::random_key().map_err(|e| e.to_string())?;
        let inbox_private = crypto::random_key().map_err(|e| e.to_string())?;
        let me = self.account.account_id.clone();
        let seal_for = |to: &Recipient| {
            seal_to(
                to,
                &new_key[..],
                &format!("vault-key:{vault_id}:{key_version}"),
            )
        };
        let mut grants = vec![Grant {
            user_id: me.clone(),
            sealed: seal_for(&self.me()).map_err(|e| e.to_string())?,
        }];
        let wanted: HashSet<&String> = self
            .copy
            .remote
            .get(vault_id)
            .map(|r| r.member_ids.iter().collect())
            .unwrap_or_default();
        for m in members
            .iter()
            .filter(|m| m.user_id != me && wanted.contains(&m.user_id))
        {
            match trusted(&mut self.copy.pins, m) {
                Ok(to) => grants.push(Grant {
                    user_id: m.user_id.clone(),
                    sealed: seal_for(&to).map_err(|e| e.to_string())?,
                }),
                Err(e) => report.notes.push(e),
            }
        }
        let mut items = vec![];
        for row in self.copy.items.iter().filter(|r| r.vault_id == vault_id) {
            let base = self.copy.synced.get(&row.id).copied().unwrap_or(0);
            if base == 0 {
                continue;
            }
            let v = self
                .copy
                .versions
                .iter()
                .find(|x| x.item_id == row.id && x.version == base)
                .ok_or("Some items are missing here. Sync again before a key change.")?;
            let data = self
                .open_blob(vault_id, &row.id, v.version, v.key_version, &v.blob)
                .map_err(|_| {
                    "Some items do not open. Sync again before a key change.".to_string()
                })?;
            let blob = seal_sym(
                &new_key,
                data.to_json().as_bytes(),
                &item_context(vault_id, &row.id, base + 1),
            )
            .map_err(|e| e.to_string())?;
            items.push(RotateItem {
                id: row.id.clone(),
                base_version: base,
                blob,
            });
        }
        Ok(Rotate {
            vault_id: vault_id.to_string(),
            key_version,
            inbox_public: b64(&crypto::x25519_public(&inbox_private)),
            inbox_kem_public: inbox_kem_public(&new_key, vault_id, key_version),
            inbox_private: seal_sym(
                &new_key,
                &inbox_private[..],
                &format!("vault-inbox:{vault_id}:{key_version}"),
            )
            .map_err(|e| e.to_string())?,
            previous_key: seal_sym(
                &new_key,
                &old[..],
                &format!("vault-key-history:{vault_id}:{}", vault.key_version),
            )
            .map_err(|e| e.to_string())?,
            grants,
            items,
        })
    }

    /// One full sync with a blocking remote: pull, vault upkeep, then push until nothing waits.
    pub fn sync(&mut self, r: &dyn Remote) -> Result<Report, ApiError> {
        let mut report = Report::default();
        let server = |e: String| ApiError::Server(e);
        if let Some((kem_public, kem_sig)) = self.kem_due() {
            self.kem_answer(r.add_kem(&kem_public, &kem_sig))?;
        }
        for _ in 0..4 {
            let vaults = r.pull(&self.cursors())?;
            self.apply_pull(vaults, &mut report).map_err(server)?;
            let mut rotated = false;
            for job in self.plan_upkeep(&mut report) {
                match job {
                    Upkeep::Grant {
                        vault_id,
                        key_version,
                        grants,
                    } => {
                        r.grant_keys(&vault_id, key_version, &grants)?;
                    }
                    Upkeep::Upgrade(u) => r.upgrade_key(&u)?,
                    Upkeep::Rotate {
                        vault_id,
                        member_ids,
                    } => {
                        let members = r.people_keys(&member_ids)?;
                        match self.plan_rotate(&vault_id, &members, &mut report) {
                            Ok(plan) => {
                                r.rotate(&plan)?;
                                rotated = true;
                            }
                            Err(e) => report.notes.push(e),
                        }
                    }
                }
            }
            if rotated {
                continue;
            }
            let mut conflicts = 0;
            loop {
                let batch = self.plan_push(None);
                if batch.is_empty() {
                    break;
                }
                let mut progress = false;
                for chunk in batch.chunks(500) {
                    let results = r.push(chunk, None)?;
                    progress |= results
                        .iter()
                        .any(|(_, p)| matches!(p, Pushed::Accepted(_)));
                    conflicts += self.apply_push(&results, &mut report).map_err(server)?;
                }
                if !progress {
                    break;
                }
            }
            if conflicts == 0 {
                break;
            }
        }
        Ok(report)
    }

    /// The account as the server stores it.
    pub fn server_account(&self) -> ServerAccount {
        let a = &self.account;
        let (kem_public, kem_sig) = self.kem_keys();
        ServerAccount {
            kem_public: Some(kem_public),
            kem_sig: Some(kem_sig),
            account_id: a.account_id.clone(),
            salt: a.salt.clone(),
            enc_public: a.enc_public.clone(),
            sig_public: a.sig_public.clone(),
            key_bundle_sig: a.key_bundle_sig.clone(),
            keyset: a.keyset.clone(),
            recovery_keyset: a.recovery_keyset.clone(),
        }
    }

    /// The account's ML-KEM key and its signature, as other people see them.
    fn kem_keys(&self) -> (String, String) {
        let public = crypto::kem_public(&self.keyset.kem_seed());
        let id = &self.account.account_id;
        let message = crypto::kem_bundle_message(id, &self.keyset.enc_public(), &public);
        let sig = crypto::sign(&self.keyset.sig_private, message.as_bytes());
        (b64(&public), b64(&sig))
    }

    /// The ML-KEM key of an account from before it, for `e2e.account.addKem`.
    pub fn kem_due(&self) -> Option<(String, String)> {
        (!self.account.local && !self.copy.kem_sent).then(|| self.kem_keys())
    }

    /// Takes the answer of `addKem`. A self-hosted server from before ML-KEM refuses the call,
    /// and sync goes on without it.
    pub fn kem_answer(&mut self, answer: Result<bool, ApiError>) -> Result<(), ApiError> {
        match answer {
            Ok(true) => {
                self.copy.kem_sent = true;
                self.save().map_err(ApiError::Server)
            }
            Ok(false) | Err(ApiError::Server(_)) => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// Moves a local-only account to the Soroi user id. The id is part of the account unlock key
    /// and of the recovery key, so the keyset is sealed again and the recovery code is new.
    fn rekey(&mut self, password: &str, user_id: &str) -> Result<Code, String> {
        let old_id = self.account.account_id.clone();
        crate::vault::open_with_password(&self.account, password)?;
        let mut a = self.account.clone();
        a.account_id = user_id.to_string();
        let enc = arr32(&a.enc_public).ok_or("Damaged account keys")?;
        a.key_bundle_sig = b64(&crypto::sign(
            &self.keyset.sig_private,
            crypto::key_bundle_message(user_id, &enc).as_bytes(),
        ));
        let auk = crate::vault::seal_account(&mut a, &self.keyset, password, &self.secret_key)?;
        let code = Code::new(CodeKind::Recovery).map_err(|e| e.to_string())?;
        crate::vault::seal_recovery(&mut a, &self.keyset, &code)?;
        for g in self.copy.grants.iter_mut().filter(|g| g.user_id == old_id) {
            g.user_id = user_id.to_string();
        }
        for r in self.copy.items.iter_mut() {
            if r.created_by == old_id {
                r.created_by = user_id.to_string();
            }
            if r.updated_by == old_id {
                r.updated_by = user_id.to_string();
            }
        }
        for v in self
            .copy
            .versions
            .iter_mut()
            .filter(|v| v.updated_by == old_id)
        {
            v.updated_by = user_id.to_string();
        }
        self.store.save_copy(&self.copy)?;
        self.store.save_account(&a)?;
        crate::keystore::forget(&old_id);
        let _ = crate::keystore::put(user_id, &auk, &self.secret_key);
        self.account = a;
        self.load_keys();
        self.open_items()?;
        Ok(code)
    }

    #[cfg(test)]
    /// First connect of this computer's account: the server has no account for this person yet.
    /// Uploads the account and the personal vault; the next sync pushes every item with its history.
    /// Returns a new recovery code when the account moved to the Soroi user id.
    pub fn upload_account(
        &mut self,
        r: &dyn Remote,
        user_id: &str,
        password: &str,
    ) -> Result<Option<Code>, String> {
        let code = self.move_to_user(user_id, password)?;
        self.upload(r)?;
        Ok(code)
    }

    /// Gives the account the Soroi user id. Returns the new recovery code if the id changed.
    pub fn move_to_user(&mut self, user_id: &str, password: &str) -> Result<Option<Code>, String> {
        if self.account.account_id == user_id {
            return Ok(None);
        }
        self.rekey(password, user_id).map(Some)
    }

    /// Uploads the account and the vaults that are only here. The next sync pushes the items.
    pub fn upload(&mut self, r: &dyn Remote) -> Result<(), String> {
        r.account_create(&self.server_account())
            .map_err(|e| e.to_string())?;
        self.copy.sent_keyset = sent_marker(&self.account);
        self.copy.kem_sent = true;
        if self.account.local {
            self.account.local = false;
            self.store.save_account(&self.account)?;
        }
        self.publish_local_vaults(r)
    }

    /// Creates on the server every vault that exists only here (the personal vault).
    fn publish_local_vaults(&mut self, r: &dyn Remote) -> Result<(), String> {
        let vaults = self.unpublished()?;
        for v in &vaults {
            r.vault_create(v).map_err(|e| e.to_string())?;
        }
        self.published(&vaults.iter().map(|v| v.id.clone()).collect::<Vec<_>>())
    }

    /// The vaults that exist only here, ready for `e2e.vaults.create`.
    pub fn unpublished(&self) -> Result<Vec<NewVault>, String> {
        let me = &self.account.account_id;
        self.copy
            .vaults
            .iter()
            .filter(|v| !self.copy.remote.contains_key(&v.id))
            .map(|v| {
                let grant = self
                    .copy
                    .grants
                    .iter()
                    .find(|g| {
                        g.vault_id == v.id && g.user_id == *me && g.key_version == v.key_version
                    })
                    .ok_or("No key grant for a local vault")?;
                let key = self
                    .vault_keys
                    .get(&(v.id.clone(), v.key_version))
                    .ok_or("No key for a local vault")?;
                Ok(NewVault {
                    id: v.id.clone(),
                    kind: v.kind.clone(),
                    name: if v.kind == "personal" {
                        "Personal".into()
                    } else {
                        v.name.clone()
                    },
                    inbox_public: v.inbox_public.clone(),
                    inbox_kem_public: inbox_kem_public(key, &v.id, v.key_version),
                    inbox_private: v.inbox_private.clone(),
                    my_grant: grant.grant.clone(),
                })
            })
            .collect()
    }

    pub fn published(&mut self, ids: &[String]) -> Result<(), String> {
        for id in ids {
            self.copy.remote.insert(
                id.clone(),
                RemoteVault {
                    cursor: 0,
                    can_edit: true,
                    ..Default::default()
                },
            );
        }
        self.save()
    }

    /// The items of a local-only account that move into a server account on [`Session::join`].
    /// Writes a backup of them first, so they stay readable without the server.
    pub fn previous(&self) -> Result<Previous, String> {
        crate::backup::write(
            self,
            &self
                .store
                .dir
                .join(format!("before-connect-{}.json", self.account.account_id)),
        )?;
        Ok(Previous {
            account_id: self.account.account_id.clone(),
            items: self
                .entries
                .iter()
                .filter(|e| e.row.deleted_at.is_none())
                .map(|e| e.data.clone())
                .collect(),
        })
    }

    /// The account keysets when they changed here since the server got them.
    pub fn keyset_due(&self) -> Option<(String, String)> {
        let a = &self.account;
        (!a.local && self.copy.sent_keyset != sent_marker(a))
            .then(|| (a.keyset.clone(), a.recovery_keyset.clone()))
    }

    pub fn keyset_sent(&mut self) -> Result<(), String> {
        self.copy.sent_keyset = sent_marker(&self.account);
        self.save()
    }

    /// Signs in to an account that exists on the server, on a new computer or in place of a
    /// local-only account. Items of `previous` (the local-only account) move into the personal vault.
    pub fn join(
        store: Store,
        r: &dyn Remote,
        server: ServerAccount,
        password: &str,
        secret_key: &str,
        previous: Option<Previous>,
    ) -> Result<Session, String> {
        let sk = Code::parse(CodeKind::SecretKey, secret_key)
            .map_err(|_| "That is not a secret key (A1-…)".to_string())?;
        let mut account = AccountFile {
            account_id: server.account_id.clone(),
            salt: server.salt.clone(),
            enc_public: server.enc_public.clone(),
            sig_public: server.sig_public.clone(),
            key_bundle_sig: server.key_bundle_sig.clone(),
            keyset: server.keyset.clone(),
            recovery_keyset: server.recovery_keyset.clone(),
            secret_key_box: String::new(),
            local: false,
            created_at: crate::model::now_iso(),
        };
        let keyset = crate::vault::open_keyset(&account, password, &sk.bytes)
            .map_err(|_| "Wrong master password or secret key".to_string())?;
        let auk = crate::vault::seal_account(&mut account, &keyset, password, &sk.bytes)?;
        // Builds the new copy aside. The files here change only once everything synced.
        let aside = Store::at(&store.dir.join("joining"));
        let _ = std::fs::remove_dir_all(&aside.dir);
        aside.save_account(&account)?;
        aside.save_copy(&LocalCopy {
            kem_sent: server.kem_public.is_some(),
            ..Default::default()
        })?;
        let mut s = Session::open_new(aside.clone(), account, keyset, sk.bytes.clone(), auk)?;
        s.sync(r).map_err(|e| e.to_string())?;
        if s.personal_vault().is_none_or(|v| v.kind != "personal") {
            let me = s.me();
            let id = &s.account.account_id;
            crate::vault::new_vault(&mut s.copy, id, &me, "personal", "Personal")?;
            s.load_keys();
            s.publish_local_vaults(r)?;
        }
        if let Some(prev) = previous {
            let personal = s.personal_vault().map(|v| v.id.clone());
            for data in prev.items {
                s.add(personal.as_deref(), data)?;
            }
            crate::keystore::forget(&prev.account_id);
        }
        s.sync(r).map_err(|e| e.to_string())?;
        s.copy.sent_keyset = sent_marker(&s.account);
        store.save_copy(&s.copy)?;
        store.save_account(&s.account)?;
        s.store = store;
        let _ = std::fs::remove_dir_all(&aside.dir);
        Ok(s)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::model::{Field, Kind};
    use crate::vault::tests::{login, temp_store};
    use soroi_secrets_crypto::Keyset;
    use std::cell::RefCell;

    /// An in-memory server with the rules of `push.ts` and `pull.ts`.
    #[derive(Default)]
    pub struct Fake {
        pub me: String,
        pub account: RefCell<Option<ServerAccount>>,
        pub vaults: RefCell<Vec<FakeVault>>,
        seq: RefCell<u64>,
        pub people: RefCell<Vec<Member>>,
        /// Another device whose app does not know `s2.` boxes.
        pub old_device: RefCell<bool>,
    }

    #[derive(Clone, Default)]
    pub struct FakeVault {
        pub id: String,
        pub kind: String,
        pub name: String,
        pub key_version: u32,
        pub rotate_due: bool,
        pub members: Vec<String>,
        /// (keyVersion, inboxPublic, inboxPrivate, previousKey)
        pub keys: Vec<(u32, String, String, Option<String>)>,
        /// (userId, keyVersion, sealed)
        pub grants: Vec<(String, u32, String)>,
        /// (item, seq, history)
        pub items: Vec<(PulledItem, u64, Vec<crate::model::VersionRow>)>,
    }

    impl Fake {
        pub fn new(me: &str) -> Fake {
            Fake {
                me: me.into(),
                ..Default::default()
            }
        }
        fn next(&self) -> u64 {
            *self.seq.borrow_mut() += 1;
            *self.seq.borrow()
        }
    }

    impl Remote for Fake {
        fn me(&self) -> crate::api::Result<String> {
            Ok(self.me.clone())
        }
        fn account_get(&self) -> crate::api::Result<Option<ServerAccount>> {
            Ok(self.account.borrow().clone())
        }
        fn account_create(&self, a: &ServerAccount) -> crate::api::Result<()> {
            if self.account.borrow().is_some() {
                return Err(ApiError::Server("Your vault keys already exist.".into()));
            }
            let mut a = a.clone();
            a.account_id = self.me.clone();
            *self.account.borrow_mut() = Some(a);
            Ok(())
        }
        fn account_update_keyset(
            &self,
            keyset: &str,
            recovery: Option<&str>,
        ) -> crate::api::Result<()> {
            if let Some(a) = self.account.borrow_mut().as_mut() {
                a.keyset = keyset.into();
                if let Some(r) = recovery {
                    a.recovery_keyset = r.into();
                }
            }
            Ok(())
        }
        fn add_kem(&self, kem_public: &str, kem_sig: &str) -> crate::api::Result<bool> {
            if *self.old_device.borrow() {
                return Ok(false);
            }
            if let Some(a) = self.account.borrow_mut().as_mut() {
                a.kem_public = Some(kem_public.into());
                a.kem_sig = Some(kem_sig.into());
            }
            Ok(true)
        }
        fn people_keys(&self, ids: &[String]) -> crate::api::Result<Vec<Member>> {
            Ok(self
                .people
                .borrow()
                .iter()
                .filter(|m| ids.contains(&m.user_id))
                .cloned()
                .collect())
        }
        fn pull(&self, cursors: &BTreeMap<String, u64>) -> crate::api::Result<Vec<PulledVault>> {
            Ok(self
                .vaults
                .borrow()
                .iter()
                .filter(|v| v.kind == "personal" || v.members.contains(&self.me))
                .map(|v| {
                    let after = cursors.get(&v.id).copied().unwrap_or(0);
                    let items: Vec<&(PulledItem, u64, _)> =
                        v.items.iter().filter(|(_, s, _)| *s > after).collect();
                    let holds = v
                        .grants
                        .iter()
                        .any(|(u, k, _)| *u == self.me && *k == v.key_version);
                    PulledVault {
                        id: v.id.clone(),
                        kind: v.kind.clone(),
                        name: v.name.clone(),
                        can_edit: true,
                        key_version: Some(v.key_version),
                        rotate_due: v.rotate_due,
                        keys: v
                            .keys
                            .iter()
                            .map(|(k, ip, ipr, prev)| crate::api::PulledKey {
                                key_version: *k,
                                inbox_public: ip.clone(),
                                inbox_private: ipr.clone(),
                                previous_key: prev.clone(),
                                my_grant: v
                                    .grants
                                    .iter()
                                    .find(|(u, kv, _)| *u == self.me && kv == k)
                                    .map(|g| g.2.clone()),
                            })
                            .collect(),
                        member_ids: if v.kind == "personal" {
                            vec![self.me.clone()]
                        } else {
                            v.members.clone()
                        },
                        pending_members: if holds {
                            self.people
                                .borrow()
                                .iter()
                                .filter(|m| {
                                    v.members.contains(&m.user_id)
                                        && m.user_id != self.me
                                        && !v
                                            .grants
                                            .iter()
                                            .any(|(u, k, _)| *u == m.user_id && *k == v.key_version)
                                })
                                .cloned()
                                .collect()
                        } else {
                            vec![]
                        },
                        cursor: items.iter().map(|(_, s, _)| *s).max().unwrap_or(after),
                        items: items.iter().map(|(i, _, _)| i.clone()).collect(),
                    }
                })
                .collect())
        }
        fn push(
            &self,
            items: &[PushItem],
            relay: Option<&str>,
        ) -> crate::api::Result<Vec<(String, Pushed)>> {
            let mut out = vec![];
            for p in items {
                let seq = self.next();
                let mut vaults = self.vaults.borrow_mut();
                let Some(v) = vaults.iter_mut().find(|v| v.id == p.vault_id) else {
                    out.push((p.id.clone(), Pushed::Rejected("Wrong vault.".into())));
                    continue;
                };
                if v.rotate_due {
                    out.push((
                        p.id.clone(),
                        Pushed::Rejected("The vault needs a new key first.".into()),
                    ));
                    continue;
                }
                if p.key_version != v.key_version {
                    out.push((
                        p.id.clone(),
                        Pushed::Conflict("The vault key changed.".into()),
                    ));
                    continue;
                }
                let current = v
                    .items
                    .iter()
                    .find(|(i, _, _)| i.id == p.id)
                    .map_or(0, |(i, _, _)| i.version);
                if current != p.base_version {
                    out.push((
                        p.id.clone(),
                        Pushed::Conflict("The item changed on another device.".into()),
                    ));
                    continue;
                }
                let version = p.base_version + 1;
                let now = crate::model::now_iso();
                let source = relay.map_or("user".to_string(), |r| format!("agent:{r}"));
                let row = PulledItem {
                    id: p.id.clone(),
                    version,
                    key_version: p.key_version,
                    blob: p.blob.clone(),
                    source: source.clone(),
                    created_by: self.me.clone(),
                    created_at: now.clone(),
                    updated_by: self.me.clone(),
                    updated_at: now.clone(),
                    deleted_at: p.deleted.then(|| now.clone()),
                    value_changed_at: now.clone(),
                };
                let hist = crate::model::VersionRow {
                    item_id: p.id.clone(),
                    version,
                    key_version: p.key_version,
                    blob: p.blob.clone(),
                    updated_at: now,
                    updated_by: self.me.clone(),
                    source,
                    deleted: p.deleted,
                    value_changed: p.value_changed,
                };
                match v.items.iter_mut().find(|(i, _, _)| i.id == p.id) {
                    Some(slot) => {
                        slot.0 = row;
                        slot.1 = seq;
                        slot.2.push(hist);
                    }
                    None => v.items.push((row, seq, vec![hist])),
                }
                out.push((p.id.clone(), Pushed::Accepted(version)));
            }
            Ok(out)
        }
        fn vault_create(&self, n: &NewVault) -> crate::api::Result<()> {
            self.vaults.borrow_mut().push(FakeVault {
                id: n.id.clone(),
                kind: n.kind.clone(),
                name: n.name.clone(),
                key_version: 1,
                members: vec![self.me.clone()],
                keys: vec![(1, n.inbox_public.clone(), n.inbox_private.clone(), None)],
                grants: vec![(self.me.clone(), 1, n.my_grant.clone())],
                ..Default::default()
            });
            Ok(())
        }
        fn grant_keys(
            &self,
            vault_id: &str,
            key_version: u32,
            grants: &[Grant],
        ) -> crate::api::Result<u32> {
            let mut vaults = self.vaults.borrow_mut();
            let v = vaults.iter_mut().find(|v| v.id == vault_id).unwrap();
            for g in grants {
                v.grants
                    .push((g.user_id.clone(), key_version, g.sealed.clone()));
            }
            Ok(grants.len() as u32)
        }
        fn upgrade_key(&self, u: &UpgradeKey) -> crate::api::Result<()> {
            for v in self.vaults.borrow_mut().iter_mut() {
                for g in v.grants.iter_mut() {
                    if v.id == u.vault_id && g.0 == self.me && g.1 == u.key_version {
                        g.2 = u.my_grant.clone();
                    }
                }
            }
            Ok(())
        }
        fn rotate(&self, r: &Rotate) -> crate::api::Result<()> {
            let seq = self.next();
            let mut vaults = self.vaults.borrow_mut();
            let v = vaults.iter_mut().find(|v| v.id == r.vault_id).unwrap();
            assert_eq!(r.key_version, v.key_version + 1);
            assert_eq!(r.items.len(), v.items.len(), "every item, trash too");
            v.key_version = r.key_version;
            v.rotate_due = false;
            v.keys.push((
                r.key_version,
                r.inbox_public.clone(),
                r.inbox_private.clone(),
                Some(r.previous_key.clone()),
            ));
            for g in &r.grants {
                v.grants
                    .push((g.user_id.clone(), r.key_version, g.sealed.clone()));
            }
            for it in &r.items {
                let slot = v.items.iter_mut().find(|(i, _, _)| i.id == it.id).unwrap();
                assert_eq!(slot.0.version, it.base_version);
                slot.0.version += 1;
                slot.0.key_version = r.key_version;
                slot.0.blob = it.blob.clone();
                slot.1 = seq;
            }
            Ok(())
        }
        fn history(&self, item_id: &str) -> crate::api::Result<Vec<crate::model::VersionRow>> {
            Ok(self
                .vaults
                .borrow()
                .iter()
                .flat_map(|v| v.items.iter())
                .find(|(i, _, _)| i.id == item_id)
                .map(|(_, _, h)| h.clone())
                .unwrap_or_default())
        }
    }

    fn device(name: &str) -> Store {
        temp_store(&format!("sync-{name}"))
    }

    #[test]
    fn merge_takes_each_sides_changes() {
        let base = login("A", "https://a.dev", "me", "pw1");
        let mut mine = base.clone();
        mine.notes = "mine".into();
        let mut theirs = base.clone();
        theirs.fields[0].value = "pw2".into();
        let m = merge(Some(&base), &mine, &theirs, true);
        assert_eq!(m.notes, "mine");
        assert_eq!(m.password(), Some("pw2"));
        let mut both = base.clone();
        both.notes = "theirs".into();
        assert_eq!(merge(Some(&base), &mine, &both, true).notes, "mine");
        assert_eq!(merge(Some(&base), &mine, &both, false).notes, "theirs");
    }

    #[test]
    fn merge_keeps_passkeys_from_both_sides() {
        let key = |id: &str| {
            serde_json::from_value::<crate::model::Passkey>(serde_json::json!({
                "credentialId": id, "rpId": "a.dev", "privateKey": "k"
            }))
            .unwrap()
        };
        let mut base = login("A", "https://a.dev", "me", "pw1");
        base.passkeys = vec![key("old")];
        let mut mine = base.clone();
        mine.passkeys.push(key("mine"));
        let mut theirs = base.clone();
        theirs.passkeys = vec![key("theirs")];
        let m = merge(Some(&base), &mine, &theirs, true);
        let ids: Vec<_> = m
            .passkeys
            .iter()
            .map(|p| p.credential_id.as_str())
            .collect();
        assert_eq!(ids, ["theirs", "mine"]);
        assert!(mine.secrets_differ(&base));
    }

    #[test]
    fn local_account_uploads_with_history_and_a_second_device_joins() {
        let server = Fake::new("0190aaaa-0000-7000-8000-000000000001");
        let (mut a, kit) = Session::create(device("a"), "correct horse battery", None).unwrap();
        let id = a
            .add(None, login("GitHub", "https://github.com", "me", "pw1"))
            .unwrap();
        let mut d = a.entry(&id).unwrap().data.clone();
        d.fields[0].value = "pw2".into();
        a.update(&id, d).unwrap();
        let note = a.add(None, ItemData::new(Kind::Note)).unwrap();
        a.set_trashed(&note, true).unwrap();

        let code = a
            .upload_account(&server, &server.me, "correct horse battery")
            .unwrap();
        assert!(code.is_some(), "the account moved to the Soroi user id");
        assert_eq!(a.account_id(), server.me);
        let report = a.sync(&server).unwrap();
        assert_eq!(report.pushed, 4);
        assert_eq!(server.history(&id).unwrap().len(), 2);
        assert!(!a.has_unsynced());

        // Unlock still works with the same password after the move.
        drop(a);
        let a = Session::unlock_password(device_dir("a"), "correct horse battery").unwrap();
        assert_eq!(a.entry(&id).unwrap().data.password(), Some("pw2"));

        let acc = server.account_get().unwrap().unwrap();
        let b = Session::join(
            device("b"),
            &server,
            acc,
            "correct horse battery",
            &kit.secret_key.text(),
            None,
        )
        .unwrap();
        assert_eq!(b.entry(&id).unwrap().data.password(), Some("pw2"));
        assert!(b.entry(&note).unwrap().row.deleted_at.is_some());
        assert_eq!(
            b.vault_names
                .get(&b.personal_vault().unwrap().id)
                .map(String::as_str),
            Some("Personal")
        );
    }

    fn device_dir(name: &str) -> Store {
        Store::at(&std::env::temp_dir().join(format!(
            "soroi-secrets-test-sync-{name}-{}",
            std::process::id()
        )))
    }

    #[test]
    fn edits_on_two_devices_merge_per_field() {
        let server = Fake::new("0190aaaa-0000-7000-8000-000000000002");
        let (mut a, kit) = Session::create(device("c"), "correct horse battery", None).unwrap();
        let id = a
            .add(None, login("Linear", "https://linear.app", "me", "pw1"))
            .unwrap();
        a.upload_account(&server, &server.me, "correct horse battery")
            .unwrap();
        a.sync(&server).unwrap();
        let acc = server.account_get().unwrap().unwrap();
        let mut b = Session::join(
            device("d"),
            &server,
            acc,
            "correct horse battery",
            &kit.secret_key.text(),
            None,
        )
        .unwrap();

        let mut da = a.entry(&id).unwrap().data.clone();
        da.fields[0].value = "pw-a".into();
        a.update(&id, da).unwrap();
        let mut db = b.entry(&id).unwrap().data.clone();
        db.notes = "from b".into();
        db.fields
            .push(Field::new("totp", "Code", "totp", "JBSWY3DPEHPK3PXP"));
        b.update(&id, db).unwrap();

        a.sync(&server).unwrap();
        let report = b.sync(&server).unwrap();
        assert_eq!(report.conflicts, 1);
        a.sync(&server).unwrap();
        for s in [&a, &b] {
            let e = s.entry(&id).unwrap();
            assert_eq!(e.data.password(), Some("pw-a"));
            assert_eq!(e.data.notes, "from b");
            assert!(e.data.totp().is_some());
            assert_eq!(e.row.version, 3);
        }
        assert!(!a.has_unsynced() && !b.has_unsynced());
    }

    #[test]
    fn team_vault_grants_and_rotates() {
        let server = Fake::new("0190aaaa-0000-7000-8000-000000000003");
        let (mut a, _) = Session::create(device("e"), "correct horse battery", None).unwrap();
        a.upload_account(&server, &server.me, "correct horse battery")
            .unwrap();
        // A team vault made here, then shared with a colleague who has keys.
        let me = a.me();
        let id = &a.account.account_id;
        let team = crate::vault::new_vault(&mut a.copy, id, &me, "team", "Ops").unwrap();
        a.load_keys();
        a.publish_local_vaults(&server).unwrap();
        a.sync(&server).unwrap();
        let item = a
            .add(
                Some(&team),
                login("Grafana", "https://grafana.ops", "ops", "pw"),
            )
            .unwrap();
        a.sync(&server).unwrap();

        let colleague = Keyset::new().unwrap();
        let cid = "0190aaaa-0000-7000-8000-0000000000c1";
        let enc = colleague.enc_public();
        let kem = crypto::kem_public(&colleague.kem_seed());
        let kem_message = crypto::kem_bundle_message(cid, &enc, &kem);
        let member = Member {
            kem_public: Some(b64(&kem)),
            kem_sig: Some(b64(&crypto::sign(
                &colleague.sig_private,
                kem_message.as_bytes(),
            ))),
            user_id: cid.into(),
            enc_public: b64(&enc),
            sig_public: b64(&colleague.sig_public()),
            key_bundle_sig: b64(&crypto::sign(
                &colleague.sig_private,
                crypto::key_bundle_message(cid, &enc).as_bytes(),
            )),
        };
        server.people.borrow_mut().push(member.clone());
        server
            .vaults
            .borrow_mut()
            .iter_mut()
            .find(|v| v.id == team)
            .unwrap()
            .members
            .push(cid.into());
        a.sync(&server).unwrap();
        let sealed = server
            .vaults
            .borrow()
            .iter()
            .find(|v| v.id == team)
            .unwrap()
            .grants
            .iter()
            .find(|g| g.0 == cid)
            .unwrap()
            .2
            .clone();
        assert!(sealed.starts_with("s2."));
        let key = crypto::open_sealed(
            &colleague.enc_private,
            &colleague.kem_seed(),
            &sealed,
            &format!("vault-key:{team}:1"),
        )
        .unwrap();
        assert_eq!(key.len(), 32);

        // A forged key for the same person is refused once their key is pinned.
        let forged = Keyset::new().unwrap();
        let mut bad = member.clone();
        bad.sig_public = b64(&forged.sig_public());
        assert!(trusted(&mut a.copy.pins, &bad).is_err());
        let mut bad = member.clone();
        bad.kem_public = Some(b64(&crypto::kem_public(&forged.kem_seed())));
        assert!(trusted(&mut a.copy.pins, &bad).is_err());

        // A revoke: the server asks for a new key; the colleague stays a member.
        server
            .vaults
            .borrow_mut()
            .iter_mut()
            .find(|v| v.id == team)
            .unwrap()
            .rotate_due = true;
        a.set_trashed(&item, true).unwrap();
        let report = a.sync(&server).unwrap();
        assert!(report.notes.is_empty(), "{:?}", report.notes);
        let v = server
            .vaults
            .borrow()
            .iter()
            .find(|v| v.id == team)
            .unwrap()
            .clone();
        assert_eq!(v.key_version, 2);
        assert!(v.grants.iter().any(|g| g.0 == cid && g.1 == 2));
        assert_eq!(
            a.copy
                .vaults
                .iter()
                .find(|x| x.id == team)
                .unwrap()
                .key_version,
            2
        );
        // The trash made during the revoke was rebased on the rotated version and pushed with the new key.
        let e = a.entry(&item).unwrap();
        assert!(e.row.deleted_at.is_some());
        assert_eq!(e.row.key_version, 2);
        assert!(!a.has_unsynced());
        // History before the rotation still opens through the key chain.
        assert!(a.history(&item).iter().all(|(_, d)| d.is_ok()));
    }

    #[test]
    fn an_old_account_gets_hybrid_keys_once_every_device_knows_them() {
        let server = Fake::new("0190aaaa-0000-7000-8000-000000000005");
        let password = "correct horse battery";
        let (mut a, kit) = Session::create(device("h"), password, Some(&server.me)).unwrap();
        a.add(None, login("GitHub", "https://github.com", "me", "pw"))
            .unwrap();
        // The account as an app from before ML-KEM left it.
        a.account.local = false;
        a.copy.kem_sent = false;
        let vault = a.personal_vault().unwrap().id.clone();
        let key = &a.vault_keys[&(vault.clone(), 1)][..];
        let old = seal_to(&a.me(), key, &format!("vault-key:{vault}:1")).unwrap();
        assert!(old.starts_with("s1."));
        a.copy.grants[0].grant = old;
        let mut account = a.server_account();
        (account.kem_public, account.kem_sig) = (None, None);
        server.account_create(&account).unwrap();
        a.publish_local_vaults(&server).unwrap();
        let grant = || server.vaults.borrow()[0].grants[0].2.clone();

        *server.old_device.borrow_mut() = true;
        a.sync(&server).unwrap();
        assert!(grant().starts_with("s1."));

        *server.old_device.borrow_mut() = false;
        a.sync(&server).unwrap();
        assert!(grant().starts_with("s2."));

        let b = Session::join(
            device("i"),
            &server,
            server.account_get().unwrap().unwrap(),
            password,
            &kit.secret_key.text(),
            None,
        )
        .unwrap();
        assert_eq!(b.entries[0].data.password(), Some("pw"));
    }

    #[test]
    fn joining_moves_local_items_into_the_server_account() {
        let server = Fake::new("0190aaaa-0000-7000-8000-000000000004");
        let (mut web, kit) = Session::create(device("f"), "correct horse battery", None).unwrap();
        web.add(None, login("Hetzner", "https://hetzner.com", "me", "pw"))
            .unwrap();
        web.upload_account(&server, &server.me, "correct horse battery")
            .unwrap();
        web.sync(&server).unwrap();

        let (mut local, _) = Session::create(device("g"), "another long password", None).unwrap();
        local
            .add(None, login("Router", "http://192.168.1.1", "admin", "pw"))
            .unwrap();
        let store = local.store.clone();
        let acc = server.account_get().unwrap().unwrap();
        let joined = Session::join(
            store,
            &server,
            acc,
            "correct horse battery",
            &kit.secret_key.text(),
            Some(local.previous().unwrap()),
        )
        .unwrap();
        let names: Vec<&str> = joined
            .entries
            .iter()
            .map(|e| e.data.name.as_str())
            .collect();
        assert!(names.contains(&"Hetzner") && names.contains(&"Router"));
        assert!(!joined.has_unsynced());
        assert!(joined.store.dir.read_dir().unwrap().flatten().any(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("before-connect-")
        }));
    }
}
