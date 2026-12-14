//! "Send to Sign". Soroi Sign takes files only from a browser session, and Burrow has only a
//! Files token. So Burrow puts the file in Soroi Files and opens the Files page `/sign`, which
//! copies it to Sign and goes on to the document there.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{Account, dav_url};
use crate::fs::trash::percent_encode;

/// Local files go here before Sign gets them.
pub const FOLDER: &str = "My files/Signing";

/// The Files page that sends the file at `rel` (a WebDAV path) to Sign.
pub fn page_url(server: &str, rel: &Path) -> String {
    format!("{}/sign?path={}", server.trim().trim_end_matches('/'), percent_encode(&rel.to_string_lossy()))
}

/// `report (2).pdf` for the second `report.pdf`, like Files names copies.
fn numbered(name: &str, n: usize) -> String {
    if n == 1 {
        return name.to_string();
    }
    match name.rfind('.') {
        Some(dot) if dot > 0 => format!("{} ({n}){}", &name[..dot], &name[dot..]),
        _ => format!("{name} ({n})"),
    }
}

fn agent(secs: u64) -> ureq::Agent {
    ureq::Agent::new_with_config(
        ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(secs))).http_status_as_error(false).build(),
    )
}

fn failure(status: u16, body: String) -> String {
    match status {
        401 => "Soroi Files refused this computer's sign-in. Connect again in Settings.".into(),
        507 => "Soroi Files is full.".into(),
        _ if body.trim().is_empty() => format!("Soroi Files answered {status}."),
        _ => body.trim().to_string(),
    }
}

/// Uploads a local file into [`FOLDER`] under a free name and returns its WebDAV path.
/// An existing file is never replaced.
pub fn upload(account: &Account, local: &Path) -> Result<PathBuf, String> {
    let name = local.file_name().map(|n| n.to_string_lossy().into_owned()).ok_or("The file has no name.")?;
    let auth = format!("Bearer {}", account.token);
    let quick = agent(30);
    let offline = |e: ureq::Error| format!("No connection to Soroi Files: {e}");

    // 405: the folder exists already.
    let mkcol = ureq::http::Request::builder()
        .method("MKCOL")
        .uri(dav_url(&account.server, Path::new(FOLDER)))
        .header("Authorization", &auth)
        .body(())
        .map_err(|e| e.to_string())?;
    let resp = quick.run(mkcol).map_err(offline)?;
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) && status != 405 {
        return Err(failure(status, resp.into_body().read_to_string().unwrap_or_default()));
    }

    let mut rel = None;
    for n in 1..=100 {
        let candidate = Path::new(FOLDER).join(numbered(&name, n));
        let resp = quick.head(&dav_url(&account.server, &candidate)).header("Authorization", &auth).call().map_err(offline)?;
        match resp.status().as_u16() {
            404 => {
                rel = Some(candidate);
                break;
            }
            200..300 => continue,
            status => return Err(failure(status, String::new())),
        }
    }
    let rel = rel.ok_or("Too many files with this name in Signing.")?;

    let file = std::fs::File::open(local).map_err(|e| format!("Cannot read {name}: {e}"))?;
    let resp = agent(30 * 60)
        .put(&dav_url(&account.server, &rel))
        .header("Authorization", &auth)
        .send(file)
        .map_err(offline)?;
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(failure(status, resp.into_body().read_to_string().unwrap_or_default()));
    }
    Ok(rel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_names() {
        assert_eq!(numbered("report.pdf", 1), "report.pdf");
        assert_eq!(numbered("report.pdf", 2), "report (2).pdf");
        assert_eq!(numbered(".env", 3), ".env (3)");
        assert_eq!(numbered("README", 2), "README (2)");
    }

    #[test]
    fn page_links() {
        assert_eq!(
            page_url("https://files.soroi.dev/", Path::new("My files/Signing/a & b#1.pdf")),
            "https://files.soroi.dev/sign?path=My%20files/Signing/a%20%26%20b%231.pdf"
        );
    }
}
