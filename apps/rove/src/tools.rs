//! The tools for AI apps. They work in every tab, with the logins of the person, but not in the pages of the browser.
//! They work in the background: the tab on the screen stays as it is. They run on the thread of the caller.

use std::sync::mpsc::RecvTimeoutError;
use std::thread::sleep;
use std::time::{Duration, Instant};

use cef::ImplBrowser;
use serde_json::{Value, json};

use crate::tabs::{self, Hands, Tab};
use crate::{address, links};

const LOAD_TIME: Duration = Duration::from_secs(30);
const ANSWER_TIME: Duration = Duration::from_secs(30);
/// Cookie banners are answered in this time.
const BANNER_TIME: Duration = Duration::from_secs(4);
/// Some sites have URLs of many thousand letters.
const URL_SIZE: usize = 300;
/// A page needs a moment before scripts can run in it.
const START_TIME: Duration = Duration::from_secs(5);

const NOT_FOR_AI: &str = "This tab shows a page of the browser or a local file. AI apps cannot use it.";

type Answer = Result<String, String>;

pub fn list() -> Value {
    let tab = json!({ "type": "integer", "description": "Tab id. Without it, the tab you used last, or else the tab on the screen." });
    let element = json!({ "type": "string", "description": "Element id from the last snapshot, like e12." });
    let tool = |name: &str, about: &str, reads: bool, params: Value, required: &[&str]| {
        json!({
            "name": name,
            "description": about,
            "inputSchema": { "type": "object", "properties": params, "required": required },
            "annotations": { "readOnlyHint": reads },
        })
    };
    json!([
        tool(
            "tabs",
            "Lists the open tabs of the person. Prefer open_tab for new work, so their own tabs stay as they are.",
            true,
            json!({}),
            &[]
        ),
        tool(
            "open_tab",
            "Opens a web page in a new tab and waits until it is loaded.",
            false,
            json!({ "url": { "type": "string" } }),
            &["url"]
        ),
        tool("close_tab", "Closes a tab.", false, json!({ "tab": tab }), &["tab"]),
        tool(
            "navigate",
            "Opens a URL in a tab, or goes back, forward or reloads. Waits until the page is loaded.",
            false,
            json!({ "to": { "type": "string", "description": "A URL, or: back, forward, reload" }, "tab": tab }),
            &["to"]
        ),
        tool(
            "snapshot",
            "Reads the page as short text: headings, text, and the elements you can use with their ids. \
             Password values are never included.",
            true,
            json!({ "tab": tab, "from": { "type": "integer", "description": "First line, for long pages." } }),
            &[]
        ),
        tool("click", "Clicks an element.", false, json!({ "element": element, "tab": tab }), &["element"]),
        tool(
            "type",
            "Replaces the text of a field, or picks an option of a select.",
            false,
            json!({
                "element": element,
                "text": { "type": "string" },
                "submit": { "type": "boolean", "description": "Press Enter after the text." },
                "tab": tab,
            }),
            &["element", "text"]
        ),
        tool(
            "link",
            "Makes a link to a page for the person, for now or later. In Rove it opens signed in, or in the state you \
             choose. Use it when you hand over a page that needs a cookie, like a preview on a dev server. \
             To check the link, open it with open_tab.",
            false,
            json!({
                "url": { "type": "string" },
                "cookies": {
                    "type": "array",
                    "description": "Set each time the link is opened, for the path /. They are not in the link itself. \
                                    All ports of a host share their cookies.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "name": { "type": "string" },
                            "value": { "type": "string" },
                            "domain": { "type": "string", "description": "Only for a cookie that subdomains share, like shop.test." },
                        },
                        "required": ["name", "value"],
                    },
                },
                "local_storage": {
                    "type": "object",
                    "description": "Keys and values, there before the scripts of the page run. For sites that keep the \
                                    login or the theme there.",
                },
                "color_scheme": {
                    "type": "string",
                    "enum": ["light", "dark"],
                    "description": "What the page gets for prefers-color-scheme. Without it, the page follows the \
                                    desktop of the person. A site with its own theme switch needs its cookie or \
                                    local_storage key too.",
                },
                "phone": { "type": "boolean", "description": "Shows the page in the size of a phone, 390 x 844." },
            }),
            &["url"]
        ),
        tool(
            "console",
            "Console messages and script errors since the page was opened.",
            true,
            json!({ "tab": tab }),
            &[]
        ),
        tool(
            "network",
            "Requests since the page was opened: status, type, URL, and the files the block lists stopped.",
            true,
            json!({ "tab": tab, "filter": { "type": "string", "description": "Only URLs that contain this text." } }),
            &[]
        ),
    ])
}

