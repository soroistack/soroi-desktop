//! Made-up tasks for `--demo` and screenshots. Nothing runs and nothing is saved.

use serde_json::json;

use crate::format;
use crate::model::{Ask, Column, Kind, Need, Task};
use crate::store::Board;

pub fn board() -> Board {
    let home = dirs::home_dir().unwrap_or_default();
    let now = format::now();
    let mut tasks = Vec::new();
    let mut add = |title: &str, dir: &str, column: Column, need: Need, status: &str, ago: i64| {
        let id = tasks.len() as u64 + 1;
        let mut t = Task::new(id, title, home.join(dir), title);
        t.session = (column != Column::Todo).then(|| format!("demo-{id}"));
        t.set(column, need, status);
        t.created = now - ago - 600;
        t.updated = now - ago;
        tasks.push(t);
    };
    add("Add CSV export to Sheets", "Code/soroi", Column::Todo, Need::None, "", 0);
    add("Dark mode for the landing page", "Code/soroi-desktop", Column::Todo, Need::None, "", 0);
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

    let t = &mut tasks[4];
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
            "The workspace pins eframe 0.36.1 in the root Cargo.toml. All apps take it from there, so one update moves every app.\n\nI'll update the lock file first, then build Gangway to see what breaks.",
        ),
        (Kind::Tool, "Bash  cargo update -p eframe"),
    ] {
        t.push(k, s);
    }
    Board { tasks, folders: vec!["~/Code/soroi".into(), "~/Code/soroi-desktop".into()] }
}
