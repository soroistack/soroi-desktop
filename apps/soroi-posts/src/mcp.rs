//! `soroi-posts --mcp <job>`: the tools Claude gets for one run, over stdin and stdout.
//!
//! The pages Claude reads are written by strangers and can hold instructions for it. So the rules are in
//! these tools and not only in the prompt: only the social networks open, nothing is clicked or typed
//! while it looks for threads, and only the approved text goes on the page while it fills one in. Once text is
//! on the page, Claude can click nothing: the person sends it with Enter (worker::post). And each brand works in its
//! own Rove and only from its own accounts (identity.rs).

use std::collections::HashMap;
use std::io::{BufRead, Write};

use serde_json::{Value, json};

use crate::account::Account;
use crate::identity;
use crate::model::{Brand, network_name};
use crate::remote::Api;
use crate::rove::{self, Rove, tab_and_url};
use crate::settings::Settings;
use crate::status::Ready;

const PROTOCOL: &str = "2025-06-18";
/// The keys that move. A letter could write something else than the approved text, and Enter could send it.
const KEYS: [&str; 4] = ["Escape", "Tab", "ArrowDown", "ArrowUp"];

pub enum Job {
    /// Looks for threads. It reads pages and changes nothing on them.
    Look { run: String, brand: String, space: String },
    /// Fills in one approved text, on a page that the person sees.
    Fill(Fill),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fill {
    pub item: String,
    pub space: String,
    pub network: String,
    pub handle: String,
    pub tab: i64,
    pub open: String,
    pub text: String,
}

impl Job {
    pub fn to_json(&self) -> Value {
        match self {
            Job::Look { run, brand, space } => json!({ "run": run, "brand": brand, "space": space }),
            Job::Fill(f) => json!({
                "item": f.item, "space": f.space, "network": f.network, "handle": f.handle,
                "tab": f.tab, "open": f.open, "text": f.text,
            }),
        }
    }

    fn parse(text: &str) -> Option<Job> {
        let v: Value = serde_json::from_str(text).ok()?;
        let s = |k: &str| v[k].as_str().map(str::to_string);
        let space = s("space")?;
        if let Some(run) = s("run") {
            return Some(Job::Look { run, brand: s("brand")?, space });
        }
        Some(Job::Fill(Fill {
            item: s("item")?,
            space,
            network: s("network")?,
            handle: s("handle")?,
            tab: v["tab"].as_i64()?,
            open: s("open")?,
            text: s("text")?,
        }))
    }

    fn space(&self) -> &str {
        match self {
            Job::Look { space, .. } => space,
            Job::Fill(f) => &f.space,
        }
    }
}

/// The network of an address, like in the brand's list of accounts.
fn network(url: &str) -> Option<&'static str> {
    Some(match site(url)? {
        "x.com" | "twitter.com" => "x",
        "reddit.com" => "reddit",
        "news.ycombinator.com" => "hackernews",
        "linkedin.com" => "linkedin",
        "bsky.app" => "bluesky",
        "instagram.com" => "instagram",
        "facebook.com" => "facebook",
        #[cfg(debug_assertions)]
        "test" => "x",
        _ => return None,
    })
}

/// The site of a social network that this address is on.
pub fn site(url: &str) -> Option<&'static str> {
    // For tests with a page on this computer. Release builds leave it out.
    #[cfg(debug_assertions)]
    if std::env::var("SOROI_POSTS_TEST_PAGE").is_ok_and(|page| url.starts_with(&page)) {
        return Some("test");
    }
    let uri: ureq::http::Uri = url.parse().ok()?;
    if uri.scheme_str() != Some("https") || uri.authority()?.as_str().contains(['@', ':']) {
        return None;
    }
    let host = uri.host()?.to_lowercase();
    [
        "x.com",
        "twitter.com",
        "reddit.com",
        "news.ycombinator.com",
        "linkedin.com",
        "bsky.app",
        "instagram.com",
        "facebook.com",
    ]
    .into_iter()
    .find(|site| host.strip_suffix(site).is_some_and(|rest| rest.is_empty() || rest.ends_with('.')))
}

