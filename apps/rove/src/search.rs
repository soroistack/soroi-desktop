//! The search engine of the address bar.

use cef::{ImplDictionaryValue, ImplValue};
use serde_json::json;

use crate::{browser, tabs};

const PREFERENCE: &str = "default_search_provider_data.template_url_data";

struct Engine {
    id: &'static str,
    name: &'static str,
    host: &'static str,
    /// Before the words of the person.
    url: &'static str,
}

pub const FIRST: &str = "duckduckgo";

const ENGINES: [Engine; 7] = [
    Engine { id: FIRST, name: "DuckDuckGo", host: "duckduckgo.com", url: "https://duckduckgo.com/?q=" },
    Engine { id: "brave", name: "Brave", host: "search.brave.com", url: "https://search.brave.com/search?q=" },
    Engine {
        id: "startpage",
        name: "Startpage",
        host: "www.startpage.com",
        url: "https://www.startpage.com/sp/search?query=",
    },
    Engine { id: "ecosia", name: "Ecosia", host: "www.ecosia.org", url: "https://www.ecosia.org/search?q=" },
    Engine { id: "kagi", name: "Kagi", host: "kagi.com", url: "https://kagi.com/search?q=" },
    Engine { id: "qwant", name: "Qwant", host: "www.qwant.com", url: "https://www.qwant.com/?q=" },
    Engine { id: "google", name: "Google", host: "www.google.com", url: "https://www.google.com/search?q=" },
];

pub fn choose(id: &str) {
    let Some(at) = ENGINES.iter().position(|e| e.id == id) else { return };
    let Engine { name, host, url, .. } = &ENGINES[at];
    let data = json!({
        "id": (1000 + at).to_string(),
        "short_name": name,
        "keyword": host,
        "url": format!("{url}{{searchTerms}}"),
        "favicon_url": format!("https://{host}/favicon.ico"),
        "is_active": 1,
    });
    browser::set_preference(PREFERENCE, &data);
}

/// The address bar does not know the addresses of Rove, so it searches for them.
pub fn is_search_for(url: &str, words: &str) -> bool {
    ENGINES.iter().any(|e| url.strip_prefix(e.url) == Some(words))
}

/// Empty when the person set another one in the settings of Chromium.
pub fn chosen() -> &'static str {
    let host = browser::preference(PREFERENCE)
        .and_then(|value| value.dictionary())
        .map(|data| tabs::text(&data.string(Some(&"keyword".into()))))
        .unwrap_or_default();
    ENGINES.iter().find(|e| e.host == host).map_or("", |e| e.id)
}