pub fn call(name: &str, args: &Value) -> Answer {
    match name {
        "tabs" => list_tabs(),
        "open_tab" => {
            let url = web_address(args["url"].as_str().unwrap_or_default())?;
            // The page loads only after the tab is watched, so the network log has its first requests.
            let hands = Hands::on(open_empty()?)?;
            navigate(hands.0, &url)
        }
        "close_tab" => {
            let hands = pick(args)?;
            cdp(hands.0, "Page.close", json!({}))?;
            wait(START_TIME, || Ok(!tabs::ids()?.contains(&hands.0)))?;
            list_tabs()
        }
        "navigate" => {
            let hands = pick(args)?;
            match args["to"].as_str().unwrap_or_default() {
                "back" => step(hands.0, |b| b.can_go_back() == 1, |b| b.go_back())?,
                "forward" => step(hands.0, |b| b.can_go_forward() == 1, |b| b.go_forward())?,
                "reload" => step(hands.0, |_| true, |b| b.reload())?,
                url => return navigate(hands.0, &web_address(url)?),
            }
            settle(hands.0);
            page(hands.0)
        }
        "snapshot" => {
            let hands = pick(args)?;
            let from = args["from"].as_u64().unwrap_or(0);
            wait(BANNER_TIME, || Ok(script(hands.0, "rove.bannerIsOpen()")? == false))?;
            let text = script(hands.0, &format!("rove.snapshot({from})"))?;
            Ok(format!("{}\n\n{}", page(hands.0)?, text.as_str().unwrap_or_default()))
        }
        "click" => {
            let element = json!(args["element"].as_str().unwrap_or_default());
            act(&pick(args)?, &format!("rove.click({element})"))
        }
        "type" => {
            let element = json!(args["element"].as_str().unwrap_or_default());
            let text = json!(args["text"].as_str().unwrap_or_default());
            let submit = args["submit"].as_bool().unwrap_or(false);
            act(&pick(args)?, &format!("rove.type({element}, {text}, {submit})"))
        }
        "link" => {
            let link = links::make(&web_address(args["url"].as_str().unwrap_or_default())?, args)?;
            Ok(format!("{link}\nIt works in Rove for 30 days."))
        }
        "console" => {
            let hands = pick(args)?;
            let lines = on_tab(hands.0, |tab| tab.console.join("\n"))?;
            if lines.is_empty() { Ok("The console is empty.".into()) } else { scrub(hands.0, &lines) }
        }
        "network" => {
            let hands = pick(args)?;
            let filter = args["filter"].as_str().unwrap_or_default();
            let lines = on_tab(hands.0, |tab| {
                let lines = tab.requests.iter().map(|r| format!("{} {} {}", r.method, r.result, r.url));
                lines.collect::<Vec<_>>().join("\n")
            })?;
            // Filter and cut after the secrets are out: a filter must not find a secret, and no half of one may stay.
            let clean = scrub(hands.0, &lines)?;
            let shown = clean.lines().filter(|line| line.rsplit(' ').next().unwrap_or_default().contains(filter));
            let shown: Vec<String> = shown.map(|line| line.chars().take(URL_SIZE).collect()).collect();
            Ok(if shown.is_empty() { "No requests.".into() } else { shown.join("\n") })
        }
        _ => Err(format!("There is no tool {name}.")),
    }
}

