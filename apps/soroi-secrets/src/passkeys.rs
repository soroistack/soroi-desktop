//! Passkeys for the browser extension (extension/PROTOCOL.md): which passkeys a site may use, a
//! new passkey for a site, and the signed answer for a sign-in. The keys stay in this process;
//! the extension gets only what WebAuthn returns to the page.

use serde_json::{Value, json};
use soroi_secrets_crypto::passkey::{self, ASSERT_FLAGS, CREATE_FLAGS, ES256, PasskeyKey};
use soroi_secrets_crypto::{b64, unb64};
use zeroize::Zeroizing;

use crate::ipc::{self, Ask, PasskeyUser};
use crate::model::{ItemData, Kind, Passkey, now_iso, origin};
use crate::vault::{Entry, Session};

/// The host of an http(s) origin, without the port.
fn host_of(o: &str) -> Option<(bool, String)> {
    let o = origin(o)?;
    let (scheme, rest) = o.split_once("://")?;
    let host = match rest.rsplit_once(':') {
        Some((h, port)) if port.chars().all(|c| c.is_ascii_digit()) => h,
        _ => rest,
    };
    Some((scheme == "https", host.to_string()))
}

/// WebAuthn's rule: the RP id is the page's host or a parent domain of it, and the page is
/// https (or localhost). The browser checks this for its own passkeys; Secrets checks it again.
pub fn rp_allowed(rp_id: &str, page_origin: &str) -> bool {
    let Some((https, host)) = host_of(page_origin) else {
        return false;
    };
    let rp = rp_id.to_ascii_lowercase();
    if rp.is_empty() || !(https || host == "localhost") {
        return false;
    }
    host == rp || (rp.contains('.') && host.ends_with(&format!(".{rp}")))
}

/// Passkeys for `rp_id` in items that are not in trash. With `allow`, only those credential ids.
pub fn for_site<'a>(
    s: &'a Session,
    rp_id: &str,
    allow: &[String],
) -> Vec<(&'a Entry, &'a Passkey)> {
    let mut v: Vec<_> = s
        .entries
        .iter()
        .filter(|e| e.row.deleted_at.is_none())
        .flat_map(|e| e.data.passkeys.iter().map(move |p| (e, p)))
        .filter(|(_, p)| p.rp_id.eq_ignore_ascii_case(rp_id))
        .filter(|(_, p)| allow.is_empty() || allow.contains(&p.credential_id))
        .collect();
    v.sort_by_key(|(e, p)| (p.label().to_lowercase(), e.data.name.to_lowercase()));
    v
}

/// Login items for the site, to add a new passkey to.
pub fn items_for_site<'a>(s: &'a Session, rp_id: &str) -> Vec<&'a Entry> {
    let mut v: Vec<_> = s
        .entries
        .iter()
        .filter(|e| e.row.deleted_at.is_none() && e.data.kind() == Some(Kind::Login))
        .filter(|e| {
            e.data.urls.iter().any(|u| {
                host_of(u).is_some_and(|(_, h)| {
                    h == rp_id
                        || h.ends_with(&format!(".{rp_id}"))
                        || rp_id.ends_with(&format!(".{h}"))
                })
            })
        })
        .filter(|e| s.can_edit(&e.row.vault_id))
        .collect();
    v.sort_by_key(|e| e.data.name.to_lowercase());
    v
}

/// Answers that need no window: a request Secrets cannot or must not take, a sign-in when no
/// passkey fits, a create for an account that already has one here.
pub fn fast(s: Option<&Session>, ask: &Ask) -> Option<Value> {
    match ask {
        Ask::PasskeyCreate {
            origin,
            rp_id,
            algorithms,
            exclude,
            ..
        } => {
            if !rp_allowed(rp_id, origin) {
                return Some(ipc::error("This site may not use that passkey domain"));
            }
            if !algorithms.is_empty() && !algorithms.contains(&ES256) {
                return Some(ipc::fallback());
            }
            let s = s?;
            (!exclude.is_empty() && !for_site(s, rp_id, exclude).is_empty()).then(|| {
                json!({ "ok": false, "error": "This account already has a passkey in Secrets", "excluded": true })
            })
        }
        Ask::PasskeyGet {
            origin,
            rp_id,
            allow,
            ..
        } => {
            if !rp_allowed(rp_id, origin) {
                return Some(ipc::error("This site may not use that passkey domain"));
            }
            for_site(s?, rp_id, allow).is_empty().then(ipc::fallback)
        }
        _ => None,
    }
}

