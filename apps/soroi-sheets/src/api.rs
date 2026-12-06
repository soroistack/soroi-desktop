//! The Soroi Sheets web API: tRPC over HTTP with superjson bodies. Every request carries the desktop
//! API token (`ss_…`, bound to one workspace) as `Authorization: Bearer`.

use std::time::Duration;

use serde_json::{Value, json};

use crate::model::{SyncState, Tab, Workbook};
use crate::store::cells_of;

#[derive(Clone, Debug, PartialEq)]
pub enum ApiError {
    /// The token is wrong, expired or revoked. The app asks the person to sign in again.
    Unauthorized,
    Network(String),
    Server(String),
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiError::Unauthorized => write!(f, "Sign in again."),
            ApiError::Network(e) => write!(f, "No connection: {e}"),
            ApiError::Server(e) => write!(f, "{e}"),
        }
    }
}

pub type Result<T> = std::result::Result<T, ApiError>;

/// A sheet in the server's list.
#[derive(Clone, Debug, PartialEq)]
pub struct Summary {
    pub id: String,
    pub updated_at: String,
}

/// What a put did: saved with the new `updatedAt`, or refused because the server copy changed.
#[derive(Clone, Debug, PartialEq)]
pub enum Put {
    Saved(String),
    Conflict,
}

/// The calls sync needs. Tests use an in-memory server.
pub trait Remote {
    fn list(&self) -> Result<Vec<Summary>>;
    fn get(&self, id: &str) -> Result<Workbook>;
    fn put(&self, wb: &Workbook, base: Option<&str>) -> Result<Put>;
    fn delete(&self, id: &str) -> Result<()>;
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
    let v: Value = serde_json::from_str(body).map_err(|_| ApiError::Server(format!("The server answered {status}.")))?;
    if let Some(err) = v.get("error") {
        let err = err.get("json").unwrap_or(err);
        if err["data"]["code"] == "UNAUTHORIZED" {
            return Err(ApiError::Unauthorized);
        }
        return Err(ApiError::Server(err["message"].as_str().unwrap_or("The request failed.").to_string()));
    }
    Ok(v["result"]["data"]["json"].clone())
}

/// The server's workbook as a workbook here, already in sync.
pub fn workbook_of(v: &Value) -> Workbook {
    let s = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_string();
    Workbook {
        id: s(v, "id"),
        title: s(v, "title"),
        tabs: v["tabs"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .map(|t| Tab {
                id: s(t, "id"),
                name: s(t, "name"),
                col_widths: t["colWidths"]
                    .as_object()
                    .map(|m| m.iter().filter_map(|(c, w)| Some((c.parse().ok()?, w.as_f64()? as f32))).collect())
                    .unwrap_or_default(),
                cells: cells_of(&t["cells"]),
            })
            .collect(),
        updated: crate::model::ms_of_iso(&s(v, "updatedAt")).unwrap_or_else(crate::model::now_ms),
        rev: 0,
        sync: SyncState { base: Some(s(v, "updatedAt")), dirty: false },
        share_id: v["shareId"].as_str().map(str::to_string),
    }
}

pub fn put_input(wb: &Workbook, base: Option<&str>) -> Value {
    json!({
        "id": wb.id,
        "title": wb.title,
        "base": base,
        "tabs": wb.tabs.iter().map(|t| json!({
            "id": t.id,
            "name": t.name,
            "colWidths": t.col_widths.iter().map(|(c, w)| (c.to_string(), json!(w))).collect::<serde_json::Map<_, _>>(),
            "cells": t.cells.iter().map(|(&k, c)| {
                let mut o = crate::store::format_json(c);
                o["row"] = json!(crate::formula::address::key_row(k));
                o["col"] = json!(crate::formula::address::key_col(k));
                o["input"] = json!(c.input);
                o["bold"] = json!(c.bold);
                o
            }).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

impl Api {
    pub fn new(base: &str, token: &str) -> Api {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .http_status_as_error(false)
            .build();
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
        let body = resp.body_mut().read_to_string().map_err(|e| ApiError::Network(e.to_string()))?;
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
        let body = resp.body_mut().with_config().limit(64 * 1024 * 1024).read_to_string().map_err(|e| ApiError::Network(e.to_string()))?;
        trpc_result(status, &body)
    }
}

impl Api {
    /// Turns the public read-only link on or off. Returns the link's id while it is on.
    pub fn set_shared(&self, workbook_id: &str, shared: bool) -> Result<Option<String>> {
        let v = self.mutate("workbooks.setShared", json!({ "workbookId": workbook_id, "shared": shared }))?;
        Ok(v.as_str().map(str::to_string))
    }
}

pub fn share_url(server: &str, share_id: &str) -> String {
    format!("{}/v/{share_id}", server.trim_end_matches('/'))
}

impl Remote for Api {
    fn list(&self) -> Result<Vec<Summary>> {
        let v = self.query("workbooks.list", None)?;
        Ok(v.as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .map(|r| Summary {
                id: r["id"].as_str().unwrap_or("").to_string(),
                updated_at: r["updatedAt"].as_str().unwrap_or("").to_string(),
            })
            .collect())
    }

    fn get(&self, id: &str) -> Result<Workbook> {
        Ok(workbook_of(&self.query("workbooks.get", Some(json!({ "workbookId": id })))?))
    }

    fn put(&self, wb: &Workbook, base: Option<&str>) -> Result<Put> {
        let v = self.mutate("workbooks.put", put_input(wb, base))?;
        Ok(if v["ok"] == true { Put::Saved(v["updatedAt"].as_str().unwrap_or("").to_string()) } else { Put::Conflict })
    }

    fn delete(&self, id: &str) -> Result<()> {
        match self.mutate("workbooks.delete", json!({ "workbookId": id })) {
            Ok(_) => Ok(()),
            // Already gone on the server.
            Err(ApiError::Server(m)) if m.contains("not found") => Ok(()),
            Err(e) => Err(e),
        }
    }
}
