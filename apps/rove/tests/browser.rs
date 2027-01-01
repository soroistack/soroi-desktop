//! Opens the real browser with its test data, and uses it like an AI app does. It needs CEF and a display:
//! `cargo test -p rove -- --ignored`

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::Duration;

use serde_json::{Value, json};

const ROVE: &str = env!("CARGO_BIN_EXE_rove");
const KEY: &str = "key-of-the-test";
/// Banners are answered or hidden in this time.
const BANNER_TIME: Duration = Duration::from_secs(5);

/// Pages that call `/hit/...` when something happens to them.
const PAGES: [(&str, &str); 16] = [
    (
        "banner",
        "<div class=cookie-banner style='position:fixed;bottom:0'>We use cookies.
        <button onclick=\"fetch('/hit/accept')\">Accept all</button>
        <button onclick=\"fetch('/hit/reject');this.parentNode.remove()\">Reject all</button>
        <p id=policy style='display:none'></p></div><script>policy.textContent='What a cookie is. '.repeat(600)</script>",
    ),
    (
        "paywall",
        "<div class=cookie-banner style='position:fixed;bottom:0'>We use cookies.
        <button onclick=\"fetch('/hit/order')\">Reject all and subscribe</button>
        <button onclick=\"fetch('/hit/order')\">Rifiuta e abbonati</button></div>",
    ),
    ("shop", "<h1>Checkout</h1><iframe src=/bank></iframe>"),
    (
        "bank",
        "<p>Do you consent to a payment of 184.20 EUR?</p><button>Approve</button>
        <button onclick=\"fetch('/hit/declined')\">Decline</button>",
    ),
    (
        "login",
        "<div role=dialog aria-modal=true style='position:fixed;inset:20%'><form><input placeholder=E-mail></form>
        <p>By continuing you agree to our <a href=/c>Cookie Policy</a>.</p></div>",
    ),
    (
        "again",
        "<div style='display:none'>Cookies <button class=ot-pc-refuse-all-handler
        onclick='setTimeout(()=>location.reload(),50)'>Refuse all</button></div><script>fetch('/hit/load')</script>",
    ),
    (
        "offer",
        "<h1>The ferry to Kihnu goes again from Munalaid</h1><p>The first ship leaves at 8.15.</p><button onclick='show(\"Get our newsletter by mail\")'>Newsletter</button><script>
        function show(text) {
          document.body.insertAdjacentHTML('beforeend', '<div class=shade style=\"position:fixed;inset:0\"></div>'
            + '<div role=dialog style=\"position:fixed;inset:20%;background:white\"><p>' + text + '</p>'
            + '<button class=close onclick=\"fetch(\\'/hit/close\\');this.parentNode.previousSibling.remove();'
            + 'this.parentNode.remove()\">×</button></div>');
        }
        setTimeout(() => show('Subscribe now, 50% off'), 300)</script>",
    ),
    ("popup", "<script>setInterval(()=>{if(navigator.userActivation.isActive)fetch('/hit/active')},20)</script>"),
    (
        "card",
        "<label>Card <input name=cardNumber value=4111111111111111></label>
        <label>Code <input name=otp value=834201></label><label>City <input name=city value=Haapsalu></label>",
    ),
    (
        "preview",
        "<meta name=viewport content='width=device-width'><script>fetch('/hit/' + [document.cookie, localStorage.theme, matchMedia('(prefers-color-scheme: dark)').matches,
        innerWidth]);localStorage.theme = 'changed'</script><button onclick='location.reload()'>Again</button>",
    ),
    ("handoff", "<a id=link>Preview</a><script>link.href = decodeURIComponent(location.search.slice(1))</script>"),
    (
        "cart",
        "<h1>Winter tires</h1><p id=empty>The cart is empty.</p>
        <button onclick=\"setTimeout(()=>{empty.remove();out.textContent='4 tires, 312.40 EUR'},500)\">Add</button>
        <p id=out></p><a href=/news target=_blank>Ferry news</a>",
    ),
    (
        "article",
        "<h1>Ice on the strait</h1><button>Share</button><p id=text></p><p>The <a href=/news>timetable of the ferry</a> changed.</p>
        <script>text.textContent = Array.from({ length: 99 }, (_, i) => 'Day ' + i + ' was cold and windy.').join(' ')</script>",
    ),
    (
        "feed",
        "<style>.sub{display:none}nav:hover .sub{display:block}p{height:300px}</style><nav><button>Ships</button><p class=sub>Kihnu Virve</p></nav>
        <input placeholder=Harbour><div id=list></div><div id=end>.</div><script>let n=0;
        const more=()=>{for(let i=0;i<9;i++)list.insertAdjacentHTML('beforeend','<p>Trip '+ ++n+'</p>')};more();
        new IntersectionObserver(([e])=>e.isIntersecting&&setTimeout(more,300)).observe(end)</script>",
    ),
    ("files", "<a href=/file target=_blank>Price list</a>"),
    (
        "news",
        "<p>Ferry to Kihnu</p><div class='box ad-slot'>Cheap tires</div><script>setTimeout(()=>
        document.body.insertAdjacentHTML('beforeend','<div><p class=ad-slot>Late loans</p></div>'),500)</script>",
    ),
];