fn hash32(text: &str) -> Result<Vec<u8>, String> {
    unb64(text)
        .ok()
        .filter(|h| h.len() == 32)
        .ok_or_else(|| "bad clientDataHash".to_string())
}

/// What a new passkey belongs to: an existing login item, or a new one with this name.
pub enum Target {
    Item(String),
    New(String),
}

/// Makes the passkey, saves it, then answers. Saving first means a site that fails later
/// leaves a passkey the person can delete, never a site account without its key.
pub fn create(
    s: &mut Session,
    origin_text: &str,
    rp_id: &str,
    rp_name: &str,
    user: &PasskeyUser,
    client_data_hash: &str,
    target: Target,
) -> Result<Value, String> {
    hash32(client_data_hash)?;
    let handle = unb64(&user.id)
        .ok()
        .filter(|h| !h.is_empty() && h.len() <= 64)
        .ok_or("bad user handle")?;
    let key = PasskeyKey::generate().map_err(|e| e.to_string())?;
    let id: [u8; 16] = soroi_secrets_crypto::random().map_err(|e| e.to_string())?;
    let pk = Passkey {
        credential_id: b64(&id),
        rp_id: rp_id.to_ascii_lowercase(),
        rp_name: Some(rp_name.to_string()).filter(|n| !n.is_empty()),
        user_handle: b64(&handle),
        user_name: user.name.clone(),
        user_display_name: Some(user.display_name.clone()).filter(|n| !n.is_empty()),
        private_key: b64(&key.to_pkcs8()),
        algorithm: ES256,
        sign_count: 0,
        created_at: now_iso(),
        extra: Default::default(),
    };
    let same_account = |p: &Passkey| p.rp_id == pk.rp_id && p.user_handle == pk.user_handle;
    // One passkey per account: the new one replaces older ones in other items.
    let older: Vec<String> = s
        .entries
        .iter()
        .filter(|e| e.row.deleted_at.is_none() && e.data.passkeys.iter().any(same_account))
        .map(|e| e.row.id.clone())
        .collect();
    let saved_in = match target {
        Target::Item(item) => {
            let mut d = s.entry(&item).ok_or("That item is gone")?.data.clone();
            d.passkeys.retain(|p| !same_account(p));
            d.passkeys.push(pk.clone());
            if d.username.is_empty() {
                d.username = user.name.clone();
            }
            s.update(&item, d)?;
            item
        }
        Target::New(name) => {
            let mut d = ItemData::new(Kind::Login);
            d.name = name;
            d.urls = vec![origin(origin_text).unwrap_or_else(|| format!("https://{rp_id}"))];
            d.username = user.name.clone();
            d.passkeys = vec![pk.clone()];
            s.add(None, d)?
        }
    };
    for item in older.iter().filter(|i| **i != saved_in) {
        if let Some(e) = s.entry(item) {
            let mut d = e.data.clone();
            d.passkeys.retain(|p| !same_account(p));
            s.update(item, d)?;
        }
    }
    let auth = passkey::authenticator_data(&pk.rp_id, CREATE_FLAGS, 0, Some((&id, &key)));
    Ok(json!({
        "ok": true,
        "itemId": saved_in,
        "credentialId": pk.credential_id,
        "attestationObject": b64(&passkey::attestation_object(&auth)),
        "authenticatorData": b64(&auth),
        "publicKey": b64(&key.spki()),
        "publicKeyAlgorithm": ES256,
        "transports": ["hybrid", "internal"],
    }))
}

