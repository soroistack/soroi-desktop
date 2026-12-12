//! What the app answers to fill, auto-type and run requests. Each press fills the next step:
//! username, then password, then the one-time code. The next step needs no picker only with the
//! single-use token from the previous answer (browser) or within 2 minutes in the same window
//! (auto-type).

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::ipc::{self, PageFields};
use crate::model::ItemData;
use crate::refs;
use crate::vault::Session;

pub const STEPS: [&str; 3] = ["username", "password", "code"];
const MEMORY_SECS: u64 = 120;
pub const NOTHING_LEFT: &str = "Nothing left to fill";

pub fn step_value(data: &ItemData, step: &str) -> Option<Zeroizing<String>> {
    let v = match step {
        "username" => Some(data.username.clone()).filter(|u| !u.is_empty()),
        "password" => data.password().map(String::from),
        "code" => data.totp().and_then(crate::totp::current).map(|(c, _)| c),
        _ => None,
    };
    v.map(Zeroizing::new)
}

fn shown(page: &PageFields, step: &str) -> bool {
    let none = !page.username && !page.password && !page.code;
    none || match step {
        "username" => page.username,
        "password" => page.password,
        _ => page.code,
    }
}

/// The step to fill after `after`, and whether the item has a later step.
pub fn next_step(
    data: &ItemData,
    page: &PageFields,
    after: Option<&str>,
) -> Option<(&'static str, bool)> {
    let start = after
        .and_then(|a| STEPS.iter().position(|s| *s == a))
        .map_or(0, |i| i + 1);
    let i = (start..STEPS.len())
        .find(|&i| shown(page, STEPS[i]) && step_value(data, STEPS[i]).is_some())?;
    let more = (i + 1..STEPS.len()).any(|j| step_value(data, STEPS[j]).is_some());
    Some((STEPS[i], more))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[derive(Default, Serialize, Deserialize)]
struct Memory {
    #[serde(default)]
    tokens: Vec<TokenRow>,
    #[serde(default)]
    windows: Vec<WindowRow>,
}

#[derive(Serialize, Deserialize)]
struct TokenRow {
    hash: String,
    item: String,
    origin: String,
    exp: u64,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct WindowRow {
    pub address: String,
    pub item: String,
    pub after: String,
    exp: u64,
}

/// In the runtime folder, so it is gone after a restart. Holds token hashes and item ids only.
fn memory_path() -> PathBuf {
    let sock = ipc::path();
    sock.with_file_name(format!(
        "{}-steps.json",
        sock.file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("soroi-secrets")
    ))
}

fn load() -> Memory {
    let mut m: Memory = std::fs::read(memory_path())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let t = now();
    m.tokens.retain(|r| r.exp > t);
    m.windows.retain(|r| r.exp > t);
    m
}

fn save(m: &Memory) {
    if let Ok(bytes) = serde_json::to_vec(m) {
        let _ = crate::store::write_private(&memory_path(), &bytes);
    }
}

fn hash(token: &str) -> String {
    data_encoding::HEXLOWER.encode(&Sha256::digest(token.as_bytes()))
}

pub fn issue_token(item: &str, origin: &str) -> String {
    let token =
        soroi_secrets_crypto::b64(&soroi_secrets_crypto::random::<18>().expect("system random"));
    let mut m = load();
    m.tokens.push(TokenRow {
        hash: hash(&token),
        item: item.into(),
        origin: origin.into(),
        exp: now() + MEMORY_SECS,
    });
    save(&m);
    token
}

/// True once per token, for the item and origin it was made for.
pub fn take_token(token: &str, item: &str, origin: &str) -> bool {
    let mut m = load();
    let h = hash(token);
    let Some(i) = m.tokens.iter().position(|r| r.hash == h) else {
        return false;
    };
    let r = m.tokens.remove(i);
    save(&m);
    r.item == item && r.origin == origin
}

pub fn window_memory(address: &str) -> Option<WindowRow> {
    if address.is_empty() {
        return None;
    }
    load().windows.into_iter().find(|w| w.address == address)
}

pub fn remember_window(address: &str, item: &str, after: &str, more: bool) {
    if address.is_empty() {
        return;
    }
    let mut m = load();
    m.windows.retain(|w| w.address != address);
    if more {
        m.windows.push(WindowRow {
            address: address.into(),
            item: item.into(),
            after: after.into(),
            exp: now() + MEMORY_SECS,
        });
    }
    save(&m);
}

/// The answer for a picked item. `after` is the last step filled before.
pub fn fill_answer(
    s: &Session,
    item_id: &str,
    origin: &str,
    page: &PageFields,
    after: Option<&str>,
) -> Value {
    let Some(e) = s.entry(item_id) else {
        return ipc::error("That item is gone");
    };
    if !e.data.matches_origin(origin) {
        return ipc::error("That item is not for this site");
    }
    let Some((step, more)) = next_step(&e.data, page, after) else {
        return ipc::error(NOTHING_LEFT);
    };
    let value = step_value(&e.data, step).unwrap_or_default();
    let token = if more {
        issue_token(item_id, origin)
    } else {
        String::new()
    };
    json!({ "ok": true, "itemId": item_id, "step": step, "value": value.as_str(), "more": more, "token": token })
}

/// The next step for a fill that carries a valid token. None means: show the picker.
pub fn fill_without_picker(
    s: &Session,
    origin: &str,
    page: &PageFields,
    item: Option<&str>,
    after: Option<&str>,
    token: Option<&str>,
) -> Option<Value> {
    let (item, token) = (item?, token?);
    if !take_token(token, item, origin) {
        return None;
    }
    Some(fill_answer(s, item, origin, page, after))
}

/// Items for the picker: an exact origin match, not in trash, by name.
pub fn matches<'a>(s: &'a Session, origin: &str) -> Vec<&'a crate::vault::Entry> {
    let mut v: Vec<_> = s
        .entries
        .iter()
        .filter(|e| e.row.deleted_at.is_none() && e.data.matches_origin(origin))
        .collect();
    v.sort_by_key(|e| e.data.name.to_lowercase());
    v
}