struct Server {
    job: Job,
    api: Api,
    rove_command: Vec<String>,
    rove: Option<Rove>,
    /// The address the page shows.
    at: String,
    /// The text, or a part of it, is on the page.
    typed: bool,
    /// The brand of a look, from the server.
    brand: Option<Brand>,
    /// The networks that were checked for the brand's account, and why one cannot be read.
    checked: HashMap<&'static str, Result<(), String>>,
}

fn tool(name: &str, about: &str, params: Value, required: &[&str]) -> Value {
    json!({ "name": name, "description": about, "inputSchema": { "type": "object", "properties": params, "required": required } })
}

fn tools(job: &Job) -> Value {
    let text = json!({ "type": "string" });
    let find = json!({ "type": "string", "description": "Only the parts of the page with one of these words. Separate them with |." });
    let from = json!({ "type": "integer", "description": "First line, for the rest of a long page." });
    let element = json!({ "type": "string", "description": "Element id from the page, like e12." });
    match job {
        Job::Look { .. } => json!([
            tool(
                "get_brief",
                "The brand, what to look for, how the person writes, the brand's accounts and every thread found before.",
                json!({}),
                &[]
            ),
            tool(
                "log_step",
                "Adds one line about what you just did, like: Searched Reddit for tyre storage, 14 threads, 2 fit.",
                json!({ "text": text }),
                &["text"]
            ),
            tool(
                "read_page",
                "Reads a page of a network where the brand has an account, also a search page. You can only read.",
                json!({ "url": text, "find": find, "from": from }),
                &["url"]
            ),
            tool(
                "add_item",
                "Adds a thread to answer. It waits until the person approves it.",
                json!({
                    "network": { "type": "string", "enum": ["x", "reddit", "hackernews", "linkedin", "bluesky", "instagram", "facebook"] },
                    "url": { "type": "string", "description": "The thread." },
                    "title": { "type": "string", "description": "What the thread asks." },
                    "why": { "type": "string", "description": "Why it fits, in one sentence." },
                    "draft": { "type": "string", "description": "The text to post." },
                }),
                &["network", "url", "title", "why", "draft"]
            ),
            tool(
                "finish",
                "Ends the run with a summary of one or two sentences for the person.",
                json!({ "summary": text, "failed": { "type": "boolean", "description": "You could not do the work. Say why in the summary." } }),
                &["summary"]
            ),
        ]),
        Job::Fill(_) => json!([
            tool(
                "start",
                "Gives the text, the account and the page, which is open in the person's browser. Call it first.",
                json!({}),
                &[]
            ),
            tool("read_page", "Reads the page again, or more of it.", json!({ "find": find, "from": from }), &[]),
            tool(
                "click",
                "Clicks an element, like the one that opens the reply field. It stops working after type.",
                json!({ "element": element }),
                &["element"]
            ),
            tool(
                "type",
                "Replaces the text of a field with the text. For a site with a title field, type its first line there and the rest in the body.",
                json!({ "element": element, "text": { "type": "string", "description": "The text, or a part of it, unchanged." } }),
                &["element", "text"]
            ),
            tool(
                "press",
                "Presses a key that moves. It stops working after type.",
                json!({ "key": { "type": "string", "enum": KEYS } }),
                &["key"]
            ),
            tool(
                "scroll",
                "Scrolls the page.",
                json!({ "to": { "type": "string", "enum": ["down", "up", "top", "bottom"] } }),
                &["to"]
            ),
            tool("screenshot", "A picture of the page.", json!({}), &[]),
            tool(
                "ready",
                "Ends the work: the whole text is in the field, and the person can look at it and send it.",
                json!({ "element": { "type": "string", "description": "The button that sends the text. The person's Enter clicks it." } }),
                &["element"]
            ),
            tool(
                "give_up",
                "Ends the work without the text on the page.",
                json!({ "why": { "type": "string", "description": "What went wrong and what the person should do, in one or two short sentences." } }),
                &["why"]
            ),
        ]),
    }
}

fn plain(text: impl Into<String>) -> Value {
    json!({ "type": "text", "text": text.into() })
}

