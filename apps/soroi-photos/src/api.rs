//! The Soroi Photos web API. Every request carries the desktop token (`ph_…`) as `Authorization: Bearer`.
//! `POST /api/known` says which SHA-256 hashes the library has. `POST /api/upload` takes one raw file.

use std::collections::HashSet;
use std::io::Read;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use serde_json::{Value, json};

/// The server takes up to this many hashes per check.
pub const KNOWN_BATCH: usize = 500;

#[derive(Clone, Debug, PartialEq)]
pub enum ApiError {
    /// The token is wrong, expired or revoked. The person connects again.
    Unauthorized,
    Network(String),
    Server(String),
    /// The server will never take this file, for example a type it does not know.
    Refused(String),
    /// Pause or quit stopped the upload half way.
    Stopped,
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiError::Unauthorized => write!(f, "Soroi Photos refused this computer's token. Connect again in Settings."),
            ApiError::Network(e) => write!(f, "No connection to Soroi Photos: {e}"),
            ApiError::Server(e) | ApiError::Refused(e) => write!(f, "{e}"),
            ApiError::Stopped => write!(f, "Stopped."),
        }
    }
}

pub type Result<T> = std::result::Result<T, ApiError>;

pub struct Api {
    base: String,
    token: String,
    agent: ureq::Agent,
    /// Uploads have no overall time limit: an 8 GB video on a slow line takes hours.
    upload_agent: ureq::Agent,
}

/// What the server did with an upload.
#[derive(Clone, Debug, PartialEq)]
pub enum Uploaded {
    Added,
    /// The library had the file already.
    Duplicate,
}

fn message(status: u16, body: &str) -> String {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| v["message"].as_str().map(str::to_string))
        .unwrap_or_else(|| format!("Soroi Photos answered {status}."))
}

impl Api {
    pub fn new(base: &str, token: &str) -> Api {
        let agent = ureq::Agent::new_with_config(
            ureq::Agent::config_builder()
                .timeout_global(Some(Duration::from_secs(60)))
                .http_status_as_error(false)
                .build(),
        );
        let upload_agent = ureq::Agent::new_with_config(
            ureq::Agent::config_builder()
                .timeout_connect(Some(Duration::from_secs(20)))
                // The server makes thumbnails before it answers. Video previews take a while.
                .timeout_recv_response(Some(Duration::from_secs(900)))
                .http_status_as_error(false)
                .build(),
        );
        Api { base: base.trim_end_matches('/').to_string(), token: token.to_string(), agent, upload_agent }
    }

    fn auth(&self) -> String {
        format!("Bearer {}", self.token)
    }

    /// The hashes of `hashes` that the library has, trashed and Private ones included.
    pub fn known(&self, hashes: &[String]) -> Result<HashSet<String>> {
        let mut out = HashSet::new();
        for chunk in hashes.chunks(KNOWN_BATCH) {
            let mut resp = self
                .agent
                .post(format!("{}/api/known", self.base))
                .header("Authorization", self.auth())
                .header("Content-Type", "application/json")
                .send(json!({ "hashes": chunk }).to_string())
                .map_err(|e| ApiError::Network(e.to_string()))?;
            let status = resp.status().as_u16();
            let body = resp.body_mut().read_to_string().map_err(|e| ApiError::Network(e.to_string()))?;
            match status {
                200 => {}
                401 => return Err(ApiError::Unauthorized),
                // An older server has no hash check. Then the upload's own dedupe does the work.
                404 => return Ok(out),
                _ => return Err(ApiError::Server(message(status, &body))),
            }
            let v: Value = serde_json::from_str(&body).map_err(|_| ApiError::Server(message(status, &body)))?;
            out.extend(v["known"].as_array().into_iter().flatten().filter_map(|h| h.as_str().map(str::to_string)));
        }
        Ok(out)
    }

