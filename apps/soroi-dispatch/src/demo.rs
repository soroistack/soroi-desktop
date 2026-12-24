//! Made-up tasks for `--demo` and screenshots. Nothing runs and nothing is saved.

use serde_json::json;

use crate::accounts::Account;
use crate::format;
use crate::model::{Ask, Column, Kind, Need, Task};
use crate::resets::{Grant, Resets};
use crate::store::{Board, Usage};

/// Two made-up logins, like plain `claude` and a `claudep` alias.
pub fn accounts() -> Vec<Account> {
    let home = dirs::home_dir().unwrap_or_default();
    vec![
        Account {
            name: "claude".into(),
            dir: None,
            email: "you@work.example".into(),
            label: "Work".into(),
            plan: Some(("Max 20x", 200.0)),
        },
        Account {
            name: "claudep".into(),
            dir: Some(home.join(".claude-personal")),
            email: "you@home.example".into(),
            label: "Personal".into(),
            plan: Some(("Pro", 20.0)),
        },
    ]
}

/// Made-up limit resets: a monthly one that ends soon, a model launch one and a used one.
pub fn resets() -> std::collections::HashMap<String, Resets> {
    let now = format::now();
    let grant = |label: &str, left, clears: &[&str], days: i64, weekly| Grant {
        label: label.into(),
        left,
        total: 1,
        clears: clears.iter().map(|c| c.to_string()).collect(),
        starts_at: now - 20 * 86400,
        ends_at: now + days * 86400,
        usable_now: left > 0,
        gives_back_weekly: weekly,
    };
    let full = ["five_hour", "seven_day", "seven_day_overage_included"];
    let model = ["five_hour", "seven_day_overage_included"];
    let launch = "New model launch: one reset for Max plans";
    let work = vec![grant("One full limit reset (November)", 0, &full, 3, false), grant(launch, 1, &model, 92, true)];
    let personal =
        vec![grant("One full limit reset (November)", 1, &full, 3, false), grant(launch, 1, &model, 92, true)];
    let sum = |g: &Vec<Grant>| Resets {
        left: g.iter().filter(|g| g.usable_now).map(|g| g.left).sum(),
        use_by: g.iter().filter(|g| g.usable_now).map(|g| g.ends_at).min().unwrap_or(0),
        grants: g.clone(),
    };
    [("claude".to_string(), sum(&work)), ("claudep".to_string(), sum(&personal))].into()
}

pub fn board() -> Board {
    let home = dirs::home_dir().unwrap_or_default();
    let now = format::now();
    let mut tasks = Vec::new();
    let mut add = |title: &str, dir: &str, column: Column, need: Need, status: &str, ago: i64| {
        let id = tasks.len() as u64 + 1;
        let mut t = Task::new(id, title, home.join(dir), title);
        t.session = Some(format!("demo-{id}"));
        t.account = if id.is_multiple_of(3) { "claude" } else { "claudep" }.into();
        t.model = "claude-opus-5-5".into();
        t.effort = "high".into();
        t.set(column, need, status);
        t.created = now - ago - 600;
        t.updated = now - ago;
        t.entered = now - ago;
        tasks.push(t);
    };
    add("Fix the flaky login test", "Code/soroi", Column::Working, Need::None, "Bash pnpm vitest run auth", 20);
    add(
        "Rename Copydeck strings to Translate",
        "Code/soroi",
        Column::Working,
        Need::None,
        "Edit apps/translate/src/routes/index.tsx",
        90,
    );
    add(
        "Upgrade eframe in Gangway",
        "Code/soroi-desktop",
        Column::NeedsYou,
        Need::Ask,
        "Allow Bash: cargo update -p eframe?",
        260,
    );
    add(
        "Pick the icon color for Dispatch",
        "Code/soroi-desktop",
        Column::NeedsYou,
        Need::Question,
        "Gold or foam for the tile? Gold matches the Needs you column.",
        600,
    );
    add(
        "Preview build of Notes",
        "Code/soroi",
        Column::NeedsYou,
        Need::Failed,
        "pnpm build stops on a type error in editor.tsx",
        1500,
    );
    add(
        "Bump Geist in the theme crate",
        "Code/soroi-desktop",
        Column::Done,
        Need::None,
        "Geist 1.4 in crates/theme, all apps build",
        3000,
    );
    add(
        "Remove the old Kanbanana redirects",
        "Code/soroi",
        Column::Done,
        Need::None,
        "Redirects gone, 3 routes removed",
        9000,
    );
    add(
        "Explain the Deploy plan approvals",
        "Code/soroi",
        Column::Done,
        Need::None,
        "Plans wait in pending_approvals until a member approves",
        86_400,
    );

    let t = &mut tasks[2];
    t.ask = Some(Ask {
        request_id: "demo".into(),
        tool: "Bash".into(),
        summary: "cargo update -p eframe".into(),
        input: json!({ "command": "cargo update -p eframe" }),
        suggestions: json!([]),
    });
    t.prompt = "Upgrade eframe in Gangway to the newest version and fix what breaks.".into();
    for (k, s) in [
        (Kind::You, "Upgrade eframe in Gangway to the newest version and fix what breaks."),
        (Kind::Claude, "I'll check which eframe version the workspace uses, then update it."),
        (Kind::Tool, "Read  Cargo.toml"),
        (Kind::Tool, "Grep  eframe"),
        (
            Kind::Claude,
            "## Plan\n\nThe workspace pins `eframe 0.36.1` in the root **Cargo.toml**. All apps take it from there, so one update moves every app. The [egui changelog](https://github.com/emilk/egui/blob/main/CHANGELOG.md) lists two breaking changes:\n\n- `Context::style` is now *read only*\n- `Frame::none()` became `Frame::NONE`\n\n| App | Uses style | Uses Frame | Note |\n|---|---|---|---|\n| Gangway | yes | 4 | The host list reads `ctx.style()` in three places and sets spacing there, so each one needs `ctx.style_mut()` or a local copy of the style. |\n| Burrow | no | 11 | Only `Frame::none()` calls, a plain rename. |\n\nI'll update the lock file first, then build Gangway to see what breaks:\n\n```sh\ncargo update -p eframe\ncargo build -p soroi-gangway\n```",
        ),
        (Kind::Tool, "Bash  cargo update -p eframe"),
    ] {
        t.push(k, s);
    }
    let usage = |five_hour, seven_day, hours: i64| Usage {
        five_hour,
        seven_day,
        five_reset: now + hours * 3600 + 1800,
        seven_reset: now + 3 * 86400,
    };
    let limits = [("claude".to_string(), usage(0.16, 0.45, 1)), ("claudep".to_string(), usage(0.86, 0.61, 3))];
    for (title, id) in [("Upgrade eframe", "KAA-31"), ("Fix the flaky", "TSC-212"), ("Remove the old Kanbanana", "#48")]
    {
        if let Some(t) = tasks.iter_mut().find(|t| t.title.starts_with(title)) {
            t.ticket = id.into();
        }
    }
    if let Some(t) = tasks.iter_mut().find(|t| t.title.starts_with("Remove the old Kanbanana")) {
        t.previews.push("http://soroi.localhost:3000/issues".into());
    }
    let cleaned = vec![crate::store::Cleaned { title: "Bump the AUR package for Burrow".into(), at: now - 3 * 3600 }];
    Board { tasks, limits: limits.into(), last_id: 0, cleaned }
}

