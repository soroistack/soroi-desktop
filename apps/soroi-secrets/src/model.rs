//! The item box JSON (SPEC.md "Item box") and the rows of the local copy, as the server keeps them.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zeroize::Zeroize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Login,
    ApiKey,
    Env,
    Note,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Login, Kind::ApiKey, Kind::Env, Kind::Note];

    pub fn key(self) -> &'static str {
        match self {
            Kind::Login => "login",
            Kind::ApiKey => "api_key",
            Kind::Env => "env",
            Kind::Note => "note",
        }
    }

    pub fn from_key(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.key() == s)
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Login => "Login",
            Kind::ApiKey => "API key",
            Kind::Env => "Env file",
            Kind::Note => "Note",
        }
    }

    /// The kind's main field, as in the web app: what `secret://<vault>/<item>` gives.
    pub fn main_field(self) -> (&'static str, &'static str) {
        match self {
            Kind::Login => ("password", "Password"),
            Kind::ApiKey => ("key", "Key"),
            Kind::Env => ("env", "Contents"),
            Kind::Note => ("text", "Text"),
        }
    }

    pub fn plural(self) -> &'static str {
        match self {
            Kind::Login => "Logins",
            Kind::ApiKey => "API keys",
            Kind::Env => "Env files",
            Kind::Note => "Notes",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Field {
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(rename = "type", default = "text_type")]
    pub kind: String,
    #[serde(default)]
    pub value: String,
    /// Keys from newer clients. Kept on rewrite.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn text_type() -> String {
    "text".into()
}

impl Field {
    pub fn new(id: &str, label: &str, kind: &str, value: &str) -> Field {
        Field {
            id: id.into(),
            label: label.into(),
            kind: kind.into(),
            value: value.into(),
            extra: Map::new(),
        }
    }

    pub fn is_secret(&self) -> bool {
        matches!(self.kind.as_str(), "secret" | "totp")
    }
}

impl Drop for Field {
    fn drop(&mut self) {
        self.value.zeroize();
    }
}

