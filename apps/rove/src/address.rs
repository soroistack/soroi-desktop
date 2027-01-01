use std::os::unix::ffi::OsStrExt;
use std::path::Path;

/// Turns what the person or an AI app typed into a URL. `None`: it is no address.
pub fn resolve(input: &str) -> Option<String> {
    let input = input.trim();
    let lower = input.to_ascii_lowercase();
    if ["http://", "https://", "file://", "about:", "data:"].iter().any(|s| lower.starts_with(s)) {
        return Some(input.to_string());
    }
    let host = input.split(['/', '?', '#']).next().unwrap_or_default();
    let name = host.rsplit_once(':').filter(|(_, port)| port.parse::<u16>().is_ok()).map_or(host, |(name, _)| name);
    if input.contains(' ') || name.contains(':') {
        return None;
    }
    let local =
        name == "localhost" || name.ends_with(".localhost") || name.ends_with(".test") || name.starts_with("127.");
    if local {
        return Some(format!("http://{input}"));
    }
    let domain = name.contains('.') && !name.starts_with('.') && !name.ends_with('.');
    domain.then(|| format!("https://{input}"))
}

/// AI apps can use web pages only. A file URL could read the cookies of the browser from the disk, and the pages of
/// the browser itself could change its settings.
pub fn allowed_for_ai(url: &str) -> bool {
    let url = url.trim_start().to_ascii_lowercase();
    ["http://", "https://", "about:", "data:", "blob:"].iter().any(|s| url.starts_with(s))
}

/// The host of a web page, without the port.
pub fn host(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if !["http", "https"].iter().any(|s| scheme.eq_ignore_ascii_case(s)) {
        return None;
    }
    // Chromium reads a `\` like a `/`.
    let host = rest.split(['/', '\\', '?', '#']).next()?.rsplit('@').next()?;
    let name = host.rsplit_once(':').filter(|(_, port)| !port.contains(']')).map_or(host, |(name, _)| name);
    (!name.is_empty()).then(|| name.to_ascii_lowercase())
}

/// The URL of a file.
pub fn of_file(path: &Path) -> String {
    format!("file://{}", encoded(path.as_os_str().as_bytes()))
}

/// Letters like `#` have another meaning in a URL.
fn encoded(text: &[u8]) -> String {
    let letter = |b: &u8| match b {
        b if b.is_ascii_alphanumeric() || b"/-._~".contains(b) => char::from(*b).to_string(),
        b => format!("%{b:02X}"),
    };
    text.iter().map(letter).collect()
}

pub fn is_mail(url: &str) -> bool {
    url.starts_with("mailto:")
}

pub fn in_gmail(mail: &str) -> String {
    format!("https://mail.google.com/mail/?extsrc=mailto&url={}", encoded(mail.as_bytes()))
}

pub fn opens_other_app(url: &str) -> bool {
    const OWN: [&str; 15] = [
        "http",
        "https",
        "about",
        "data",
        "blob",
        "file",
        "filesystem",
        "javascript",
        "view-source",
        "chrome",
        "chrome-error",
        "chrome-extension",
        "chrome-untrusted",
        "devtools",
        "rove",
    ];
    url.split_once(':').is_some_and(|(scheme, _)| !OWN.contains(&scheme))
}

/// Hides the values of URL parameters that look like a password or a token, also after a `#`, where logins put them.
pub fn without_secrets(url: &str) -> String {
    let (base, params) = url.split_at(url.find(['?', '#']).unwrap_or(url.len()));
    let shown = params.split_inclusive(['&', '#']).map(|part| match part.split_once('=') {
        Some((k, value)) if ["pass", "pwd", "secret", "token"].iter().any(|s| k.to_ascii_lowercase().contains(s)) => {
            let end = value.rfind(['&', '#']).map_or("", |at| &value[at..]);
            format!("{k}=[hidden]{end}")
        }
        _ => part.to_string(),
    });
    format!("{base}{}", shown.collect::<String>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert_eq!(resolve("err.ee/uudised").unwrap(), "https://err.ee/uudised");
        assert_eq!(resolve("localhost:3001/a").unwrap(), "http://localhost:3001/a");
        assert_eq!(resolve("shop.test").unwrap(), "http://shop.test");
        assert_eq!(resolve("https://a.ee/?q=x y").unwrap(), "https://a.ee/?q=x y");
        assert_eq!(resolve("HTTPS://a.ee/B").unwrap(), "HTTPS://a.ee/B");
        assert_eq!(resolve("rust 1.99 release"), None);
        assert_eq!(resolve("chrome://settings"), None);
    }

    #[test]
    fn ai_apps_cannot_open_local_files_or_settings() {
        assert!(allowed_for_ai("https://err.ee"));
        for url in [
            "file:///home/kaarel/.ssh/id_ed25519",
            " FILE:///etc/passwd",
            "chrome://settings",
            "rove://settings",
            "chrome-extension://a/settings.html",
        ] {
            assert!(!allowed_for_ai(url), "{url}");
        }
    }

    #[test]
    fn a_file_name_can_have_any_letter() {
        assert_eq!(of_file(Path::new("/tmp/50% a#1?.html")), "file:///tmp/50%25%20a%231%3F.html");
    }

    #[test]
    fn a_mail_link_keeps_its_subject_in_gmail() {
        let mail = "mailto:mari@a.ee?subject=Tere%20Mari&body=1";
        assert!(opens_other_app(mail) && !opens_other_app("https://a.ee/mailto:b"));
        let gmail =
            "https://mail.google.com/mail/?extsrc=mailto&url=mailto%3Amari%40a.ee%3Fsubject%3DTere%2520Mari%26body%3D1";
        assert_eq!(in_gmail(mail), gmail);
    }

    #[test]
    fn passwords_in_urls_are_hidden() {
        assert_eq!(
            without_secrets("http://a.test/in?user=mari&Password=kala123"),
            "http://a.test/in?user=mari&Password=[hidden]"
        );
        assert_eq!(
            without_secrets("http://a.test/in?a=1#access_token=abc&state=2"),
            "http://a.test/in?a=1#access_token=[hidden]&state=2"
        );
        assert_eq!(without_secrets("http://a.test/#/reset?token=a?b"), "http://a.test/#/reset?token=[hidden]");
    }
}
