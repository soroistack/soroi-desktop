//! `soroi-posts --mcp <job>`: the tools Claude gets for one run, over stdin and stdout.
//!
//! The pages Claude reads are written by strangers and can hold instructions for it. So the rules are in
//! these tools and not only in the prompt: only the social networks open, nothing is clicked or typed
//! while it looks for threads, and only the approved text and picture go on the page while it fills one in. Once
//! text is on the page, Claude can click nothing but "Next": the person sends it with Enter (worker::post).

use std::io::{BufRead, Write};

use base64::Engine;
use serde_json::{Value, json};

use crate::account::Account;
use crate::remote::Api;
use crate::rove::{Rove, tab_and_url};
use crate::settings::Settings;
use crate::status::Ready;

const PROTOCOL: &str = "2025-06-18";
/// The keys that move. A letter could write something else than the approved text, and Enter could send it.
const KEYS: [&str; 4] = ["Escape", "Tab", "ArrowDown", "ArrowUp"];
/// Facebook and others have one more step between the text and the button that posts it.
const NEXT: [&str; 2] = ["Next", "Edasi"];

pub enum Job {
    /// Looks for threads. It reads pages and changes nothing on them.
    Look { run: String },
    /// Fills in one approved text, on a page that the person sees.
    Fill(Fill),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fill {
    pub item: String,
    pub tab: i64,
    pub open: String,
    pub text: String,
    pub handle: Option<String>,
    pub picture: Option<String>,
}

impl Job {
    pub fn to_json(&self) -> Value {
        match self {
            Job::Look { run } => json!({ "run": run }),
            Job::Fill(f) => json!({
                "item": f.item, "tab": f.tab, "open": f.open, "text": f.text, "handle": f.handle, "picture": f.picture,
            }),
        }
    }

    fn parse(text: &str) -> Option<Job> {
        let v: Value = serde_json::from_str(text).ok()?;
        let s = |k: &str| v[k].as_str().map(str::to_string);
        let fill = || {
            let (item, tab, open, text) = (s("item")?, v["tab"].as_i64()?, s("open")?, s("text")?);
            Some(Job::Fill(Fill { item, tab, open, text, handle: s("handle"), picture: s("picture") }))
        };
        s("run").map(|run| Job::Look { run }).or_else(fill)
    }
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
    /// The picture is on the page.
    pictured: bool,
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
                "What the person looks for, how they write, their accounts and every thread found before.",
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
                "Reads a page of X, Reddit, Hacker News, LinkedIn, Bluesky, Instagram or Facebook in the person's browser, also a search page of these sites. You can only read.",
                json!({ "url": text, "find": find, "from": from }),
                &["url"]
            ),
            tool(
                "add_item",
                "Adds a thread to answer (reply) or an idea for a post of their own (post). It waits until the person approves it.",
                json!({
                    "kind": { "type": "string", "enum": ["reply", "post"] },
                    "network": { "type": "string", "enum": ["x", "reddit", "hackernews", "linkedin", "bluesky", "instagram", "facebook"] },
                    "url": { "type": "string", "description": "The thread. Needed for a reply." },
                    "title": { "type": "string", "description": "What the thread asks, or what the post is about." },
                    "why": { "type": "string", "description": "Why it fits, in one sentence." },
                    "draft": { "type": "string", "description": "The text to post." },
                }),
                &["kind", "network", "title", "why", "draft"]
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
                "Clicks an element, like the one that opens the reply field. After type it clicks only a Next button.",
                json!({ "element": element }),
                &["element"]
            ),
            tool(
                "add_picture",
                "Adds the picture of this post to the page. First open the window that takes it. Call it once, before type.",
                json!({ "element": { "type": "string", "description": "The field that takes pictures. Leave it out, unless the app picks the wrong one." } }),
                &[]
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

fn is_next(page: &str, element: &str) -> bool {
    NEXT.iter().any(|label| page.lines().any(|line| line == format!("[{element}] button \"{label}\"")))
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
            Job::Look { run } => {
                let run = run.clone();
                self.look(name, args, &run)
            }
            Job::Fill(job) => {
                let job = job.clone();
                self.fill(name, args, &job)
            }
        }
    }