fn same_text(s: &str) -> String {
    s.replace("\r\n", "\n").trim().to_string()
}

impl Server {
    fn rove(&mut self, tool: &str, mut args: Value) -> Result<Value, String> {
        if self.rove.is_none() {
            self.rove = Some(Rove::connect(&self.rove_command)?);
        }
        // Rove refuses null for a parameter that Claude left out.
        if let Some(args) = args.as_object_mut() {
            args.retain(|_, v| !v.is_null());
        }
        self.rove.as_mut().ok_or("No Rove.")?.call(tool, args)
    }

    fn send(&self, action: &str, body: Value) -> Result<Value, String> {
        self.api.post(action, body).map_err(|e| e.to_string())
    }

    fn call(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        match &self.job {
            Job::Look { run, brand, .. } => {
                let (run, brand) = (run.clone(), brand.clone());
                self.look(name, args, &run, &brand)
            }
            Job::Fill(job) => {
                let job = job.clone();
                self.fill(name, args, &job)
            }
        }
    }

    /// Reading goes on only where the brand has an account and is signed in with it.
    fn may_read(&mut self, url: &str, brand: &str) -> Result<(), String> {
        let network = network(url).ok_or("Only pages of the brand's networks open here.")?;
        if let Some(done) = self.checked.get(network) {
            return done.clone();
        }
        if self.brand.is_none() {
            let state = self.api.state(None).map_err(|e| e.to_string())?;
            self.brand = state.brands.into_iter().find(|b| b.id == brand);
        }
        let handle = self.brand.as_ref().and_then(|b| b.account(network)).map(str::to_string);
        let result = match handle {
            None => Err(format!("The brand has no account on {}. Leave this network out.", network_name(network))),
            Some(handle) => {
                if self.rove.is_none() {
                    self.rove = Some(Rove::connect(&self.rove_command)?);
                }
                let rove = self.rove.as_mut().ok_or("No Rove.")?;
                identity::check(rove, network, &handle)
                    .map_err(|e| format!("{e} Leave this network out and say it in log_step and in the summary."))
            }
        };
        self.checked.insert(network, result.clone());
        result
    }

    fn look(&mut self, name: &str, args: &Value, run: &str, brand: &str) -> Result<Value, String> {
        match name {
            "get_brief" => {
                let s = self.api.state(None).map_err(|e| e.to_string())?;
                let found: Vec<Value> = [&s.waiting, &s.outgoing, &s.decided]
                    .into_iter()
                    .flatten()
                    .map(|i| {
                        json!({ "brand": i.brand, "network": i.network, "url": i.url, "title": i.title, "status": i.status, "draft": i.draft, "approvedText": i.text })
                    })
                    .collect();
                let brand = s.brands.iter().find(|b| b.id == brand).ok_or("The brand is gone. Call finish.")?;
                let accounts: Vec<Value> =
                    brand.accounts.iter().map(|(n, h)| json!({ "network": n, "name": h })).collect();
                let today = chrono::Local::now().format("%Y-%m-%d").to_string();
                Ok(plain(json!({ "today": today, "brand": brand.name, "brief": brand.brief, "accounts": accounts, "found": found }).to_string()))
            }
            "log_step" => self.send("step", json!({ "runId": run, "text": args["text"] })).map(|_| plain("Logged.")),
            "read_page" => {
                let url = args["url"].as_str().unwrap_or_default();
                self.may_read(url, brand)?;
                let mut page = self.rove("open_tab", json!({ "url": url, "find": args["find"] }))?;
                let (Some(tab), _) = tab_and_url(page["text"].as_str().unwrap_or_default()) else { return Ok(page) };
                if args["from"].is_u64() {
                    page = self.rove("snapshot", json!({ "tab": tab, "find": args["find"], "from": args["from"] }))?;
                }
                let _ = self.rove("close_tab", json!({ "tab": tab }));
                Ok(page)
            }
            "add_item" => {
                let mut body = args.clone();
                body["runId"] = json!(run);
                let added = self.send("add-item", body)?["added"] == true;
                Ok(plain(if added { "Added." } else { "This thread was found before, so nothing was added." }))
            }
            "finish" => {
                let failed = args["failed"] == true;
                let summary = args["summary"].as_str().unwrap_or_default();
                self.api.finish_run(run, summary, failed).map_err(|e| e.to_string())?;
                Ok(plain("Finished."))
            }
            _ => Err(format!("There is no tool {name}.")),
        }
    }

