//! The Soroi Notes web API: tRPC over HTTP with superjson bodies, and the file routes.
//! Every request carries the desktop API token as `Authorization: Bearer`. Only sync and sharing use it.

use std::time::Duration;

use serde_json::{Value, json};

use crate::plan::Plan;

#[derive(Clone, Debug, PartialEq)]
pub struct Summary {
    pub id: String,
    pub title: String,
    pub excerpt: String,
    pub shared: bool,
    pub updated_at: String,
    /// Only on this computer. The server does not store it.
    pub plan: Plan,
}

#[derive(Clone, Debug)]
pub struct Page {
    pub id: String,
    pub title: String,
    pub doc: Value,
    pub share_id: Option<String>,
    pub updated_at: String,
    pub plan: Plan,
    pub backlinks: Vec<Summary>,
}

#[derive(Clone, Debug)]
pub struct Hit {
    pub id: String,
    pub title: String,
    pub snippet: Option<String>,
}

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

const MAX_IMAGE_BYTES: u64 = 12 * 1024 * 1024;

#[derive(Clone)]
pub struct Api {
    pub base: String,
    token: String,
    agent: ureq::Agent,
}

fn agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .http_status_as_error(false)
        .build();
    ureq::Agent::new_with_config(config)
}

/// An image from any web address, without the token.
pub fn fetch_public(src: &str) -> Result<Vec<u8>> {
    if !(src.starts_with("https://") || src.starts_with("http://")) {
        return Err(ApiError::Server("This image has no web address.".into()));
    }
    let mut resp = agent().get(src).call().map_err(|e| ApiError::Network(e.to_string()))?;
    match resp.status().as_u16() {
        200 => resp
            .body_mut()
            .with_config()
            .limit(MAX_IMAGE_BYTES)
            .read_to_vec()
            .map_err(|e| ApiError::Network(e.to_string())),
        s => Err(ApiError::Server(format!("The image failed to load ({s})."))),
    }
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

fn str_of(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or("").to_string()
}

fn summary(v: &Value) -> Summary {
    Summary {
        id: str_of(v, "id"),
        title: str_of(v, "title"),
        excerpt: str_of(v, "excerpt"),
        shared: v["shared"].as_bool().unwrap_or(false),
        updated_at: str_of(v, "updatedAt"),
        plan: Plan::default(),
    }
}

fn summaries(v: &Value) -> Vec<Summary> {
    v.as_array().map_or(Vec::new(), |a| a.iter().map(summary).collect())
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
        return Err(ApiError::Server(
            err["message"].as_str().unwrap_or("The request failed.").to_string(),
        ));
    }
    Ok(v["result"]["data"]["json"].clone())
}

impl Api {
    pub fn new(base: &str, token: &str) -> Api {
        Api {
            base: base.trim_end_matches('/').to_string(),
            token: token.to_string(),
            agent: agent(),
        }
    }