/// Opens a tab in the background and gives its id.
fn open_empty() -> Result<i32, String> {
    let any = *tabs::ids()?.first().ok_or("No window is open that AI apps can use.")?;
    let made = cdp(any, "Target.createTarget", json!({ "url": "about:blank", "background": true }))?;
    let target = made["targetId"].as_str().unwrap_or_default().to_string();
    let mut found = None;
    wait(START_TIME, || {
        for id in tabs::ids()? {
            let target = target.clone();
            if on_tab(id, move |tab| tab.main == target).unwrap_or(false) {
                found = Some(id);
            }
        }
        Ok(found.is_some())
    })?;
    found.ok_or("The tab did not open.".into())
}

fn pick(args: &Value) -> Result<Hands, String> {
    let id = match args["tab"].as_i64() {
        Some(id) => id as i32,
        None => match tabs::current()? {
            Some(id) => id,
            None => shown()?.ok_or("Which tab? Call tabs for the list, or open_tab for a new one.")?,
        },
    };
    let url = on_tab(id, |tab| tab.url()).map_err(|_| format!("There is no tab {id}. Call tabs for the list."))?;
    if !address::allowed_for_ai(&url) {
        return Err(NOT_FOR_AI.into());
    }
    Hands::on(id)
}

/// The web page on the screen.
fn shown() -> Result<Option<i32>, String> {
    Ok(web_tabs()?.into_iter().map(|(id, ..)| id).find(|id| is_shown(*id)))
}

fn is_shown(id: i32) -> bool {
    evaluate(id, "rove.isShown()", false, Duration::from_secs(1)).is_ok_and(|v| v == true)
}

/// Id, title and URL of the tabs with a web page.
fn web_tabs() -> Result<Vec<(i32, String, String)>, String> {
    let mut found = Vec::new();
    for id in tabs::ids()? {
        if let Ok((title, url)) = on_tab(id, |tab| (title(tab), tab.url()))
            && address::allowed_for_ai(&url)
        {
            found.push((id, title, url));
        }
    }
    Ok(found)
}

fn list_tabs() -> Answer {
    let current = tabs::current()?;
    let line = |(id, title, url): (i32, String, String)| {
        let last = if Some(id) == current { " (current)" } else { "" };
        let shown = if is_shown(id) { " (on the screen)" } else { "" };
        format!("{id}{last}{shown}: {title} | {}", address::without_secrets(&url))
    };
    let lines: Vec<String> = web_tabs()?.into_iter().map(line).collect();
    Ok(if lines.is_empty() { "No web page is open.".into() } else { lines.join("\n") })
}

/// Without the dot, which is only for the person.
fn title(tab: &Tab) -> String {
    tab.title.trim_start_matches('●').trim_start().to_string()
}

fn web_address(input: &str) -> Answer {
    let url = address::resolve(input).ok_or(format!("{input} is no web address."))?;
    if address::allowed_for_ai(&url) { Ok(url) } else { Err("Only web pages can be opened, no local files.".into()) }
}

fn page(id: i32) -> Answer {
    on_tab(id, move |tab| {
        // Going back can end on such a page.
        if !address::allowed_for_ai(&tab.url()) {
            return Err(NOT_FOR_AI.into());
        }
        let url = address::without_secrets(&tab.url());
        if let Some(e) = &tab.error {
            return Err(format!("The page did not load: {e}"));
        }
        let loading = if tab.is_loading() { "\nThe page is still loading." } else { "" };
        let dialog = tab.dialog.take().map(|d| format!("\n{d}")).unwrap_or_default();
        Ok(format!("Tab {id}: {}\nURL: {url}{loading}{dialog}", title(tab)))
    })?
}

fn navigate(id: i32, url: &str) -> Answer {
    let link = links::find(url);
    if let Some((page, link)) = &link {
        if link.is_null() {
            return Err("Rove does not know this link, or it is older than 30 days.".into());
        }
        links::prepare(id, page, link)?;
    }
    let url = link.as_ref().map_or(url, |(page, _)| page);
    drop(tabs::send(id, "Page.navigate", json!({ "url": url }))?);
    settle(id);
    page(id)
}