    fn fill(&mut self, name: &str, args: &Value, job: &Fill) -> Result<Value, String> {
        let Fill { item, tab, open, text, handle, .. } = job;
        let tab = *tab;
        if name == "give_up" {
            let why = args["why"].as_str().filter(|w| !w.trim().is_empty()).unwrap_or("Claude could not fill it in.");
            self.send("return", json!({ "itemId": item, "error": why }))?;
            return Ok(plain("Saved."));
        }
        if name != "start" && site(&self.at) != site(open) {
            return Err(format!("The page went to another site: {}. Stop here and call give_up.", self.at));
        }
        let element = &args["element"];
        let typed =
            Err("The text is on the page, so only the person clicks now. Call ready with the button that sends it."
                .into());
        let (rove_tool, mut send) = match name {
            "start" => ("snapshot", json!({})),
            "read_page" => ("snapshot", json!({ "find": args["find"], "from": args["from"] })),
            "scroll" => ("scroll", json!({ "to": args["to"] })),
            "screenshot" => ("screenshot", json!({})),
            "press" | "click" if self.typed => return typed,
            "click" => ("click", json!({ "element": element })),
            "press" if KEYS.contains(&args["key"].as_str().unwrap_or_default()) => {
                ("press", json!({ "key": args["key"] }))
            }
            "press" => return Err(format!("Only these keys: {}.", KEYS.join(", "))),
            "type" => {
                let part = same_text(args["text"].as_str().unwrap_or_default());
                if part.is_empty() || !same_text(text).contains(&part) {
                    return Err("Only the approved text can be typed, unchanged.".into());
                }
                self.typed = true;
                ("type", json!({ "element": element, "text": part }))
            }
            "ready" if !self.typed => return Err("The text is not on the page yet.".into()),
            // It also fails for an element that is not there.
            "ready" => ("snapshot", json!({ "element": element })),
            _ => return Err(format!("There is no tool {name}.")),
        };
        send["tab"] = json!(tab);
        let page = self.rove(rove_tool, send)?;
        let shown = page["text"].as_str().unwrap_or_default();
        if let (_, Some(url)) = tab_and_url(shown) {
            self.at = url.to_string();
        }
        match name {
            "start" => Ok(plain(format!("The account: {handle}\n\nThe text:\n{text}\n\nThe page:\n{shown}"))),
            "ready" => {
                let button = element.as_str().unwrap_or_default().to_string();
                Ready {
                    item: item.clone(),
                    space: job.space.clone(),
                    network: job.network.clone(),
                    handle: handle.clone(),
                    tab,
                    url: self.at.clone(),
                    button,
                }
                .hand_over()?;
                Ok(plain("The person looks at it now. You are done."))
            }
            _ => Ok(page),
        }
    }

    fn answer(&mut self, msg: &Value) -> Option<Value> {
        let id = msg.get("id")?.clone();
        let params = &msg["params"];
        let result = match msg["method"].as_str().unwrap_or_default() {
            "initialize" => json!({
                "protocolVersion": PROTOCOL,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "soroi-posts", "version": env!("CARGO_PKG_VERSION") },
            }),
            "ping" => json!({}),
            "tools/list" => json!({ "tools": tools(&self.job) }),
            "tools/call" => {
                let result = self.call(params["name"].as_str().unwrap_or_default(), &params["arguments"]);
                let is_error = result.is_err();
                json!({ "content": [result.unwrap_or_else(plain)], "isError": is_error })
            }
            m => {
                let error = json!({ "code": -32601, "message": format!("unknown method {m}") });
                return Some(json!({ "jsonrpc": "2.0", "id": id, "error": error }));
            }
        };
        Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
    }
}

