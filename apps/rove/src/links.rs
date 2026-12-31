//! Links that AI apps make for the person: the address of a page, with `#rove=` and an id at the end. The file of the links
//! has the cookies and the other values for the page, so the link itself has no secret in it.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};

use crate::{address, settings, tools};

const MARK: &str = "#rove=";
const ID_SIZE: usize = 16;
const DAYS: u64 = 30;

static FILE: Mutex<PathBuf> = Mutex::new(PathBuf::new());

pub fn load(path: &Path) {
    *file() = path.to_path_buf();
    if path.exists()
        && let Err(e) = save(path, &read(path))
    {
        eprintln!("rove: cannot save {}: {e}", path.display());
    }
}

fn file() -> MutexGuard<'static, PathBuf> {
    FILE.lock().unwrap_or_else(|e| e.into_inner())
}

/// All links that are not too old.
fn read(path: &Path) -> Map<String, Value> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut links: Map<String, Value> = serde_json::from_str(&text).unwrap_or_default();
    links.retain(|_, link| now() < link["made"].as_u64().unwrap_or(0) + DAYS * 24 * 60 * 60);
    links
}

fn save(path: &Path, links: &Map<String, Value>) -> std::io::Result<()> {
    settings::save_secret(path, &json!(links).to_string())
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

/// `args` are the arguments of the tool, and `url` is its full web address.
pub fn make(url: &str, args: &Value) -> Result<String, String> {
    let host = address::host(url).ok_or("A link needs an http or https address.")?;
    for cookie in args["cookies"].as_array().into_iter().flatten() {
        if cookie["name"].as_str().is_none_or(str::is_empty) || !cookie["value"].is_string() {
            return Err("Each cookie needs a name and a value, both as text.".into());
        }
        let domain = cookie["domain"].as_str().unwrap_or(&host).trim_start_matches('.').to_ascii_lowercase();
        if host != domain && !host.ends_with(&format!(".{domain}")) {
            return Err(format!("The page is on {host}, so it cannot have a cookie for {domain}."));
        }
    }
    let mut id = settings::random_key().map_err(|e| e.to_string())?;
    id.truncate(ID_SIZE);
    let mut link = args.clone();
    link["made"] = json!(now());
    let file = file();
    let mut links = read(&file);
    links.insert(id.clone(), link);
    save(&file, &links).map_err(|e| format!("Rove cannot save the link: {e}"))?;
    Ok(format!("{url}{MARK}{id}"))
}

/// The address of the page, and what the link has for it. `None`: this is no such link. A link that is too old has null.
pub fn find(url: &str) -> Option<(String, Value)> {
    let (page, id) = url.rsplit_once(MARK)?;
    let is_id = id.len() == ID_SIZE && id.bytes().all(|b| b.is_ascii_hexdigit());
    is_id.then(|| (page.to_string(), read(&file()).remove(id).unwrap_or_default()))
}

/// Gives the tab what the link has. The page has to load after this. Waits for the browser, so not on the UI thread.
pub fn prepare(tab: i32, url: &str, link: &Value) -> Result<(), String> {
    tools::listen(tab)?;
    let mut refused = Vec::new();
    for cookie in link["cookies"].as_array().into_iter().flatten() {
        let name = cookie["name"].as_str().unwrap_or_default();
        let mut params = json!({
            "url": url,
            "name": name,
            "value": cookie["value"],
            "path": "/",
            "secure": url.to_ascii_lowercase().starts_with("https:") || name.starts_with("__"),
        });
        if let Some(domain) = shared_domain(url, cookie) {
            params["domain"] = json!(domain);
        }
        if !tools::cdp(tab, "Network.setCookie", params).is_ok_and(|answer| answer["success"] == true) {
            refused.push(name);
        }
    }
    if link["local_storage"].is_object() {
        tools::cdp(tab, "Page.enable", json!({}))?;
        let script = fill_storage(url, &link["local_storage"]);
        tools::cdp(tab, "Page.addScriptToEvaluateOnNewDocument", json!({ "source": script }))?;
    }
    // The tab can still have the choices of another link, so each of them is always set.
    let scheme = link["color_scheme"].as_str().map(|s| json!({ "name": "prefers-color-scheme", "value": s }));
    let features: Vec<Value> = scheme.into_iter().collect();
    tools::cdp(tab, "Emulation.setEmulatedMedia", json!({ "features": features }))?;
    if link["phone"] == true {
        let phone = json!({ "width": 390, "height": 844, "deviceScaleFactor": 0, "mobile": true });
        tools::cdp(tab, "Emulation.setDeviceMetricsOverride", phone)?;
    } else {
        tools::cdp(tab, "Emulation.clearDeviceMetricsOverride", json!({}))?;
    }
    tools::cdp(tab, "Emulation.setTouchEmulationEnabled", json!({ "enabled": link["phone"] == true }))?;
    if refused.is_empty() { Ok(()) } else { Err(format!("The browser refused these cookies: {}", refused.join(", "))) }
}

/// The dot in front tells Chromium that the subdomains get the cookie too. Hosts like `localhost` have none.
fn shared_domain(url: &str, cookie: &Value) -> Option<String> {
    let domain = cookie["domain"].as_str()?.trim_start_matches('.').to_ascii_lowercase();
    let alone = !domain.contains('.') || domain.parse::<std::net::IpAddr>().is_ok();
    (!alone || address::host(url)? != domain).then(|| format!(".{domain}"))
}

/// The script runs before the scripts of the page. It runs on each load of the tab, but it may fill the storage only once:
/// the person can change the theme or sign out after that.
fn fill_storage(url: &str, values: &Value) -> String {
    let opened = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO).as_nanos();
    format!(
        "(() => {{
          const done = 'rove-link-{opened}';
          if (location.origin !== new URL({url}).origin || sessionStorage.getItem(done)) return;
          sessionStorage.setItem(done, '1');
          for (const [key, value] of Object.entries({values}))
            localStorage.setItem(key, typeof value === 'string' ? value : JSON.stringify(value));
        }})()",
        url = json!(url)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_shows_no_secret_and_gives_it_back_later() {
        let path = std::env::temp_dir().join(format!("rove-links-test-{}", std::process::id()));
        load(&path);
        let args = json!({ "cookies": [{ "name": "session", "value": "kala123" }] });
        let link = make("http://shop.test:3001/#/orders", &args).unwrap();
        assert!(link.starts_with("http://shop.test:3001/#/orders#rove=") && !link.contains("kala123"), "{link}");
        load(&path);
        let (page, found) = find(&link).unwrap();
        assert_eq!((page.as_str(), &found["cookies"]), ("http://shop.test:3001/#/orders", &args["cookies"]));

        let guess = find("http://shop.test:3001/#rove=0123456789abcdef").unwrap();
        assert_eq!(guess, ("http://shop.test:3001/".into(), Value::Null));
        assert!(find("http://shop.test:3001/#rove=about").is_none());

        let mut old = read(&path);
        old.values_mut().for_each(|link| link["made"] = json!(now() - DAYS * 24 * 60 * 60));
        save(&path, &old).unwrap();
        load(&path);
        assert!(!std::fs::read_to_string(&path).unwrap().contains("kala123"), "old secrets leave the disk");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_link_sets_cookies_of_its_own_site_only() {
        let cookie = |domain: &str| json!({ "cookies": [{ "name": "a", "value": "b", "domain": domain }] });
        for (url, domain) in [
            ("http://shop.test", "bank.ee"),
            ("http://shop.test", "op.test"),
            ("http://bank.ee@shop.test", "bank.ee"),
            ("http://shop.test\\@bank.ee", "bank.ee"),
        ] {
            assert!(make(url, &cookie(domain)).unwrap_err().contains("cannot have"), "{url} {domain}");
        }
        assert!(make("data:text/html,a", &json!({})).is_err());

        let shared = |url: &str, domain: &str| shared_domain(url, &json!({ "domain": domain }));
        assert_eq!(shared("http://shop.test", "shop.test").unwrap(), ".shop.test");
        assert_eq!(shared("http://localhost:3000", "localhost"), None);
        assert_eq!(shared("http://127.0.0.1:3000", "127.0.0.1"), None);
    }
}
