//! Made-up threads for `--demo` and screenshots. Nothing is saved and nothing is posted.

use chrono::{Duration, Utc};
use serde_json::Value;

use crate::account::Account;
use crate::model::{Item, Run, State, Step};

pub fn account() -> Account {
    Account {
        server: "https://campaigns.soroi.dev".into(),
        token: String::new(),
        workspace: "Põhjala Stuudio".into(),
        email: "liis@pohjala.example".into(),
    }
}

pub fn state() -> State {
    let item = |id: &str, network: &str, url: &str, title: &str, why: &str, draft: &str| Item {
        id: id.into(),
        kind: if url.is_empty() { "post" } else { "reply" }.into(),
        network: network.into(),
        url: (!url.is_empty()).then(|| url.into()),
        title: title.into(),
        why: why.into(),
        draft: draft.into(),
        status: "waiting".into(),
        ..Item::default()
    };
    let now = Utc::now();
    let step = |minutes: i64, text: &str| Step { at: now - Duration::minutes(minutes), text: text.into() };
    let mut sent = item(
        "e",
        "bluesky",
        "https://bsky.app/profile/tonu.example/post/3k",
        "Anyone know a time tracker without an account?",
        "",
        "",
    );
    sent.status = "sent".into();
    sent.decided_at = Some(now - Duration::hours(26));
    let mut skipped = item("f", "x", "https://x.com/marek/status/42", "What do you all use for invoices?", "", "");
    skipped.status = "skipped".into();
    skipped.decided_at = Some(now - Duration::hours(27));
    State {
        url: "https://campaigns.soroi.dev".into(),
        brief: "Skyline and Time".into(),
        accounts: vec![("reddit".into(), "pohjala_liis".into())],
        daily_at: Some("09:00".into()),
        waiting: vec![
            item(
                "a",
                "reddit",
                "https://www.reddit.com/r/hyprland/comments/abc/bar",
                "Which status bar works well with three monitors?",
                "They want one bar per monitor and no config files, which Skyline does.",
                "One bar per monitor is the part most bars leave to you. Waybar can do it, but you write an output block \
                 for each screen.\n\nI made Skyline, which adds a bar to each monitor by itself. It is free, and you set it \
                 up in a window instead of a file.",
            ),
            item(
                "b",
                "hackernews",
                "https://news.ycombinator.com/item?id=1",
                "Ask HN: How do you track hours for clients?",
                "Several people ask for a timer that keeps its data on the computer.",
                "A timer in the bar, and a rule that no entry is shorter than 30 minutes. I wrote mine (Time, it is free) \
                 because I kept forgetting to press stop. It asks what I did when I come back to the computer.",
            ),
            item(
                "c",
                "linkedin",
                "https://www.linkedin.com/feed/update/1",
                "Small studios: how do you round billed time?",
                "Time has a rule for the smallest entry, and that is the question.",
                "We bill at least 30 minutes per task and round up to 15. I ended up building that rule into our own timer.",
            ),
        ],
        decided: vec![sent, skipped],
        runs: vec![Run {
            id: "r".into(),
            started_at: now - Duration::minutes(34),
            state: "done".into(),
            summary: "Found 3 threads that fit. Skipped 5 where someone had already given the same answer.".into(),
            items: 3,
            steps: vec![
                step(33, "Read the brief: Skyline and Time."),
                step(31, "Searched Reddit for status bars, 12 threads, 1 fits."),
                step(27, "Searched LinkedIn for billed time, 6 posts, 1 fits."),
                step(22, "Searched Hacker News for time tracking, 9 threads, 1 fits."),
            ],
        }],
        ..State::default()
    }
}

/// Plays the server for a click in the demo.
pub fn change(state: &mut State, action: &str, body: &Value) {
    let id = body["itemId"].as_str().unwrap_or_default();
    let all = state.waiting.extract_if(.., |i| i.id == id).chain(state.outgoing.extract_if(.., |i| i.id == id));
    let Some(mut item) = all.collect::<Vec<_>>().pop() else { return };
    item.decided_at = Some(Utc::now());
    match action {
        "approve" => {
            item.status = "approved".into();
            item.text = body["text"].as_str().map(str::to_string);
            state.outgoing.push(item);
        }
        "reopen" => {
            item.status = "waiting".into();
            state.waiting.insert(0, item);
        }
        _ => {
            item.status = if action == "skip" { "skipped" } else { "sent" }.into();
            state.decided.insert(0, item);
        }
    }
}