/// The next made-up tool call of a working task.
pub fn step(board: &mut Board, beat: u64) {
    const STEPS: [&str; 9] = [
        "Read  apps/auth/src/login.ts",
        "Edit  apps/auth/src/password.ts",
        "Edit  apps/auth/src/session.ts",
        "Bash  pnpm vitest run auth",
        "Write  apps/translate/src/lib/names.ts",
        "Edit  apps/translate/src/lib/strings.ts",
        "Bash  pnpm typecheck",
        "Edit  apps/translate/src/routes/index.tsx",
        "Edit  apps/auth/src/login.test.ts",
    ];
    let mut working: Vec<&mut Task> = board.tasks.iter_mut().filter(|t| t.column == Column::Working).collect();
    let n = working.len() as u64;
    if n > 0 {
        working[(beat * 5 % 7 % n) as usize].push_script(STEPS[(beat * 4 % 9) as usize]);
    }
}

/// Made-up token use for the last 30 days: Dispatch, terminal and script sessions.
pub fn token_rows() -> Vec<crate::tokens::Row> {
    use crate::tokens::{Counts, Row};
    let today = crate::tokens::day_of(format::now());
    let sessions = board().tasks.iter().filter_map(|t| t.session.clone()).collect::<Vec<_>>();
    let mut rows = Vec::new();
    for back in 0..30i64 {
        // A steady made-up wave, so the chart has shape without a random number source.
        let k = ((back * 7 + 3) % 11) as u64 + if back % 7 >= 5 { 0 } else { 6 };
        let counts = |scale: u64| Counts {
            requests: 40 * scale,
            input: 900 * scale,
            output: 52_000 * scale,
            write_5m: 0,
            write_1h: 210_000 * scale,
            read: 3_400_000 * scale,
        };
        let session = sessions.get(back as usize % sessions.len().max(1)).cloned().unwrap_or_default();
        for (session, entry, model, scale) in [
            (session, "sdk-cli", "claude-opus-5-5", k),
            ("term".to_string(), "cli", "claude-opus-5-5", k / 3 + 1),
            ("job".to_string(), "sdk-cli", "claude-haiku-5-5", (k % 4) / 2),
        ] {
            if scale > 0 {
                rows.push(Row {
                    day: today - back,
                    session,
                    entrypoint: entry.into(),
                    model: model.into(),
                    counts: counts(scale),
                });
            }
        }
    }
    rows
}

/// Made-up finished tasks from the last 30 days, as cleanup leaves them in the history.
pub fn history() -> Vec<crate::history::Record> {
    let now = format::now();
    let home = dirs::home_dir().unwrap_or_default();
    let folders = ["Code/shop", "Code/shop", "Code/api", "Code/site", "Code/shop/.claude/worktrees/fix-cart"];
    (0..46u64)
        .map(|i| {
            let back = (i * 13 % 29) as i64;
            let created = now - back * 86_400 - 3600 * (2 + (i % 5) as i64);
            crate::history::Record {
                id: 1000 + i,
                title: format!("Earlier task {i}"),
                cwd: home.join(folders[i as usize % folders.len()]),
                login: if i % 4 == 0 { "claude".into() } else { "claudep".into() },
                session: String::new(),
                created,
                done: created + 1200 + (i as i64 % 7) * 2400,
                from_log: false,
            }
        })
        .collect()
}