    fn look(&mut self, name: &str, args: &Value, run: &str) -> Result<Value, String> {
        match name {
            "get_brief" => {
                let s = self.api.state(None).map_err(|e| e.to_string())?;
                let found: Vec<Value> = [&s.waiting, &s.outgoing, &s.decided]
                    .into_iter()
                    .flatten()
                    .map(|i| {
                        json!({ "network": i.network, "url": i.url, "title": i.title, "status": i.status, "draft": i.draft, "approvedText": i.text })
                    })
                    .collect();
                let accounts: Vec<Value> = s.accounts.iter().map(|(n, h)| json!({ "network": n, "name": h })).collect();
                let today = chrono::Local::now().format("%Y-%m-%d").to_string();
                Ok(plain(json!({ "today": today, "brief": s.brief, "accounts": accounts, "found": found }).to_string()))
            }
            "log_step" => self.send("step", json!({ "runId": run, "text": args["text"] })).map(|_| plain("Logged.")),
            "read_page" => {
                let url = args["url"].as_str().unwrap_or_default();
                site(url).ok_or(
                    "Only pages of X, Reddit, Hacker News, LinkedIn, Bluesky, Instagram and Facebook open here.",
                )?;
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

    /// The element is a button that goes on to the next step, and not one that posts.
    fn is_next(&mut self, tab: i64, element: &Value) -> bool {
        let page = self.rove("snapshot", json!({ "tab": tab, "element": element }));
        let page = page.ok().and_then(|p| p["text"].as_str().map(str::to_string)).unwrap_or_default();
        is_next(&page, element.as_str().unwrap_or_default())
    }

    fn fill(&mut self, name: &str, args: &Value, job: &Fill) -> Result<Value, String> {
        let Fill { item, tab, open, text, handle, picture } = job;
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
            "press" if self.typed => return typed,
            "click" if self.typed && !self.is_next(tab, element) => return typed,
            "click" => ("click", json!({ "element": element })),
            "press" if KEYS.contains(&args["key"].as_str().unwrap_or_default()) => {
                ("press", json!({ "key": args["key"] }))
            }
            "press" => return Err(format!("Only these keys: {}.", KEYS.join(", "))),
            "add_picture" => {
                let Some(id) = picture else { return Err("This text has no picture.".into()) };
                if self.pictured {
                    return Err("The picture was added already. Look at the page.".into());
                }
                let data = base64::engine::general_purpose::STANDARD.encode(self.api.picture(id)?);
                ("add_picture", json!({ "element": element, "data": data }))
            }
            "type" => {
                let part = same_text(args["text"].as_str().unwrap_or_default());
                if part.is_empty() || !same_text(text).contains(&part) {
                    return Err("Only the approved text can be typed, unchanged.".into());
                }
                self.typed = true;
                ("type", json!({ "element": element, "text": part }))
            }
            "ready" if !self.typed => return Err("The text is not on the page yet.".into()),
            "ready" if picture.is_some() && !self.pictured => {
                return Err(
                    "The picture is not on the page yet. Call add_picture, or give_up when it cannot be added.".into(),
                );
            }
            // It also fails for an element that is not there.
            "ready" => ("snapshot", json!({ "element": element })),
            _ => return Err(format!("There is no tool {name}.")),
        };
        send["tab"] = json!(tab);
        let page = self.rove(rove_tool, send)?;
        self.pictured |= name == "add_picture";
        let shown = page["text"].as_str().unwrap_or_default();
        if let (_, Some(url)) = tab_and_url(shown) {
            self.at = url.to_string();
        }
        match name {
            "start" => {
                let account = handle.as_ref().map(|h| format!("The account to post from: {h}\n\n")).unwrap_or_default();
                let picture = if picture.is_some() { "It has a picture, see add_picture.\n\n" } else { "" };
                Ok(plain(format!("{account}{picture}The text:\n{text}\n\nThe page:\n{shown}")))
            }
            "ready" => {
                let button = element.as_str().unwrap_or_default().to_string();
                Ready { item: item.clone(), tab, url: self.at.clone(), button }.hand_over()?;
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
    let mut server = Server {
        job,
        api: Api::new(&account),
        rove_command: login.rove.unwrap_or_default(),
        rove: None,
        at: String::new(),
        typed: false,
        pictured: false,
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
            pictured: false,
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
    fn clicks_only_a_next_button_after_the_text() {
        assert!(is_next("Tab 7: Page\nURL: https://www.facebook.com/p\n[e9] button \"Next\"", "e9"));
        for page in ["[e9] button \"Post\"", "[e8] button \"Next\"", "[e9] button \"Next\" (disabled)", "Next"] {
            assert!(!is_next(page, "e9"), "{page}");
        }
    }

    #[test]
    fn does_not_hand_over_a_post_without_its_picture() {
        let mut s = filler();
        let Job::Fill(job) = &mut s.job else { unreachable!() };
        job.picture = Some("p".into());
        s.typed = true;
        assert!(s.call("ready", &json!({ "element": "e2" })).unwrap_err().contains("picture is not on the page"));
        s.pictured = true;
        assert!(s.call("add_picture", &json!({})).unwrap_err().contains("added already"));
    }

    #[test]
    fn stops_on_another_site() {
        let mut s = filler();
        s.at = "https://login.example/".into();
        assert!(s.call("click", &json!({ "element": "e1" })).unwrap_err().contains("another site"));
    }
}
