//! The Soroi Split web API: tRPC over HTTP with superjson bodies. Every request carries the desktop
//! API token (`sp_…`, bound to one workspace) as `Authorization: Bearer`.

use std::time::Duration;

use serde_json::{Value, json};

use crate::model::{Mutation, Pull};

/// `sync.push` takes at most this many writes at once.
pub const MAX_PUSH: usize = 100;

#[derive(Clone, Debug, PartialEq)]
pub enum ApiError {
    /// The token is wrong, expired or revoked. The app asks the person to sign in again.
    Unauthorized,
    Network(String),
    /// The server refused the request.
    Refused(String),
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiError::Unauthorized => write!(f, "Sign in again."),
            ApiError::Network(e) => write!(f, "No connection: {e}"),
            ApiError::Refused(e) => write!(f, "{e}"),
        }
    }
}

pub type Result<T> = std::result::Result<T, ApiError>;

/// What the server did with one write.
#[derive(Clone, Debug, PartialEq)]
pub enum Pushed {
    Ok,
    /// "conflict" or "rejected", with the reason to show. The app drops the write.
    Refused(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub user_id: String,
    pub name: String,
    pub email: String,
}

/// The calls sync needs. Tests use an in-memory server.
pub trait Remote: Send {
    fn pull(&self, cursor: Option<&str>) -> Result<Pull>;
    /// Results by write id, in order.
    fn push(&self, client_id: &str, writes: &[Mutation]) -> Result<Vec<(String, Pushed)>>;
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
    if status == 401 {
        return Err(ApiError::Unauthorized);
    }
    let v: Value = serde_json::from_str(body).map_err(|_| ApiError::Network(format!("the server answered {status}")))?;
    if let Some(err) = v.get("error") {
        let err = err.get("json").unwrap_or(err);
        let code = err["data"]["code"].as_str().unwrap_or("");
        if code == "UNAUTHORIZED" {
            return Err(ApiError::Unauthorized);
        }
        let message = err["message"].as_str().unwrap_or("The request failed.").to_string();
        // A server error may pass; the app tries again later.
        if status >= 500 || code == "INTERNAL_SERVER_ERROR" {
            return Err(ApiError::Network(message));
        }
        return Err(ApiError::Refused(message));
    }
    Ok(v["result"]["data"]["json"].clone())
}

pub fn results_of(v: &Value) -> Vec<(String, Pushed)> {
    v["results"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|r| {
            let id = r["id"].as_str().unwrap_or("").to_string();
            let outcome = match r["status"].as_str() {
                Some("ok") => Pushed::Ok,
                _ => Pushed::Refused(r["message"].as_str().unwrap_or("The server refused it.").to_string()),
            };
            (id, outcome)
        })
        .collect()
}

impl Api {
    pub fn new(base: &str, token: &str) -> Api {
        let config = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(30))).http_status_as_error(false).build();
        Api { base: base.trim_end_matches('/').to_string(), token: token.to_string(), agent: ureq::Agent::new_with_config(config) }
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
        let body = resp.body_mut().with_config().limit(64 * 1024 * 1024).read_to_string().map_err(|e| ApiError::Network(e.to_string()))?;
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
        let body = resp.body_mut().read_to_string().map_err(|e| ApiError::Network(e.to_string()))?;
        trpc_result(status, &body)
    }

    /// The workspace members, to link people to accounts.
    pub fn members(&self) -> Result<Vec<Member>> {
        let v = self.query("groups.members", None)?;
        let s = |r: &Value, k: &str| r[k].as_str().unwrap_or("").to_string();
        Ok(v.as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .map(|r| Member { user_id: s(r, "userId"), name: s(r, "name"), email: s(r, "email") })
            .collect())
    }
}

impl Remote for Api {
    fn pull(&self, cursor: Option<&str>) -> Result<Pull> {
        let v = self.query("sync.pull", Some(json!({ "cursor": cursor })))?;
        serde_json::from_value(v).map_err(|e| ApiError::Network(format!("unexpected answer: {e}")))
    }

    fn push(&self, client_id: &str, writes: &[Mutation]) -> Result<Vec<(String, Pushed)>> {
        let v = self.mutate("sync.push", json!({ "clientId": client_id, "mutations": writes }))?;
        Ok(results_of(&v))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_trpc_errors() {
        let body = r#"{"error":{"json":{"message":"Bad input","code":-32600,"data":{"code":"BAD_REQUEST"}}}}"#;
        assert_eq!(trpc_result(400, body).unwrap_err(), ApiError::Refused("Bad input".into()));
        assert_eq!(trpc_result(401, "").unwrap_err(), ApiError::Unauthorized);
        assert!(matches!(trpc_result(502, "<html>").unwrap_err(), ApiError::Network(_)));
    }

    #[test]
    fn reads_push_results() {
        let v: Value = serde_json::from_str(
            r#"{"results":[{"id":"a","status":"ok","value":{"id":"e","revision":2}},{"id":"b","status":"conflict","message":"Jaan changed this expense after you opened it."}]}"#,
        )
        .unwrap();
        let r = results_of(&v);
        assert_eq!(r[0], ("a".into(), Pushed::Ok));
        assert_eq!(r[1].1, Pushed::Refused("Jaan changed this expense after you opened it.".into()));
    }

    /// Runs against a Split dev server: SOROI_SPLIT_TEST_URL and SOROI_SPLIT_TEST_TOKEN.
    #[test]
    #[ignore]
    fn live_pull() {
        let api = Api::new(&std::env::var("SOROI_SPLIT_TEST_URL").unwrap(), &std::env::var("SOROI_SPLIT_TEST_TOKEN").unwrap());
        let p = api.pull(None).unwrap();
        assert!(p.full && !p.groups.is_empty());
        assert!(api.members().unwrap().iter().any(|m| !m.email.is_empty()));
    }
}