    /// Sends one file. `sent` counts the bytes as they go, for the progress bar. `stop` ends the
    /// upload half way: the server throws the partial file away.
    pub fn upload(&self, file: &UploadFile, sent: Arc<AtomicU64>, stop: Arc<AtomicBool>) -> Result<Uploaded> {
        let reader = std::fs::File::open(&file.path).map_err(|e| ApiError::Refused(e.to_string()))?;
        let mut body = Counting { inner: reader, sent, stop: stop.clone() };
        let name = file.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let result = self
            .upload_agent
            .post(format!("{}/api/upload", self.base))
            .header("Authorization", self.auth())
            .header("Content-Type", file.mime)
            .header("x-file-name", percent_encode(&name))
            .header("x-last-modified", file.modified.to_string())
            .header("x-time-zone", file.zone.as_str())
            .send(ureq::SendBody::from_reader(&mut body));
        if stop.load(Ordering::Relaxed) {
            return Err(ApiError::Stopped);
        }
        let mut resp = result.map_err(|e| ApiError::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        let text = resp.body_mut().read_to_string().unwrap_or_default();
        match status {
            200 => match serde_json::from_str::<Value>(&text).ok().and_then(|v| v["status"].as_str().map(str::to_string)) {
                Some(s) if s == "duplicate" => Ok(Uploaded::Duplicate),
                Some(s) if s == "added" => Ok(Uploaded::Added),
                _ => Err(ApiError::Server(message(status, &text))),
            },
            401 => Err(ApiError::Unauthorized),
            413 | 415 => Err(ApiError::Refused(message(status, &text))),
            _ => Err(ApiError::Server(message(status, &text))),
        }
    }
}

pub struct UploadFile {
    pub path: std::path::PathBuf,
    pub mime: &'static str,
    /// Milliseconds since 1970. The server dates a photo without EXIF by it.
    pub modified: i64,
    /// The computer's IANA zone, like Europe/Tallinn. The server reads the modified time in it.
    pub zone: String,
}

struct Counting<R> {
    inner: R,
    sent: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
}

impl<R: Read> Read for Counting<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(std::io::Error::new(std::io::ErrorKind::Interrupted, "stopped"));
        }
        let n = self.inner.read(buf)?;
        self.sent.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

/// Like encodeURIComponent: the server decodes the name with decodeURIComponent.
pub fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The computer's IANA zone: `TZ`, else the target of /etc/localtime. UTC when neither says.
pub fn local_zone() -> String {
    if let Ok(tz) = std::env::var("TZ") {
        let tz = tz.trim_start_matches(':');
        if tz.contains('/') && !tz.starts_with('/') {
            return tz.to_string();
        }
    }
    std::fs::read_link("/etc/localtime")
        .ok()
        .and_then(|p| zone_of(&p.to_string_lossy()))
        .unwrap_or_else(|| "UTC".to_string())
}

fn zone_of(link: &str) -> Option<String> {
    let (_, zone) = link.split_once("zoneinfo/")?;
    (!zone.is_empty()).then(|| zone.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_names_like_the_browser() {
        assert_eq!(percent_encode("IMG 1 (ä).jpg"), "IMG%201%20(%C3%A4).jpg");
        assert_eq!(percent_encode("a+b&c.png"), "a%2Bb%26c.png");
    }

    #[test]
    fn reads_the_zone_from_the_localtime_link() {
        assert_eq!(zone_of("/usr/share/zoneinfo/Europe/Tallinn").as_deref(), Some("Europe/Tallinn"));
        assert_eq!(zone_of("../usr/share/zoneinfo/UTC").as_deref(), Some("UTC"));
        assert_eq!(zone_of("/etc/foo"), None);
    }

    #[test]
    fn reads_the_server_message() {
        assert_eq!(message(415, r#"{"message":"a.txt is not a photo or a video."}"#), "a.txt is not a photo or a video.");
        assert_eq!(message(502, "<html>"), "Soroi Photos answered 502.");
    }
}