    fn bearer(&self) -> String {
        format!("Bearer {}", self.token)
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
            .header("Authorization", self.bearer())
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
            .header("Authorization", self.bearer())
            .header("Content-Type", "application/json")
            .send(json!({ "json": input }).to_string())
            .map_err(|e| ApiError::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        let body = resp.body_mut().read_to_string().map_err(|e| ApiError::Network(e.to_string()))?;
        trpc_result(status, &body)
    }

    pub fn list(&self) -> Result<Vec<Summary>> {
        Ok(summaries(&self.query("pages.list", None)?["pages"]))
    }

    pub fn get(&self, id: &str) -> Result<Page> {
        let v = self.query("pages.get", Some(json!({ "pageId": id })))?;
        let p = &v["page"];
        Ok(Page {
            id: str_of(p, "id"),
            title: str_of(p, "title"),
            doc: p["doc"].clone(),
            share_id: p["shareId"].as_str().map(str::to_string),
            updated_at: str_of(p, "updatedAt"),
            plan: Plan::default(),
            backlinks: summaries(&v["backlinks"]),
        })
    }

    pub fn create(&self, title: &str) -> Result<Summary> {
        Ok(summary(&self.mutate("pages.create", json!({ "title": title }))?))
    }

    pub fn update(&self, id: &str, title: Option<&str>, doc: Option<&Value>) -> Result<Summary> {
        let mut input = json!({ "pageId": id });
        if let Some(t) = title {
            input["title"] = t.into();
        }
        if let Some(d) = doc {
            input["doc"] = d.clone();
        }
        Ok(summary(&self.mutate("pages.update", input)?))
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        self.mutate("pages.remove", json!({ "pageId": id })).map(|_| ())
    }

    pub fn set_shared(&self, id: &str, shared: bool) -> Result<Option<String>> {
        Ok(self
            .mutate("pages.setShared", json!({ "pageId": id, "shared": shared }))?
            .as_str()
            .map(str::to_string))
    }

    /// The bytes of an image. Uploaded files (`/files/<id>`) need the token. Other http(s) images load without it.
    pub fn file(&self, src: &str) -> Result<Vec<u8>> {
        let req = if src.starts_with('/') {
            self.agent.get(format!("{}{src}", self.base)).header("Authorization", self.bearer())
        } else if src.starts_with("https://") || src.starts_with("http://") {
            self.agent.get(src)
        } else {
            return Err(ApiError::Server("This image has no web address.".into()));
        };
        let mut resp = req.call().map_err(|e| ApiError::Network(e.to_string()))?;
        match resp.status().as_u16() {
            200 => resp
                .body_mut()
                .with_config()
                .limit(MAX_IMAGE_BYTES)
                .read_to_vec()
                .map_err(|e| ApiError::Network(e.to_string())),
            401 => Err(ApiError::Unauthorized),
            404 => Err(ApiError::Server("The image is gone.".into())),
            s => Err(ApiError::Server(format!("The image failed to load ({s})."))),
        }
    }

    /// Stores an image in the workspace and returns its `/files/<id>` address.
    pub fn upload(&self, bytes: &[u8], mime: &str, name: &str) -> Result<String> {
        let boundary = format!("soroi{:x}", crate::account::random_u64());
        let safe_name: String = name.chars().filter(|c| !matches!(c, '"' | '\r' | '\n')).collect();
        let mut body = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{safe_name}\"\r\nContent-Type: {mime}\r\n\r\n"
        )
        .into_bytes();
        body.extend_from_slice(bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let mut resp = self
            .agent
            .post(format!("{}/api/files", self.base))
            .header("Authorization", self.bearer())
            .header("Content-Type", format!("multipart/form-data; boundary={boundary}"))
            .send(&body[..])
            .map_err(|e| ApiError::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        let text = resp.body_mut().read_to_string().unwrap_or_default();
        let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        match status {
            200 => v["url"]
                .as_str()
                .map(str::to_string)
                .ok_or(ApiError::Server("The upload gave no address.".into())),
            401 => Err(ApiError::Unauthorized),
            _ => Err(ApiError::Server(v["message"].as_str().unwrap_or("The upload failed.").to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_trpc_answers() {
        let ok = r#"{"result":{"data":{"json":{"pages":[]},"meta":{"values":{}}}}}"#;
        assert_eq!(trpc_result(200, ok).unwrap()["pages"], json!([]));
        let unauth = r#"{"error":{"json":{"message":"Sign in first.","code":-32001,"data":{"code":"UNAUTHORIZED","httpStatus":401}}}}"#;
        assert_eq!(trpc_result(401, unauth), Err(ApiError::Unauthorized));
        let missing = r#"{"error":{"json":{"message":"Page not found.","data":{"code":"NOT_FOUND"}}}}"#;
        assert_eq!(trpc_result(404, missing), Err(ApiError::Server("Page not found.".into())));
    }

    /// Runs against a real Notes server: `SOROI_NOTES_TEST_URL` and `SOROI_NOTES_TEST_TOKEN`,
    /// then `cargo test -- --ignored`. It deletes the page it creates. The uploaded image stays.
    #[test]
    #[ignore]
    fn live_server_round_trip() {
        use crate::doc::{self, Links};
        let (Ok(url), Ok(token)) = (std::env::var("SOROI_NOTES_TEST_URL"), std::env::var("SOROI_NOTES_TEST_TOKEN")) else {
            panic!("set SOROI_NOTES_TEST_URL and SOROI_NOTES_TEST_TOKEN");
        };
        let api = Api::new(&url, &token);
        let pages = api.list().expect("list");
        let target = pages.iter().find(|p| !p.title.trim().is_empty()).expect("a titled page").clone();

        let created = api.create("Desktop e2e").expect("create");
        let png = crate::demo::Demo::new()
            .file("/files/d0000000-0000-4000-8000-0000000000aa")
            .expect("demo png");
        let src = api.upload(&png, "image/png", "chart.png").expect("upload");
        assert!(src.starts_with("/files/"), "{src}");

        let all = api.list().expect("list again");
        let links = Links::new(all.iter().map(|p| (p.id.clone(), p.title.clone())).collect());
        let md = format!(
            "# From the desktop\nSee [[{}]] and **bold** text.\n- one\n- two\n![chart]({src})",
            target.title
        );
        let d = doc::from_markdown(&md, &links);
        let saved = api.update(&created.id, Some("Desktop e2e saved"), Some(&d)).expect("update");
        assert_eq!(saved.title, "Desktop e2e saved");

        let page = api.get(&created.id).expect("get");
        assert_eq!(doc::normalize(&page.doc), doc::normalize(&d));
        let mut links = links;
        links.preferred = doc::link_ids(&page.doc).into_iter().collect();
        assert_eq!(doc::editable(&page.doc, &links).as_deref(), Some(md.as_str()));
        let back = api.get(&target.id).expect("target");
        assert!(back.backlinks.iter().any(|b| b.id == created.id), "backlink missing");

        let share = api.set_shared(&created.id, true).expect("share").expect("share id");
        assert!(share.len() > 10);
        assert_eq!(api.set_shared(&created.id, false).expect("unshare"), None);
        assert_eq!(api.file(&src).expect("file").len(), png.len());

        api.remove(&created.id).expect("remove");
        assert!(matches!(api.get(&created.id), Err(ApiError::Server(_))));
        assert_eq!(Api::new(&url, "sn_wrong").list(), Err(ApiError::Unauthorized));
    }

    /// Lists the pages of the live workspace that would open read-only in the desktop app.
    #[test]
    #[ignore]
    fn live_pages_are_editable() {
        use crate::doc::{self, Links};
        let api = Api::new(
            &std::env::var("SOROI_NOTES_TEST_URL").unwrap(),
            &std::env::var("SOROI_NOTES_TEST_TOKEN").unwrap(),
        );
        let pages = api.list().expect("list");
        let mut read_only = Vec::new();
        for p in &pages {
            let page = api.get(&p.id).expect("get");
            let mut links = Links::new(pages.iter().map(|p| (p.id.clone(), p.title.clone())).collect());
            links.preferred = doc::link_ids(&page.doc).into_iter().collect();
            if doc::editable(&page.doc, &links).is_none() {
                read_only.push(format!("{} {}", p.title, page.doc));
            }
        }
        assert!(read_only.is_empty(), "read-only pages:\n{}", read_only.join("\n"));
    }

    #[test]
    fn encodes_query_input() {
        assert_eq!(percent_encode(r#"{"a":"b c"}"#), "%7B%22a%22%3A%22b%20c%22%7D");
    }
}
