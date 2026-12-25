//! The Soroi Secrets `e2e.*` API: tRPC over HTTP with superjson bodies. Every request carries the
//! desktop API token (`sv_…`, bound to one workspace) as `Authorization: Bearer`. The server sees
//! only ciphertext and public keys.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::model::VersionRow;
use crate::store::Member;

pub const DEFAULT_SERVER: &str = "https://secrets.soroi.dev";

#[derive(Clone, Debug, PartialEq)]
pub enum ApiError {
    /// The token is wrong, expired or revoked, or the device was removed.
    Unauthorized(String),
    Network(String),
    Server(String),
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiError::Unauthorized(m) => write!(f, "{m}"),
            ApiError::Network(e) => write!(f, "No connection: {e}"),
            ApiError::Server(e) => write!(f, "{e}"),
        }
    }
}

pub type Result<T> = std::result::Result<T, ApiError>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerAccount {
    #[serde(default, skip_serializing)]
    pub account_id: String,
    pub salt: String,
    pub enc_public: String,
    pub sig_public: String,
    pub key_bundle_sig: String,
    pub keyset: String,
    pub recovery_keyset: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kem_public: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kem_sig: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PulledKey {
    pub key_version: u32,
    pub inbox_public: String,
    pub inbox_private: String,
    pub previous_key: Option<String>,
    pub my_grant: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PulledItem {
    pub id: String,
    pub version: u32,
    pub key_version: u32,
    pub blob: String,
    pub source: String,
    pub created_by: String,
    pub created_at: String,
    pub updated_by: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
    pub value_changed_at: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PulledVault {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub can_edit: bool,
    /// None: a project still sealed by the server.
    pub key_version: Option<u32>,
    #[serde(default)]
    pub rotate_due: bool,
    #[serde(default)]
    pub keys: Vec<PulledKey>,
    #[serde(default)]
    pub member_ids: Vec<String>,
    #[serde(default)]
    pub pending_members: Vec<Member>,
    #[serde(default)]
    pub items: Vec<PulledItem>,
    pub cursor: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PushItem {
    pub id: String,
    pub vault_id: String,
    pub base_version: u32,
    pub key_version: u32,
    pub blob: String,
    pub value_changed: bool,
    pub deleted: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Pushed {
    Accepted(u32),
    Conflict(String),
    Rejected(String),
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RotateItem {
    pub id: String,
    pub base_version: u32,
    pub blob: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rotate {
    pub vault_id: String,
    pub key_version: u32,
    pub inbox_public: String,
    pub inbox_kem_public: String,
    pub inbox_private: String,
    pub previous_key: String,
    pub grants: Vec<Grant>,
    pub items: Vec<RotateItem>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Grant {
    pub user_id: String,
    pub sealed: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewVault {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub inbox_public: String,
    pub inbox_kem_public: String,
    pub inbox_private: String,
    pub my_grant: String,
}

/// This person's copy of a vault key, sealed again with ML-KEM.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpgradeKey {
    pub vault_id: String,
    pub key_version: u32,
    pub my_grant: String,
    pub inbox_kem_public: String,
}

/// The calls sync and the relay need. Tests use an in-memory server.
pub trait Remote {
    /// The Soroi user id of the token's owner.
    fn me(&self) -> Result<String>;
    fn account_get(&self) -> Result<Option<ServerAccount>>;
    fn account_create(&self, a: &ServerAccount) -> Result<()>;
    fn account_update_keyset(&self, keyset: &str, recovery_keyset: Option<&str>) -> Result<()>;
    /// False: another device in use has an app that cannot open `s2.` boxes yet.
    fn add_kem(&self, kem_public: &str, kem_sig: &str) -> Result<bool>;
    fn people_keys(&self, user_ids: &[String]) -> Result<Vec<Member>>;
    fn pull(&self, cursors: &BTreeMap<String, u64>) -> Result<Vec<PulledVault>>;
    fn push(
        &self,
        items: &[PushItem],
        relay_request: Option<&str>,
    ) -> Result<Vec<(String, Pushed)>>;
    fn vault_create(&self, v: &NewVault) -> Result<()>;
    fn grant_keys(&self, vault_id: &str, key_version: u32, grants: &[Grant]) -> Result<u32>;
    fn upgrade_key(&self, u: &UpgradeKey) -> Result<()>;
    fn rotate(&self, r: &Rotate) -> Result<()>;
    fn history(&self, item_id: &str) -> Result<Vec<VersionRow>>;
}

#[derive(Clone)]
pub struct Api {
    base: String,
    token: String,
    agent: ureq::Agent,
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Reads a tRPC response: `{ result: { data: { json } } }` or `{ error: { json: { message, data: { code } } } }`.
fn trpc_result(status: u16, body: &str) -> Result<Value> {
    let v: Value = serde_json::from_str(body)
        .map_err(|_| ApiError::Server(format!("The server answered {status}.")))?;
    if let Some(err) = v.get("error") {
        let err = err.get("json").unwrap_or(err);
        let message = err["message"]
            .as_str()
            .unwrap_or("The request failed.")
            .to_string();
        if err["data"]["code"] == "UNAUTHORIZED" || status == 401 {
            return Err(ApiError::Unauthorized(message));
        }
        return Err(ApiError::Server(message));
    }
    if status == 401 {
        return Err(ApiError::Unauthorized("Connect Soroi again.".into()));
    }
    Ok(v["result"]["data"]["json"].clone())
}

fn parse<T: serde::de::DeserializeOwned>(v: Value) -> Result<T> {
    serde_json::from_value(v).map_err(|e| ApiError::Server(format!("Unexpected answer: {e}")))
}

impl Api {
    pub fn new(base: &str, token: &str) -> Api {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(60)))
            .http_status_as_error(false)
            .build();
        Api {
            base: base.trim_end_matches('/').to_string(),
            token: token.to_string(),
            agent: ureq::Agent::new_with_config(config),
        }
    }

    fn query(&self, path: &str, input: Option<Value>) -> Result<Value> {
        let mut url = format!("{}/api/trpc/{path}", self.base);
        if let Some(input) = input {
            url.push_str("?input=");
            url.push_str(&percent_encode(&json!({ "json": input }).to_string()));
        }
        let mut resp = self
            .agent
            .get(&url)
            .header("Authorization", format!("Bearer {}", self.token))
            .call()
            .map_err(|e| ApiError::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        let body = resp
            .body_mut()
            .with_config()
            .limit(256 * 1024 * 1024)
            .read_to_string()
            .map_err(|e| ApiError::Network(e.to_string()))?;
        trpc_result(status, &body)
    }

    fn mutate(&self, path: &str, input: Value) -> Result<Value> {
        let url = format!("{}/api/trpc/{path}", self.base);
        let mut resp = self
            .agent
            .post(&url)
            .header("Authorization", format!("Bearer {}", self.token))
            .header("Content-Type", "application/json")
            .send(json!({ "json": input }).to_string())
            .map_err(|e| ApiError::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        let body = resp
            .body_mut()
            .with_config()
            .limit(64 * 1024 * 1024)
            .read_to_string()
            .map_err(|e| ApiError::Network(e.to_string()))?;
        trpc_result(status, &body)
    }

    pub fn register_device(&self, device_id: &str, name: &str, device_public: &str) -> Result<()> {
        let platform = if cfg!(target_os = "macos") {
            "macos"
        } else {
            "linux"
        };
        self.mutate(
            "e2e.devices.register",
            json!({ "deviceId": device_id, "name": name, "platform": platform, "devicePublic": device_public }),
        )
        .map(|_| ())
    }

    pub fn relay_respond(
        &self,
        request_id: &str,
        output: Option<Value>,
        error: Option<&str>,
    ) -> Result<()> {
        let mut input = json!({ "requestId": request_id });
        match error {
            Some(e) => input["error"] = json!(e),
            None => input["output"] = output.unwrap_or(Value::Null),
        }
        self.mutate("e2e.relay.respond", input).map(|_| ())
    }

    /// The open relay stream. The caller reads server-sent events from it.
    pub fn relay_listen(&self) -> Result<ureq::http::Response<ureq::Body>> {
        let config = ureq::Agent::config_builder()
            .timeout_global(None)
            .timeout_recv_body(Some(Duration::from_secs(90)))
            .http_status_as_error(false)
            .build();
        let resp = ureq::Agent::new_with_config(config)
            .get(&format!("{}/api/relay/listen", self.base))
            .header("Authorization", format!("Bearer {}", self.token))
            .header("Accept", "text/event-stream")
            .call()
            .map_err(|e| ApiError::Network(e.to_string()))?;
        match resp.status().as_u16() {
            200 => Ok(resp),
            401 | 403 => Err(ApiError::Unauthorized("Connect Soroi again.".into())),
            s => Err(ApiError::Server(format!("The relay answered {s}."))),
        }
    }
}

impl Remote for Api {
    fn me(&self) -> Result<String> {
        let v = self.query("people.list", None)?;
        v["meId"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| ApiError::Server("The server sent no user id.".into()))
    }

    fn account_get(&self) -> Result<Option<ServerAccount>> {
        let v = self.query("e2e.account.get", None)?;
        if v.is_null() {
            return Ok(None);
        }
        parse(v).map(Some)
    }

    fn account_create(&self, a: &ServerAccount) -> Result<()> {
        self.mutate("e2e.account.create", json!(a)).map(|_| ())
    }

    fn account_update_keyset(&self, keyset: &str, recovery_keyset: Option<&str>) -> Result<()> {
        let mut input = json!({ "keyset": keyset });
        if let Some(r) = recovery_keyset {
            input["recoveryKeyset"] = json!(r);
        }
        self.mutate("e2e.account.updateKeyset", input).map(|_| ())
    }

    fn add_kem(&self, kem_public: &str, kem_sig: &str) -> Result<bool> {
        let v = self.mutate(
            "e2e.account.addKem",
            json!({ "kemPublic": kem_public, "kemSig": kem_sig }),
        )?;
        Ok(v["ok"] == true)
    }

    fn people_keys(&self, user_ids: &[String]) -> Result<Vec<Member>> {
        parse(self.query("e2e.people.keys", Some(json!({ "userIds": user_ids })))?)
    }

    fn pull(&self, cursors: &BTreeMap<String, u64>) -> Result<Vec<PulledVault>> {
        let v = self.query("e2e.sync.pull", Some(json!({ "cursors": cursors })))?;
        parse(v["vaults"].clone())
    }

    fn push(
        &self,
        items: &[PushItem],
        relay_request: Option<&str>,
    ) -> Result<Vec<(String, Pushed)>> {
        let mut input = json!({ "items": items });
        if let Some(r) = relay_request {
            input["relayRequestId"] = json!(r);
        }
        let v = self.mutate("e2e.sync.push", input)?;
        Ok(v["results"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .map(|r| {
                let id = r["id"].as_str().unwrap_or_default().to_string();
                let reason = r["reason"].as_str().unwrap_or_default().to_string();
                let out = match r["status"].as_str() {
                    Some("accepted") => Pushed::Accepted(r["version"].as_u64().unwrap_or(0) as u32),
                    Some("conflict") => Pushed::Conflict(reason),
                    _ => Pushed::Rejected(reason),
                };
                (id, out)
            })
            .collect())
    }

    fn vault_create(&self, v: &NewVault) -> Result<()> {
        self.mutate("e2e.vaults.create", json!(v)).map(|_| ())
    }

    fn grant_keys(&self, vault_id: &str, key_version: u32, grants: &[Grant]) -> Result<u32> {
        let v = self.mutate(
            "e2e.vaults.grantKeys",
            json!({ "vaultId": vault_id, "keyVersion": key_version, "grants": grants }),
        )?;
        Ok(v["granted"].as_u64().unwrap_or(0) as u32)
    }

    fn upgrade_key(&self, u: &UpgradeKey) -> Result<()> {
        self.mutate("e2e.vaults.upgradeKey", json!(u)).map(|_| ())
    }

    fn rotate(&self, r: &Rotate) -> Result<()> {
        self.mutate("e2e.vaults.rotate", json!(r)).map(|_| ())
    }

    fn history(&self, item_id: &str) -> Result<Vec<VersionRow>> {
        let v = self.query("e2e.items.history", Some(json!({ "itemId": item_id })))?;
        Ok(v.as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .map(|r| VersionRow {
                item_id: item_id.to_string(),
                version: r["version"].as_u64().unwrap_or(0) as u32,
                key_version: r["keyVersion"].as_u64().unwrap_or(0) as u32,
                blob: r["blob"].as_str().unwrap_or_default().to_string(),
                updated_at: r["updatedAt"].as_str().unwrap_or_default().to_string(),
                updated_by: r["updatedBy"].as_str().unwrap_or_default().to_string(),
                source: r["source"].as_str().unwrap_or_default().to_string(),
                deleted: r["deleted"].as_bool().unwrap_or(false),
                value_changed: r["valueChanged"].as_bool().unwrap_or(false),
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trpc_answers_and_errors() {
        let ok = trpc_result(200, r#"{"result":{"data":{"json":{"meId":"u1"}}}}"#).unwrap();
        assert_eq!(ok["meId"], "u1");
        let denied = trpc_result(
            401,
            r#"{"error":{"json":{"message":"This device was removed. Connect it again.","data":{"code":"UNAUTHORIZED"}}}}"#,
        );
        assert_eq!(
            denied,
            Err(ApiError::Unauthorized(
                "This device was removed. Connect it again.".into()
            ))
        );
        let bad = trpc_result(
            409,
            r#"{"error":{"json":{"message":"Your vault keys already exist.","data":{"code":"CONFLICT"}}}}"#,
        );
        assert_eq!(
            bad,
            Err(ApiError::Server("Your vault keys already exist.".into()))
        );
    }

    #[test]
    fn pull_payload_parses() {
        let v: Vec<PulledVault> = serde_json::from_str(
            r#"[{"id":"v","kind":"team","name":"Ops","canEdit":true,"keyVersion":2,"rotateDue":false,
            "keys":[{"keyVersion":1,"inboxPublic":"a","inboxPrivate":"x1.b","previousKey":null,"myGrant":null},
                    {"keyVersion":2,"inboxPublic":"c","inboxPrivate":"x1.d","previousKey":"x1.e","myGrant":"s1.f"}],
            "memberIds":["u1"],"pendingMembers":[],
            "items":[{"id":"i","version":3,"keyVersion":2,"blob":"x1.g","source":"user","createdBy":"u1",
            "createdAt":"2026-12-06T10:00:00.000Z","updatedBy":"u1","updatedAt":"2026-12-06T10:00:00.000Z",
            "deletedAt":null,"valueChangedAt":"2026-12-06T10:00:00.000Z"}],"cursor":17},
            {"id":"w","kind":"team","name":"Old","canEdit":false,"keyVersion":null,"rotateDue":false,"keys":[],
            "memberIds":[],"pendingMembers":[],"items":[],"cursor":0}]"#,
        )
        .unwrap();
        assert_eq!(v[0].keys[1].previous_key.as_deref(), Some("x1.e"));
        assert_eq!(v[0].items[0].version, 3);
        assert_eq!(v[1].key_version, None);
    }
}
