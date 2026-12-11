//! The Soroi PDF web API. Lists, renames and deletes go through tRPC with superjson bodies; the
//! bytes go through `/api/content/<id>` and `PUT /api/upload`. Every request carries the desktop
//! API token (`pf_…`, bound to one workspace) as `Authorization: Bearer`.

use std::time::Duration;

use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq)]
pub enum ApiError {
    /// The token is wrong, expired or revoked. The app asks the person to connect again.
    Unauthorized,
    Network(String),
    Server(String),
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiError::Unauthorized => write!(f, "Connect again in Settings."),
            ApiError::Network(e) => write!(f, "No connection: {e}"),
            ApiError::Server(e) => write!(f, "{e}"),
        }
    }
}

pub type Result<T> = std::result::Result<T, ApiError>;

/// A PDF in the server's list.
#[derive(Clone, Debug, PartialEq)]
pub struct Summary {
    pub id: String,
    pub name: String,
    pub pages: u32,
    pub updated_at: String,
}

/// What a save did: saved with the new `updatedAt`, or refused because the server copy changed.
#[derive(Clone, Debug, PartialEq)]
pub enum Put {
    Saved(String),
    Conflict,
}

/// The calls sync needs. Tests use an in-memory server.
pub trait Remote {
    fn list(&self) -> Result<Vec<Summary>>;
    fn get(&self, id: &str) -> Result<Vec<u8>>;
    /// Adds a PDF with this id, or saves over it when `replace` names the `updatedAt` it is based on.
    fn put(&self, id: &str, name: &str, bytes: &[u8], replace: Option<&str>) -> Result<Put>;
    fn rename(&self, id: &str, name: &str) -> Result<String>;
    fn delete(&self, id: &str) -> Result<()>;
}

#[derive(Clone)]
pub struct Api {
    base: String,
    token: String,
    agent: ureq::Agent,
}