/// The signed answer for a sign-in with the passkey the person picked.
pub fn sign(
    s: &Session,
    item_id: &str,
    credential_id: &str,
    rp_id: &str,
    client_data_hash: &str,
) -> Result<Value, String> {
    let hash = hash32(client_data_hash)?;
    let e = s
        .entry(item_id)
        .filter(|e| e.row.deleted_at.is_none())
        .ok_or("That item is gone")?;
    let pk = e
        .data
        .passkeys
        .iter()
        .find(|p| p.credential_id == credential_id && p.rp_id.eq_ignore_ascii_case(rp_id))
        .ok_or("That passkey is gone")?;
    let der = Zeroizing::new(unb64(&pk.private_key).map_err(|e| e.to_string())?);
    let key = PasskeyKey::from_pkcs8(&der).map_err(|e| e.to_string())?;
    let auth = passkey::authenticator_data(&pk.rp_id, ASSERT_FLAGS, pk.sign_count, None);
    Ok(json!({
        "ok": true,
        "credentialId": pk.credential_id,
        "authenticatorData": b64(&auth),
        "signature": b64(&key.sign(&auth, &hash)),
        "userHandle": pk.user_handle,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::tests::{login, temp_store};

    #[test]
    fn rp_ids_follow_the_webauthn_rule() {
        assert!(rp_allowed("webauthn.io", "https://webauthn.io"));
        assert!(rp_allowed("github.com", "https://gist.github.com"));
        assert!(!rp_allowed("gist.github.com", "https://github.com"));
        assert!(!rp_allowed("evil.dev", "https://github.com"));
        assert!(!rp_allowed("hub.com", "https://github.com"));
        assert!(!rp_allowed("webauthn.io", "http://webauthn.io"));
        assert!(rp_allowed("localhost", "http://localhost:8765"));
        assert!(!rp_allowed("com", "https://github.com"));
    }

    #[test]
    fn create_then_sign_and_trash_hides_it() {
        let (mut s, _) =
            Session::create(temp_store("passkeys"), "correct horse battery", None).unwrap();
        let user = PasskeyUser {
            id: b64(b"user-1"),
            name: "me".into(),
            display_name: String::new(),
        };
        let hash = b64(&[7u8; 32]);
        let made = create(
            &mut s,
            "https://webauthn.io",
            "webauthn.io",
            "WebAuthn.io",
            &user,
            &hash,
            Target::New("WebAuthn.io".into()),
        )
        .unwrap();
        let item = made["itemId"].as_str().unwrap().to_string();
        let cred = made["credentialId"].as_str().unwrap().to_string();
        let att = unb64(made["attestationObject"].as_str().unwrap()).unwrap();
        assert_eq!(&att[..4], &[0xa3, 0x63, b'f', b'm']);
        assert_eq!(for_site(&s, "webauthn.io", &[]).len(), 1);
        assert!(for_site(&s, "webauthn.io", &["other".into()]).is_empty());

        let got = sign(&s, &item, &cred, "webauthn.io", &hash).unwrap();
        assert_eq!(got["userHandle"], b64(b"user-1"));
        let auth = unb64(got["authenticatorData"].as_str().unwrap()).unwrap();
        assert_eq!(auth[32], ASSERT_FLAGS);

        // A second passkey for the same account replaces the first, even in another item.
        let other = s
            .add(None, login("Other", "https://webauthn.io", "me", "pw"))
            .unwrap();
        create(
            &mut s,
            "https://webauthn.io",
            "webauthn.io",
            "",
            &user,
            &hash,
            Target::Item(other.clone()),
        )
        .unwrap();
        let left = for_site(&s, "webauthn.io", &[]);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].0.row.id, other);
        assert!(s.entry(&item).unwrap().data.passkeys.is_empty());

        s.set_trashed(&other, true).unwrap();
        assert!(for_site(&s, "webauthn.io", &[]).is_empty());
        let get = Ask::PasskeyGet {
            request_id: "r".into(),
            origin: "https://webauthn.io".into(),
            rp_id: "webauthn.io".into(),
            allow: vec![],
            client_data_hash: hash.clone(),
        };
        assert_eq!(fast(Some(&s), &get).unwrap()["fallback"], true);
        assert!(sign(&s, &other, &cred, "webauthn.io", &hash).is_err());
    }
}
