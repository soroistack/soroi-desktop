//! "Send to Sign": uploads a file to Soroi Sign with the Files token and opens the document in
//! the browser. Files gives the token the "sign" scope. Sign takes it only on `POST /api/import`.

use std::path::Path;
use std::time::Duration;

use super::Account;

/// Sign keeps files in memory while it builds the container, so it takes at most this much.
const MAX_BYTES: u64 = 50 * 1024 * 1024;

/// Sign's address next to a Files server: `https://files.soroi.dev` is `https://sign.soroi.dev`.
pub fn sign_server(files_server: &str) -> String {
    let s = files_server.trim().trim_end_matches('/');
    let (scheme, host) = s.split_once("://").unwrap_or(("https", s));
    let host = host.strip_prefix("files.").unwrap_or(host);
    // Local dev runs each app on its own port.
    let host = host.replace(":3225", ":3255");
    format!("{scheme}://sign.{host}")
}

fn mime_of(name: &str) -> &'static str {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "pdf" => "application/pdf",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "doc" => "application/msword",
        "odt" => "application/vnd.oasis.opendocument.text",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ods" => "application/vnd.oasis.opendocument.spreadsheet",
        "txt" => "text/plain",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        _ => "application/octet-stream",
    }
}

/// A multipart form with the file and `source=burrow`.
fn form(boundary: &str, name: &str, bytes: &[u8]) -> Vec<u8> {
    let quoted = name.replace(['"', '\r', '\n'], "_");
    let mut body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"source\"\r\n\r\nburrow\r\n\
         --{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{quoted}\"\r\n\
         Content-Type: {}\r\n\r\n",
        mime_of(name)
    )
    .into_bytes();
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

/// Uploads the file to Sign and returns the address of the new document.
pub fn send(account: &Account, local: &Path) -> Result<String, String> {
    let name = local.file_name().map(|n| n.to_string_lossy().into_owned()).ok_or("The file has no name.")?;
    let size = std::fs::metadata(local).map_err(|e| format!("Cannot read {name}: {e}"))?.len();
    if size > MAX_BYTES {
        return Err("Soroi Sign takes files up to 50 MB.".into());
    }
    let bytes = std::fs::read(local).map_err(|e| format!("Cannot read {name}: {e}"))?;
    let boundary = format!("burrow-{:016x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(300))).http_status_as_error(false).build(),
    );
    let resp = agent
        .post(&format!("{}/api/import", sign_server(&account.server)))
        .header("Authorization", &format!("Bearer {}", account.token))
        .header("Content-Type", &format!("multipart/form-data; boundary={boundary}"))
        .send(form(&boundary, &name, &bytes))
        .map_err(|e| format!("No connection to Soroi Sign: {e}"))?;
    let status = resp.status().as_u16();
    let text = resp.into_body().read_to_string().unwrap_or_default();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    let field = |k: &str| json.get(k).and_then(|v| v.as_str()).map(str::to_string);
    match (status, field("url")) {
        (200..300, Some(url)) => Ok(url),
        (401, _) => Err("Soroi refused this computer's sign-in. Connect again in Settings.".into()),
        _ => Err(field("message").unwrap_or_else(|| format!("Soroi Sign answered {status}."))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_next_to_files() {
        assert_eq!(sign_server("https://files.soroi.dev/"), "https://sign.soroi.dev");
        assert_eq!(sign_server("http://files.soroi.localhost:3225"), "http://sign.soroi.localhost:3255");
        assert_eq!(sign_server("files.example.com"), "https://sign.example.com");
    }

    #[test]
    fn form_holds_file_and_source() {
        let body = String::from_utf8(form("b", "Lease \"v2\".pdf", b"%PDF")).unwrap();
        assert!(body.contains("name=\"source\"\r\n\r\nburrow\r\n"));
        assert!(body.contains("filename=\"Lease _v2_.pdf\"\r\nContent-Type: application/pdf\r\n\r\n%PDF\r\n--b--\r\n"));
    }
}
