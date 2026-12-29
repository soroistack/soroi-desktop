//! Who is signed in to a network. A brand reads and posts only from its own account, so this is checked in code and
//! never left to Claude: before it reads a network, before it fills a text in, and again before the text goes out.

use std::time::Duration;

use serde_json::json;

use crate::model::network_name;
use crate::rove::{Rove, tab_and_url};

const TRIES: u32 = 16;

/// A page of the network that nobody else can write on. It shows the account, or its address becomes the account's, and
/// it asks for the login of a person who is not signed in.
pub fn page(network: &str) -> Option<String> {
    #[cfg(debug_assertions)]
    if let Ok(test) = std::env::var("SOROI_POSTS_TEST_PAGE") {
        return Some(format!("{test}me/{network}"));
    }
    let url = match network {
        "x" => "https://x.com/settings/account",
        "reddit" => "https://www.reddit.com/user/me/",
        "hackernews" => "https://news.ycombinator.com/submit",
        "linkedin" => "https://www.linkedin.com/in/me/",
        "bluesky" => "https://bsky.app/settings/account",
        "instagram" => "https://www.instagram.com/accounts/edit/",
        "facebook" => "https://www.facebook.com/me",
        _ => return None,
    };
    Some(url.into())
}

/// `text` is the page as Rove gives it: the title, the address, an empty line and the page with the addresses of its links.
fn is_account(network: &str, handle: &str, url: &str, text: &str) -> bool {
    let handle = handle.to_lowercase();
    let url = url.to_lowercase();
    let path =
        url.split_once("://").and_then(|(_, rest)| rest.split_once('/')).map(|(_, path)| path).unwrap_or_default();
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let path = path.split('#').next().unwrap_or_default().trim_end_matches('/');
    let body = text.split_once("\n\n").map(|(_, body)| body.to_lowercase()).unwrap_or_default();
    let has =
        |mark: String| body.split_whitespace().any(|word| word.trim_matches(['[', ']', '(', ')', '"', ',']) == mark);
    match network {
        "reddit" => path == format!("user/{handle}"),
        "linkedin" => path == format!("in/{handle}"),
        "facebook" => {
            path == handle || (path == "profile.php" && query.split('&').any(|part| part == format!("id={handle}")))
        }
        "x" => has(format!("@{handle}")) || has(format!("/{handle}")),
        "hackernews" => has(format!("/user?id={handle}")),
        "bluesky" => has(format!("/profile/{handle}")),
        "instagram" => has(format!("/{handle}/")),
        _ => false,
    }
}

/// Fails also when it cannot tell, so nothing ever goes out from an unknown account.
pub fn check(rove: &mut Rove, network: &str, handle: &str) -> Result<(), String> {
    let wrong = || {
        let name = network_name(network);
        format!(
            "Rove is not signed in to {name} as {handle}, so nothing was done there. Sign in under Settings, Brands."
        )
    };
    if handle.is_empty() {
        return Err(wrong());
    }
    let opened = rove.call("open_tab", json!({ "url": page(network).ok_or_else(wrong)? }))?;
    let Some(tab) = tab_and_url(opened["text"].as_str().unwrap_or_default()).0 else { return Err(wrong()) };
    let mut found = false;
    for _ in 0..TRIES {
        // On these three the address tells it, and the page may not have the name at all.
        let look = match network {
            "reddit" | "linkedin" | "facebook" => json!({ "tab": tab }),
            _ => json!({ "tab": tab, "find": handle, "urls": true }),
        };
        let shown = rove.call("snapshot", look).unwrap_or_default();
        let text = shown["text"].as_str().unwrap_or_default();
        found = is_account(network, handle, tab_and_url(text).1.unwrap_or_default(), text);
        if found {
            break;
        }
        std::thread::sleep(Duration::from_millis(400));
    }
    let _ = rove.call("close_tab", json!({ "tab": tab }));
    if found { Ok(()) } else { Err(wrong()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_account_of_a_brand_and_no_other() {
        let page = |url: &str, body: &str| format!("Tab 3: @acme settings\nURL: {url}\n\n{body}");
        for (network, url, body, ok) in [
            ("reddit", "https://www.reddit.com/user/Acme/", "", true),
            ("reddit", "https://www.reddit.com/user/me/", "[e1 acme] -> /user/acme", false),
            ("reddit", "https://www.reddit.com/user/acme2/", "", false),
            ("linkedin", "https://www.linkedin.com/in/acme/?trk=a", "", true),
            ("linkedin", "https://www.linkedin.com/authwall?to=/in/acme", "", false),
            ("facebook", "https://www.facebook.com/acme", "", true),
            ("facebook", "https://www.facebook.com/kaarel.example", "[e1 Acme] -> /acme", false),
            ("facebook", "https://www.facebook.com/login/?next=/acme", "", false),
            ("x", "https://x.com/settings/account", "[e7 Profile] -> /Acme", true),
            ("x", "https://x.com/settings/account", "[e9] button \"Acme Inc @acme\"", true),
            ("x", "https://x.com/settings/account", "[e7 Profile] -> /acme_fan", false),
            ("x", "https://x.com/settings/account", "", false),
            ("hackernews", "https://news.ycombinator.com/submit", "[e8 acme] -> /user?id=acme (12) |", true),
            ("hackernews", "https://news.ycombinator.com/submit", "[e8 acme2] -> /user?id=acme2 (12) |", false),
            ("bluesky", "https://bsky.app/settings/account", "[e2 Profile] -> /profile/acme", true),
            ("instagram", "https://www.instagram.com/accounts/edit/", "[e2 Profile] -> /acme/", true),
            ("instagram", "https://www.instagram.com/accounts/login/?next=/acme/", "[e2] textbox \"acme\"", false),
        ] {
            assert_eq!(is_account(network, "acme", url, &page(url, body)), ok, "{network} {url} {body}");
        }
    }

    #[test]
    fn has_a_page_for_each_network() {
        for network in ["x", "reddit", "hackernews", "linkedin", "bluesky", "instagram", "facebook"] {
            let url = page(network).unwrap();
            assert!(crate::mcp::site(&url).is_some(), "{url}");
        }
    }
}
