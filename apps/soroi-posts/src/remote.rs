//! The social API of Soroi Posts: `GET /api/social` and `POST /api/social/<action>`. Every request carries the
//! desktop token (`po_…`, bound to one workspace) as `Authorization: Bearer`.

use std::time::Duration;

use serde_json::{Value, json};

use crate::account::Account;
use crate::model::State;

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
            ApiError::Unauthorized => write!(f, "Soroi Posts refused this computer. Connect again in Settings."),
            ApiError::Network(e) => write!(f, "No connection to Soroi Posts: {e}"),
            ApiError::Server(e) => write!(f, "{e}"),
        }
    }
}

#[derive(Clone)]
pub struct Api {
    base: String,
    token: String,
    agent: ureq::Agent,
}

impl Api {
    pub fn new(account: &Account) -> Api {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .http_status_as_error(false)
            .build()
            .into();
        Api { base: account.server.trim_end_matches('/').to_string(), token: account.token.clone(), agent }
    }

    /// With the computer's name, the web app shows that this computer is ready to work.
    pub fn state(&self, computer: Option<&str>) -> Result<State, ApiError> {
        let mut req = self
            .agent
            .get(format!("{}/api/social", self.base))
            .header("Authorization", format!("Bearer {}", self.token));
        if let Some(name) = computer {
            req = req.header("X-Computer", name);
        }
        read(req.call()).map(|v| State::parse(&v))
    }

    pub fn post(&self, action: &str, body: Value) -> Result<Value, ApiError> {
        let res = self
            .agent
            .post(format!("{}/api/social/{action}", self.base))
            .header("Authorization", format!("Bearer {}", self.token))
            .header("Content-Type", "application/json")
            .send(body.to_string());
        read(res)
    }

    /// The PNG file of a post.
    pub fn picture(&self, id: &str) -> Result<Vec<u8>, String> {
        let res = self
            .agent
            .get(format!("{}/api/social/picture/{id}", self.base))
            .header("Authorization", format!("Bearer {}", self.token))
            .call();
        let mut res = res.map_err(|e| ApiError::Network(e.to_string()).to_string())?;
        if res.status().as_u16() != 200 {
            return Err("The picture of this post is gone.".into());
        }
        res.body_mut().read_to_vec().map_err(|e| e.to_string())
    }

    pub fn finish_run(&self, run: &str, summary: &str, failed: bool) -> Result<Value, ApiError> {
        self.post("finish-run", json!({ "runId": run, "summary": summary, "failed": failed }))
    }

    /// The text did not get on the page, and nothing was sent.
    pub fn give_back(&self, item: &str, why: &str) -> Result<Value, ApiError> {
        self.post("return", json!({ "itemId": item, "error": why }))
    }
}

fn read(res: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Value, ApiError> {
    let mut res = res.map_err(|e| ApiError::Network(e.to_string()))?;
    let status = res.status().as_u16();
    let body = res.body_mut().read_to_string().map_err(|e| ApiError::Network(e.to_string()))?;
    if status == 401 {
        return Err(ApiError::Unauthorized);
    }
    let v: Value =
        serde_json::from_str(&body).map_err(|_| ApiError::Server(format!("Soroi Posts answered {status}.")))?;
    if status != 200 {
        return Err(ApiError::Server(v["error"].as_str().unwrap_or("Soroi Posts refused it.").to_string()));
    }
    Ok(v)
}