struct Browser {
    process: Child,
    home: PathBuf,
    site: String,
    hits: Arc<Mutex<Vec<String>>>,
}

impl Browser {
    fn start() -> Browser {
        let home = std::env::temp_dir().join(format!("rove-browser-test-{}", std::process::id()));
        std::fs::create_dir_all(home.join("Downloads")).unwrap();
        // The block lists stay in the cache of the person, so a run does not download them again.
        let cache = dirs::cache_dir().unwrap();
        let process = Command::new(ROVE)
            .arg("--demo")
            .env("ROVE_DEMO_KEY", KEY)
            .env("HOME", &home)
            .env("XDG_CACHE_HOME", cache)
            .spawn()
            .unwrap();
        let (site, hits) = serve();
        let browser = Browser { process, home, site, hits };
        for _ in 0..60 {
            sleep(Duration::from_millis(500));
            if browser.call("tabs", json!({})).is_ok_and(|tabs| tabs.contains("/account")) {
                return browser;
            }
        }
        panic!("the browser did not open");
    }

    fn call(&self, tool: &str, args: Value) -> Result<String, String> {
        self.call_with(KEY, tool, args)
    }

    fn call_with(&self, key: &str, tool: &str, args: Value) -> Result<String, String> {
        let mut mcp = Command::new(ROVE)
            .args(["mcp", "--demo", "--key", key])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let request = json!({ "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
        writeln!(mcp.stdin.take().unwrap(), "{request}").unwrap();
        let reply: Value = serde_json::from_slice(&mcp.wait_with_output().unwrap().stdout).unwrap();
        let content = &reply["result"]["content"][0];
        let text = content["text"].as_str().or(content["data"].as_str()).unwrap().to_string();
        if reply["result"]["isError"] == true { Err(text) } else { Ok(text) }
    }

    fn open(&self, page: &str) {
        self.hits.lock().unwrap().clear();
        self.call("open_tab", json!({ "url": format!("{}/{page}", self.site) })).unwrap();
    }

    fn hits(&self) -> Vec<String> {
        self.hits.lock().unwrap().clone()
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
        // The helper processes of Chromium end a moment later, and write files until then.
        sleep(Duration::from_secs(1));
        let _ = std::fs::remove_dir_all(&self.home);
        let _ = std::fs::remove_dir_all(std::env::temp_dir().join(format!("rove-demo-{}", self.process.id())));
    }
}

fn serve() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let site = format!("http://{}", listener.local_addr().unwrap());
    let hits: Arc<Mutex<Vec<String>>> = Arc::default();
    let seen = hits.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut lines = BufReader::new(&stream).lines().map_while(Result::ok);
            let path = lines.next().and_then(|l| l.split(' ').nth(1).map(str::to_string)).unwrap_or_default();
            lines.take_while(|l| !l.is_empty()).for_each(drop);
            if let Some(hit) = path.strip_prefix("/hit/") {
                seen.lock().unwrap().push(hit.into());
            }
            let name = path.trim_start_matches('/').split('?').next();
            let page = PAGES.iter().find(|(page, _)| name == Some(page)).map_or("", |(_, page)| page);
            let page = format!("<!doctype html><title>{path}</title>{page}");
            let kind = if path == "/file" { "application/octet-stream" } else { "text/html" };
            let head = format!("Content-Type: {kind}\r\nContent-Length: {}\r\nConnection: close", page.len());
            let _ = write!(&stream, "HTTP/1.1 200 OK\r\n{head}\r\n\r\n{page}");
        }
    });
    (site, hits)
}