pub fn percent_encode(s: &str) -> String {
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

/// The server's error text from `{ message }` or a tRPC error body.
fn message(status: u16, body: &str) -> ApiError {
    if status == 401 {
        return ApiError::Unauthorized;
    }
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let err = v.get("error").map(|e| e.get("json").unwrap_or(e)).unwrap_or(&v);
    if err["data"]["code"] == "UNAUTHORIZED" {
        return ApiError::Unauthorized;
    }
    ApiError::Server(err["message"].as_str().map_or_else(|| format!("The server answered {status}."), str::to_string))
}

/// Reads a tRPC response: `{ result: { data: { json } } }`.
fn trpc_result(status: u16, body: &str) -> Result<Value> {
    let v: Value = serde_json::from_str(body).map_err(|_| message(status, body))?;
    if v.get("error").is_some() || status >= 400 {
        return Err(message(status, body));
    }
    Ok(v["result"]["data"]["json"].clone())
}

pub fn summaries(v: &Value) -> Vec<Summary> {
    v["pdfs"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|r| Summary {
            id: r["id"].as_str().unwrap_or("").to_string(),
            name: r["name"].as_str().unwrap_or("Untitled.pdf").to_string(),
            pages: r["pageCount"].as_u64().unwrap_or(0) as u32,
            updated_at: r["updatedAt"].as_str().unwrap_or("").to_string(),
        })
        .collect()
}

impl Api {
    pub fn new(base: &str, token: &str) -> Api {
        let config = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(120))).http_status_as_error(false).build();
        Api { base: base.trim_end_matches('/').to_string(), token: token.to_string(), agent: ureq::Agent::new_with_config(config) }
    }

    fn auth(&self) -> String {
        format!("Bearer {}", self.token)
    }

    fn query(&self, path: &str) -> Result<Value> {
        let url = format!("{}/api/trpc/{path}", self.base);
        let mut resp = self.agent.get(&url).header("Authorization", self.auth()).call().map_err(|e| ApiError::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        let body = resp.body_mut().with_config().limit(32 * 1024 * 1024).read_to_string().map_err(|e| ApiError::Network(e.to_string()))?;
        trpc_result(status, &body)
    }

    fn mutate(&self, path: &str, input: Value) -> Result<Value> {
        let url = format!("{}/api/trpc/{path}", self.base);
        let mut resp = self
            .agent
            .post(&url)
            .header("Authorization", self.auth())
            .header("Content-Type", "application/json")
            .send(json!({ "json": input }).to_string())
            .map_err(|e| ApiError::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        let body = resp.body_mut().read_to_string().map_err(|e| ApiError::Network(e.to_string()))?;
        trpc_result(status, &body)
    }
}

pub fn viewer_url(server: &str, id: &str) -> String {
    format!("{}/p/{id}", server.trim_end_matches('/'))
}

impl Remote for Api {
    fn list(&self) -> Result<Vec<Summary>> {
        Ok(summaries(&self.query("pdfs.list")?))
    }

    fn get(&self, id: &str) -> Result<Vec<u8>> {
        let url = format!("{}/api/content/{}", self.base, percent_encode(id));
        let mut resp = self.agent.get(&url).header("Authorization", self.auth()).call().map_err(|e| ApiError::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        if status != 200 {
            let body = resp.body_mut().read_to_string().unwrap_or_default();
            return Err(if status == 404 { ApiError::Server("The PDF is gone from the server.".into()) } else { message(status, &body) });
        }
        resp.body_mut().with_config().limit(1024 * 1024 * 1024).read_to_vec().map_err(|e| ApiError::Network(e.to_string()))
    }

    fn put(&self, id: &str, name: &str, bytes: &[u8], replace: Option<&str>) -> Result<Put> {
        let query = match replace {
            Some(base) => format!("replace={}&base={}", percent_encode(id), percent_encode(base)),
            None => format!("id={}&name={}", percent_encode(id), percent_encode(name)),
        };
        let url = format!("{}/api/upload?{query}", self.base);
        let mut resp = self
            .agent
            .put(&url)
            .header("Authorization", self.auth())
            .header("Content-Type", "application/pdf")
            .send(bytes)
            .map_err(|e| ApiError::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        let body = resp.body_mut().read_to_string().map_err(|e| ApiError::Network(e.to_string()))?;
        if status == 409 {
            return Ok(Put::Conflict);
        }
        if status != 200 {
            return Err(message(status, &body));
        }
        let v: Value = serde_json::from_str(&body).map_err(|_| message(status, &body))?;
        Ok(Put::Saved(v["updatedAt"].as_str().unwrap_or("").to_string()))
    }

    fn rename(&self, id: &str, name: &str) -> Result<String> {
        let v = self.mutate("pdfs.rename", json!({ "id": id, "name": name }))?;
        Ok(v["updatedAt"].as_str().unwrap_or("").to_string())
    }

    fn delete(&self, id: &str) -> Result<()> {
        self.mutate("pdfs.delete", json!({ "id": id })).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_list_and_errors() {
        let body = r#"{"result":{"data":{"json":{"pdfs":[{"id":"a","name":"Lease.pdf","size":7106,"pageCount":6,"updatedAt":"2026-12-10T21:32:00.000Z"}],"usage":{}}}}}"#;
        let list = summaries(&trpc_result(200, body).unwrap());
        assert_eq!(list, vec![Summary { id: "a".into(), name: "Lease.pdf".into(), pages: 6, updated_at: "2026-12-10T21:32:00.000Z".into() }]);
        let err = r#"{"error":{"json":{"message":"No such PDF.","data":{"code":"NOT_FOUND"}}}}"#;
        assert_eq!(trpc_result(404, err), Err(ApiError::Server("No such PDF.".into())));
        assert_eq!(trpc_result(401, ""), Err(ApiError::Unauthorized));
        assert_eq!(message(413, r#"{"message":"PDFs can be up to 100 MB."}"#), ApiError::Server("PDFs can be up to 100 MB.".into()));
    }
}