/// Labels for the run approval window, or the first error.
pub fn run_labels(s: &Session, wanted: &[String]) -> Vec<(String, Result<String, String>)> {
    wanted
        .iter()
        .map(|r| {
            let label = match refs::parse(r) {
                Some(parsed) => refs::resolve(s, &parsed).map(|res| res.label),
                None => Err("not a secret:// reference".into()),
            };
            (r.clone(), label)
        })
        .collect()
}

pub fn run_answer(s: &Session, wanted: &[String]) -> Value {
    let mut values = serde_json::Map::new();
    for r in wanted {
        let Some(parsed) = refs::parse(r) else {
            return ipc::error(&format!("{r}: not a secret:// reference"));
        };
        match refs::resolve(s, &parsed) {
            Ok(res) => {
                let list: Vec<Value> = res
                    .values
                    .iter()
                    .map(|(k, v)| json!({ "name": k, "value": v.as_str() }))
                    .collect();
                values.insert(r.clone(), Value::Array(list));
            }
            Err(e) => return ipc::error(&format!("{r}: {e}")),
        }
    }
    json!({ "ok": true, "values": values })
}

/// Text to type into a window: its address and the value.
pub type TypeJob = (String, Zeroizing<String>);

/// Answers that need no window: status, the next fill step with a token, the next auto-type
/// step in the same window, and `run` commands the person always allows. None: show a window.
pub fn fast(s: Option<&Session>, ask: &crate::ipc::Ask) -> Option<(Value, Option<TypeJob>)> {
    use crate::ipc::Ask;
    match ask {
        Ask::Status => Some((
            json!({ "ok": true, "app": env!("CARGO_PKG_VERSION"), "locked": s.is_none(), "running": true }),
            None,
        )),
        Ask::Fill {
            origin,
            page,
            item_id,
            after,
            token,
            ..
        } => fill_without_picker(
            s?,
            origin,
            page,
            item_id.as_deref(),
            after.as_deref(),
            token.as_deref(),
        )
        .map(|v| (v, None)),
        Ask::AutoType { window } => {
            let m = window_memory(&window.address)?;
            let e = s?.entry(&m.item)?;
            let (step, more) = next_step(&e.data, &PageFields::default(), Some(&m.after))?;
            let value = step_value(&e.data, step)?;
            remember_window(&window.address, &m.item, step, more);
            Some((
                json!({ "ok": true, "step": step }),
                Some((window.address.clone(), value)),
            ))
        }
        Ask::Run { cwd, command, refs } => {
            let rule = crate::settings::RunRule {
                cwd: cwd.clone(),
                command: command.clone(),
                refs: refs.clone(),
            };
            let s = s?;
            crate::settings::run_allowed(&rule).then(|| (run_answer(s, refs), None))
        }
        Ask::PasskeyCreate { .. } | Ask::PasskeyGet { .. } => {
            crate::passkeys::fast(s, ask).map(|v| (v, None))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Field;
    use crate::vault::tests::login;

    #[test]
    fn steps_follow_the_page_and_the_item() {
        let mut d = login("A", "https://a.dev", "me", "pw");
        let all = PageFields {
            username: true,
            password: true,
            code: true,
        };
        assert_eq!(next_step(&d, &all, None), Some(("username", true)));
        assert_eq!(
            next_step(&d, &all, Some("username")),
            Some(("password", false))
        );
        assert_eq!(next_step(&d, &all, Some("password")), None);
        let pw_only = PageFields {
            username: false,
            password: true,
            code: false,
        };
        assert_eq!(next_step(&d, &pw_only, None), Some(("password", false)));
        d.fields
            .push(Field::new("totp", "Code", "totp", "JBSWY3DPEHPK3PXP"));
        assert_eq!(
            next_step(&d, &all, Some("username")),
            Some(("password", true))
        );
        let none = PageFields::default();
        assert_eq!(
            next_step(&d, &none, Some("password")),
            Some(("code", false))
        );
    }

    #[test]
    fn tokens_work_once_for_their_item() {
        // SAFETY: only this test reads the socket path.
        unsafe {
            std::env::set_var(
                "SOROI_SECRETS_SOCKET",
                std::env::temp_dir().join(format!("ss-test-{}.sock", std::process::id())),
            )
        };
        let t = issue_token("item", "https://a.dev");
        assert!(!take_token(&t, "other", "https://a.dev"));
        let t = issue_token("item", "https://a.dev");
        assert!(take_token(&t, "item", "https://a.dev"));
        assert!(!take_token(&t, "item", "https://a.dev"));
        let _ = std::fs::remove_file(memory_path());
    }
}