/// A WebAuthn passkey in a login item (SPEC.md "Passkeys").
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Passkey {
    pub credential_id: String,
    pub rp_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rp_name: Option<String>,
    #[serde(default)]
    pub user_handle: String,
    #[serde(default)]
    pub user_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_display_name: Option<String>,
    /// PKCS#8, base64url.
    pub private_key: String,
    #[serde(default = "es256")]
    pub algorithm: i64,
    #[serde(default)]
    pub sign_count: u32,
    #[serde(default)]
    pub created_at: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn es256() -> i64 {
    soroi_secrets_crypto::passkey::ES256
}

impl Drop for Passkey {
    fn drop(&mut self) {
        self.private_key.zeroize();
    }
}

impl Passkey {
    /// The name the pickers show: the account on the site.
    pub fn label(&self) -> &str {
        self.user_display_name
            .as_deref()
            .filter(|n| !n.is_empty())
            .unwrap_or(&self.user_name)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ItemData {
    pub kind: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub urls: Vec<String>,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub fields: Vec<Field>,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub passkeys: Vec<Passkey>,
    /// Keys from newer clients. Kept on rewrite, so this app never drops their data.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Drop for ItemData {
    fn drop(&mut self) {
        self.notes.zeroize();
    }
}

impl ItemData {
    pub fn new(kind: Kind) -> ItemData {
        let (id, label) = kind.main_field();
        let fields = vec![Field::new(id, label, "secret", "")];
        ItemData {
            kind: kind.key().into(),
            name: String::new(),
            urls: vec![],
            username: String::new(),
            fields,
            notes: String::new(),
            tags: vec![],
            passkeys: vec![],
            extra: Map::new(),
        }
    }

    pub fn kind(&self) -> Option<Kind> {
        Kind::from_key(&self.kind)
    }

    pub fn field(&self, id: &str) -> Option<&Field> {
        self.fields.iter().find(|f| f.id == id)
    }

    pub fn password(&self) -> Option<&str> {
        self.field("password")
            .or_else(|| self.field("key"))
            .map(|f| f.value.as_str())
            .filter(|v| !v.is_empty())
    }

    /// The first TOTP field with a value.
    pub fn totp(&self) -> Option<&str> {
        self.fields
            .iter()
            .find(|f| f.kind == "totp" && !f.value.is_empty())
            .map(|f| f.value.as_str())
    }

    /// True when a secret value differs. Drives `valueChangedAt` and the rotation list.
    pub fn secrets_differ(&self, other: &ItemData) -> bool {
        let secrets = |d: &ItemData| -> Vec<(String, String)> {
            d.fields
                .iter()
                .filter(|f| f.is_secret())
                .map(|f| (f.id.clone(), f.value.clone()))
                .collect()
        };
        let keys = |d: &ItemData| -> Vec<(String, String)> {
            d.passkeys
                .iter()
                .map(|p| (p.credential_id.clone(), p.private_key.clone()))
                .collect()
        };
        let (mut a, mut b) = (secrets(self), secrets(other));
        a.sort();
        b.sort();
        let (mut ka, mut kb) = (keys(self), keys(other));
        ka.sort();
        kb.sort();
        let differ = a != b || ka != kb;
        for (_, v) in ka.iter_mut().chain(kb.iter_mut()) {
            v.zeroize();
        }
        for (_, v) in a.iter_mut().chain(b.iter_mut()) {
            v.zeroize();
        }
        differ
    }

    pub fn to_json(&self) -> zeroize::Zeroizing<String> {
        zeroize::Zeroizing::new(serde_json::to_string(self).expect("item serializes"))
    }

    /// The first site, for the list and the picker.
    pub fn site(&self) -> Option<String> {
        self.urls.iter().find_map(|u| origin(u)).map(|o| {
            o.split_once("://")
                .map_or(o.clone(), |(_, h)| h.to_string())
        })
    }

    pub fn matches_origin(&self, wanted: &str) -> bool {
        let Some(wanted) = origin(wanted) else {
            return false;
        };
        self.urls
            .iter()
            .any(|u| origin(u).as_deref() == Some(wanted.as_str()))
    }
}

/// `scheme://host[:port]` in lower case, default ports dropped. A bare host counts as https.
/// None for anything that is not http or https.
pub fn origin(url: &str) -> Option<String> {
    let url = url.trim();
    if url.is_empty() {
        return None;
    }
    let (scheme, rest) = match url.split_once("://") {
        Some((s, r)) => (s.to_ascii_lowercase(), r),
        None => ("https".to_string(), url),
    };
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, h)| h)
        .to_ascii_lowercase();
    if host_port.is_empty() {
        return None;
    }
    let default = if scheme == "https" { ":443" } else { ":80" };
    let host_port = host_port
        .strip_suffix(default)
        .unwrap_or(&host_port)
        .trim_end_matches('.')
        .to_string();
    Some(format!("{scheme}://{host_port}"))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultRow {
    pub id: String,
    pub kind: String,
    /// Plain: "Personal", or the team vault's name. Copies made before the spec change hold
    /// `sealSym(vaultKey, name, "vault-name:<vaultId>")`; `load_keys` still opens those.
    pub name: String,
    pub key_version: u32,
    pub inbox_public: String,
    pub inbox_private: String,
    /// The key chain: key n-1 sealed with key n, as `previousKey` of key n in the pull.
    #[serde(default)]
    pub history: Vec<KeyHistoryRow>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyHistoryRow {
    pub key_version: u32,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrantRow {
    pub vault_id: String,
    pub user_id: String,
    pub key_version: u32,
    pub role: String,
    /// `sealTo(member.encPublic, vaultKey, "vault-key:<vaultId>:<keyVersion>")`.
    pub grant: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemRow {
    pub id: String,
    pub vault_id: String,
    pub version: u32,
    pub key_version: u32,
    pub created_at: String,
    pub created_by: String,
    pub updated_at: String,
    pub updated_by: String,
    pub source: String,
    pub deleted_at: Option<String>,
    pub value_changed_at: String,
    pub blob: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionRow {
    pub item_id: String,
    pub version: u32,
    pub key_version: u32,
    pub blob: String,
    pub updated_at: String,
    pub updated_by: String,
    pub source: String,
    #[serde(default)]
    pub deleted: bool,
    #[serde(default)]
    pub value_changed: bool,
}

pub fn item_context(vault_id: &str, item_id: &str, version: u32) -> String {
    format!("item:{vault_id}:{item_id}:{version}")
}

/// UTC like JavaScript's `toISOString`, so rows from both sides compare as text.
pub fn now_iso() -> String {
    chrono::Utc::now()
        .format("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}

pub fn parse_iso(s: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    chrono::DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|d| d.with_timezone(&chrono::Utc))
}

/// A UUID v7: time-ordered, made on the client as the spec asks.
pub fn new_id() -> String {
    let mut b: [u8; 16] = soroi_secrets_crypto::random().expect("system random");
    let ms = chrono::Utc::now().timestamp_millis() as u64;
    b[..6].copy_from_slice(&ms.to_be_bytes()[2..]);
    b[6] = 0x70 | (b[6] & 0x0f);
    b[8] = 0x80 | (b[8] & 0x3f);
    let h = data_encoding::HEXLOWER.encode(&b);
    format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origins_match_exactly() {
        assert_eq!(
            origin("https://GitHub.com/login?x=1").as_deref(),
            Some("https://github.com")
        );
        assert_eq!(origin("github.com").as_deref(), Some("https://github.com"));
        assert_eq!(
            origin("http://localhost:8080/a").as_deref(),
            Some("http://localhost:8080")
        );
        assert_eq!(
            origin("https://x.dev:443").as_deref(),
            Some("https://x.dev")
        );
        assert_eq!(origin("ftp://x.dev"), None);
        let mut d = ItemData::new(Kind::Login);
        d.urls = vec!["https://github.com".into()];
        assert!(d.matches_origin("https://github.com"));
        assert!(!d.matches_origin("https://gist.github.com"));
        assert!(!d.matches_origin("http://github.com"));
        assert!(!d.matches_origin("https://github.com.evil.dev"));
    }

    #[test]
    fn unknown_keys_survive_a_rewrite() {
        let json = r#"{"kind":"login","name":"A","urls":[],"username":"","fields":[{"id":"password","label":"P","type":"secret","value":"x","strength":3}],"notes":"","tags":[],"cards":[1],"passkeys":[{"credentialId":"a","rpId":"x.dev","privateKey":"k","backupState":true}]}"#;
        let d: ItemData = serde_json::from_str(json).unwrap();
        assert_eq!(d.passkeys[0].rp_id, "x.dev");
        let back: Value = serde_json::from_str(&d.to_json()).unwrap();
        assert_eq!(back["cards"], serde_json::json!([1]));
        assert_eq!(back["passkeys"][0]["backupState"], true);
        assert_eq!(back["passkeys"][0]["algorithm"], -7);
        assert_eq!(back["fields"][0]["strength"], 3);
    }

    #[test]
    fn ids_are_v7() {
        let id = new_id();
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "7");
    }
}