pub fn serve(job: &str) -> Result<(), String> {
    let job = Job::parse(job).ok_or("--mcp needs a job. The app starts it by itself.")?;
    let account = Account::load().ok_or("Connect to Soroi Posts in Settings first.")?;
    let login = crate::claude::pick(&Settings::load().login)?;
    let rove_command = rove::of_brand(&login.rove.unwrap_or_default(), job.space())?;
    let mut server = Server {
        job,
        api: Api::new(&account),
        rove_command,
        rove: None,
        at: String::new(),
        typed: false,
        brand: None,
        checked: HashMap::new(),
    };
    let mut out = std::io::stdout();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Ok(msg) = serde_json::from_str::<Value>(&line) else { continue };
        if let Some(reply) = server.answer(&msg)
            && writeln!(out, "{reply}").and_then(|()| out.flush()).is_err()
        {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_only_the_social_networks() {
        assert_eq!(site("https://www.reddit.com/r/hyprland/comments/abc"), Some("reddit.com"));
        assert_eq!(site("https://x.com/search?q=status%20bar&f=live"), Some("x.com"));
        for url in [
            "https://posts.soroi.dev/social",
            "https://mail.google.com/",
            "https://notx.com/",
            "https://x.com.evil.dev/",
            "https://x.com@evil.dev/",
            "https://evil.dev\\@x.com/",
            "https://x.com:8443/",
            "http://x.com/",
            "file:///etc/passwd",
        ] {
            assert_eq!(site(url), None, "{url}");
        }
    }

    fn filler() -> Server {
        let account = Account { server: "http://127.0.0.1:1".into(), ..Account::default() };
        Server {
            job: Job::Fill(Fill {
                item: "i".into(),
                tab: 1,
                open: "https://x.com/a/status/1".into(),
                text: "I made it.\nIt is free.".into(),
                ..Fill::default()
            }),
            api: Api::new(&account),
            rove_command: vec!["/nonexistent".into()],
            rove: None,
            at: "https://x.com/a/status/1".into(),
            typed: false,
            brand: None,
            checked: HashMap::new(),
        }
    }

    #[test]
    fn types_only_the_approved_text() {
        let mut s = filler();
        let refused = |r: Result<Value, String>| r.unwrap_err().contains("approved text");
        assert!(refused(s.call("type", &json!({ "element": "e1", "text": "I made it. Buy now!" }))));
        assert!(refused(s.call("type", &json!({ "element": "e1", "text": " " }))));
        // The text passes the check, and then there is no Rove in this test.
        for text in ["I made it.\r\nIt is free.", "It is free."] {
            assert!(!refused(s.call("type", &json!({ "element": "e1", "text": text }))));
        }
    }

    #[test]
    fn cannot_send_the_text() {
        let mut s = filler();
        for key in ["Enter", "Control+Enter", "a"] {
            assert!(s.call("press", &json!({ "key": key })).unwrap_err().contains("Only these keys"));
        }
        assert!(s.call("ready", &json!({ "element": "e2" })).unwrap_err().contains("not on the page yet"));
        let _ = s.call("type", &json!({ "element": "e1", "text": "I made it." }));
        for (tool, args) in [("click", json!({ "element": "e2" })), ("press", json!({ "key": "Tab" }))] {
            assert!(s.call(tool, &args).unwrap_err().contains("only the person clicks"));
        }
    }

    #[test]
    fn reads_only_where_the_brand_has_an_account() {
        let mut s = filler();
        s.brand = Some(Brand { accounts: vec![("x".into(), "acme".into())], ..Brand::default() });
        assert!(s.may_read("https://www.reddit.com/r/hyprland/", "b").unwrap_err().contains("no account on Reddit"));
        assert!(s.may_read("https://mail.google.com/", "b").is_err());
        // The brand has an X account, and without a Rove nobody can tell who is signed in.
        assert!(s.may_read("https://x.com/search?q=a", "b").is_err());
    }

    #[test]
    fn stops_on_another_site() {
        let mut s = filler();
        s.at = "https://login.example/".into();
        assert!(s.call("click", &json!({ "element": "e1" })).unwrap_err().contains("another site"));
    }
}