fn step(id: i32, can: fn(&cef::Browser) -> bool, go: fn(&cef::Browser)) -> Result<(), String> {
    let browser = on_tab(id, |tab| tab.browser())?;
    let done = tabs::on_ui(move || {
        let can = can(&browser);
        if can {
            go(&browser);
        }
        can
    })?;
    if done { Ok(()) } else { Err("There is no page in that direction.".into()) }
}

fn on_tab<R: Send + 'static>(id: i32, f: impl FnOnce(&mut Tab) -> R + Send + 'static) -> Result<R, String> {
    tabs::on_ui(move || tabs::with(id, |tab| (!tab.private).then(|| f(tab))))?
        .flatten()
        .ok_or_else(|| "The tab was closed.".into())
}

/// Links work without connected AI apps, and in private windows.
pub fn listen(id: i32) -> Result<(), String> {
    tabs::on_ui(move || tabs::with(id, |tab| tab.listen()))?.ok_or_else(|| "The tab was closed.".into())
}

pub fn cdp(id: i32, method: &'static str, params: Value) -> tabs::Reply {
    receive(tabs::send(id, method, params)?, ANSWER_TIME)
}

fn receive(answer: std::sync::mpsc::Receiver<tabs::Reply>, time: Duration) -> tabs::Reply {
    answer.recv_timeout(time).unwrap_or_else(|e| {
        Err(match e {
            RecvTimeoutError::Timeout => format!("The page did not answer in {} seconds.", time.as_secs()),
            RecvTimeoutError::Disconnected => "The tab was closed, or the person disconnected the AI apps.".into(),
        })
    })
}

fn script(id: i32, code: &str) -> tabs::Reply {
    evaluate(id, code, false, ANSWER_TIME)
}

/// With `gesture` the page may do what needs a click of a person, like opening a popup.
fn evaluate(id: i32, code: &str, gesture: bool, time: Duration) -> tabs::Reply {
    // Scripts of an AI app could press "Proceed" on the warning about a wrong certificate.
    if let Some(e) = on_tab(id, |tab| tab.error.clone())? {
        return Err(format!("The page did not load: {e}"));
    }
    let mut found = None;
    wait(time.min(START_TIME), || {
        // The URL and the script world belong to the same moment, so a page of the browser cannot slip in between.
        found = on_tab(id, |tab| tab.world().map(|world| (world, address::allowed_for_ai(&tab.url()))))?;
        Ok(found.is_some())
    })?;
    let (world, allowed) = found.ok_or("Scripts cannot run in this page.")?;
    if !allowed {
        return Err("The person opened a page of the browser in this tab.".into());
    }
    let params = json!({ "expression": code, "contextId": world, "returnByValue": true, "userGesture": gesture });
    let answer = receive(tabs::send(id, "Runtime.evaluate", params)?, time)?;
    match answer["exceptionDetails"]["exception"]["description"].as_str() {
        Some(error) => Err(error.lines().next().unwrap_or_default().trim_start_matches("Error: ").into()),
        None => Ok(answer["result"]["value"].clone()),
    }
}

fn scrub(id: i32, text: &str) -> Answer {
    let clean = script(id, &format!("rove.scrub({})", json!(text)))?;
    Ok(clean.as_str().unwrap_or_default().into())
}

fn act(hands: &Hands, code: &str) -> Answer {
    let done = evaluate(hands.0, code, true, ANSWER_TIME)?;
    settle(hands.0);
    Ok(format!("{}\n{}", done.as_str().unwrap_or_default(), page(hands.0)?))
}

fn wait(time: Duration, mut ready: impl FnMut() -> Result<bool, String>) -> Result<(), String> {
    let started = Instant::now();
    while !ready()? && started.elapsed() < time {
        sleep(Duration::from_millis(50));
    }
    Ok(())
}

/// Gives a click time to start a load, a load time to end, and a cookie banner time to go away.
fn settle(id: i32) {
    sleep(Duration::from_millis(300));
    let _ = wait(LOAD_TIME, || on_tab(id, |tab| !tab.is_loading()));
    sleep(Duration::from_millis(300));
}