#[test]
#[ignore = "opens a window"]
fn pages_stay_whole_and_ai_apps_stay_in_their_limits() {
    let browser = Browser::start();

    let refused = browser.call_with("a-wrong-key", "tabs", json!({})).unwrap_err();
    assert!(refused.contains("not connected"), "{refused}");

    browser.open("banner");
    sleep(BANNER_TIME);
    assert_eq!(browser.hits(), ["reject"], "a cookie banner gets one no");

    browser.open("paywall");
    sleep(BANNER_TIME);
    assert!(browser.hits().is_empty(), "a no that costs money is up to the person");

    browser.open("shop");
    sleep(BANNER_TIME);
    assert!(browser.hits().is_empty(), "a payment is not a cookie banner");

    browser.open("login");
    sleep(BANNER_TIME);
    assert!(browser.call("snapshot", json!({})).unwrap().contains("E-mail"), "a login with a cookie link stays");

    browser.open("again");
    sleep(BANNER_TIME);
    assert!(browser.hits().len() <= 2, "a page that loads again after the answer does not do it forever");

    browser.open("news");
    sleep(Duration::from_secs(2));
    let news = browser.call("snapshot", json!({})).unwrap();
    assert!(news.contains("Kihnu") && !news.contains("tires") && !news.contains("loans"), "{news}");

    browser.open("offer");
    sleep(Duration::from_secs(2));
    assert_eq!(browser.hits(), ["close"], "an offer that nobody asked for is closed");
    let page = browser.call("snapshot", json!({})).unwrap();
    let button = page.split(['[', ']']).nth(1).unwrap();
    browser.call("click", json!({ "element": button })).unwrap();
    sleep(Duration::from_secs(2));
    let page = browser.call("snapshot", json!({})).unwrap();
    assert!(page.contains("by mail"), "a window that a click opened stays: {page}");

    browser.open("cart");
    let added = browser.call("click", json!({ "element": "e1" })).unwrap();
    assert!(
        added.contains("312.40") && added.contains("Gone: The cart is empty"),
        "a click gives what changed: {added}"
    );
    assert!(!added.contains("Winter"), "a click does not give the same page again: {added}");
    let news = browser.call("click", json!({ "element": "e2" })).unwrap();
    assert!(news.contains("Ferry to Kihnu"), "a click goes on in the tab it opened: {news}");

    let article = browser.call("open_tab", json!({ "url": format!("{}/article", browser.site) })).unwrap();
    assert!(article.contains("Day 98") && article.contains("The timetable of the ferry changed"), "{article}");
    assert!(article.contains("(1 buttons") && !article.contains("Share"), "an article is there to read: {article}");
    let article = json!({ "url": format!("{}/article", browser.site), "find": "timetable|day 42" });
    let link = browser.call("open_tab", article).unwrap();
    assert!(link.contains("Day 42") && !link.contains("Day 9 "), "find gives only a part of a long text: {link}");
    assert!(
        link.contains("[e2 timetable of the ferry]") && !link.contains("Day 98"),
        "find gives the id of a link: {link}"
    );

    browser.open("feed");
    let typed = browser.call("press", json!({ "key": "k", "element": "e2" })).unwrap();
    assert!(typed.contains("value=\"k\""), "a key does what it does for a person: {typed}");
    let menu = browser.call("hover", json!({ "element": "e1" })).unwrap();
    assert!(menu.contains("Kihnu Virve"), "a menu opens under the mouse: {menu}");
    let more = browser.call("scroll", json!({ "to": "bottom" })).unwrap();
    assert!(more.contains("Trip 18") && !more.contains("Trip 9\n"), "a list in the background loads more: {more}");
    let picture = browser.call("screenshot", json!({})).unwrap();
    assert!(picture.starts_with("/9j/"), "a tab in the background has a picture too: {picture}");

    browser.open("popup");
    browser.call("tabs", json!({})).unwrap();
    browser.call("snapshot", json!({})).unwrap();
    sleep(Duration::from_millis(500));
    assert!(browser.hits().is_empty(), "reading a page is not a click of the person");

    browser.open("card");
    let card = browser.call("snapshot", json!({})).unwrap();
    assert!(card.contains("Haapsalu") && !card.contains("4111") && !card.contains("834201"), "{card}");

    let link = json!({
        "url": format!("{}/preview", browser.site.replace("127.0.0.1", "a.shop.localhost")),
        "cookies": [{ "name": "session", "value": "mari", "domain": "shop.localhost" }],
        "local_storage": { "theme": "night" },
        "color_scheme": "dark",
        "phone": true,
    });
    let link = browser.call("link", link).unwrap();
    let link = link.lines().next().unwrap();
    assert!(!link.contains("mari"), "{link}");
    browser.hits.lock().unwrap().clear();
    browser.call("open_tab", json!({ "url": link })).unwrap();
    let page = browser.call("snapshot", json!({})).unwrap();
    let button = page.split(['[', ']']).nth(1).unwrap();
    browser.call("click", json!({ "element": button })).unwrap();
    let opened = "session=mari,night,true,390";
    assert_eq!(browser.hits(), [opened, "session=mari,changed,true,390"], "a link fills the storage once");
    // A click takes the way of a link that the person opens.
    browser.open(&format!("handoff?{}", link.replace('#', "%23")));
    let page = browser.call("snapshot", json!({})).unwrap();
    let element = page.split(['[', ']']).nth(1).unwrap();
    browser.call("click", json!({ "element": element })).unwrap();
    sleep(Duration::from_secs(1));
    assert_eq!(browser.hits(), [opened], "a link works again later");

    browser.open("files");
    let page = browser.call("snapshot", json!({})).unwrap();
    let link = page.split(['[', ']']).nth(1).unwrap();
    browser.call("click", json!({ "element": link })).unwrap();
    sleep(Duration::from_secs(2));
    assert_eq!(std::fs::read_dir(browser.home.join("Downloads")).unwrap().count(), 0, "AI apps download nothing");

    browser.open("handoff?mailto:mari@example.com");
    let tabs = browser.call("tabs", json!({})).unwrap().lines().count();
    browser.call("click", json!({ "element": "e1" })).unwrap();
    sleep(Duration::from_secs(1));
    let after = browser.call("tabs", json!({})).unwrap();
    assert!(after.lines().count() == tabs && after.contains("mailto:mari"), "AI apps start no other app: {after}");

    // The warning about a wrong certificate is such an error page, and its buttons are for the person.
    assert!(browser.call("open_tab", json!({ "url": "http://127.0.0.1:1/" })).is_err());
    let click = browser.call("click", json!({ "element": "e99" })).unwrap_err();
    assert!(click.contains("did not load"), "no script runs on an error page: {click}");
}
