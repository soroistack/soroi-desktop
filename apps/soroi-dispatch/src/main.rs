#[macro_use]
extern crate soroi_desktop_report;

mod accounts;
mod app;
mod claude;
mod cleanup;
mod demo;
mod format;
mod graph;
mod history;
mod mcp;
mod model;
mod resets;
mod runner;
mod search;
mod settings;
mod skills;
mod stats;
mod store;
mod sweep;
mod theme;
mod ticket;
mod tokens;
mod update;
mod usage;
mod views;

use eframe::egui;

const USAGE: &str = "usage: soroi-dispatch [--theme <name>] [--demo] [--open <task>] [--new] [--resets]
       soroi-dispatch --list
       soroi-dispatch --spawn [--browser] [--title <title>] [<prompt>]
       soroi-dispatch --archive <task>...
       soroi-dispatch --done <task>...

  --theme    system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
             catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula
  --demo     Shows made-up tasks, for screenshots. Nothing runs and nothing is saved.
  --open     Starts on this task's view.
  --new      Starts with the \"New task\" form open.
  --resets   Starts with the limit resets open.
  --list     Prints the board as text and exits.
  --spawn    Adds a task that starts at once, in the current folder. The prompt comes from the
             argument or stdin. Claude uses it for \"make another chat for this\".
             --browser makes it a browser chat: Claude in Chrome on, Code Mode off. Its
             result goes back to the chat that made it.
  --archive  Archives these tasks, like Delete on a card. Search still finds them.
  --done     Marks these tasks done, like Ctrl+Enter in a task.

Board keys: n new task, arrows or hjkl move, Enter open, Tab next card that needs you,
y allow, a always allow, d deny, s start, x stop or archive, Shift+arrows move a card, t theme.
Task keys: Enter send, Shift+Enter new line, Esc back to the board.

Tasks are saved in ~/.local/share/soroi-dispatch/tasks.json. Dispatch runs `claude`, so it uses your
own Claude Code login and subscription.";

/// Where crash reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://b9eac1616f67bc6d2e0f937040ca8e22@monitor.soroi.dev/desktop-dispatch";

fn main() -> Result<(), String> {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("soroi-dispatch", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [flag, dir] = args.as_slice()
        && flag == "--runner"
    {
        std::process::exit(runner::main(std::path::Path::new(dir)));
    }
    let has = |f: &str| args.iter().any(|a| a == f);
    if has("-h") || has("--help") {
        println!("{USAGE}");
        return Ok(());
    }
    if has("-V") || has("--version") {
        println!("soroi-dispatch {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if has("--spawn") {
        return spawn(&args);
    }
    for verb in ["archive", "done"] {
        if has(&format!("--{verb}")) {
            return close(&args, verb);
        }
    }
    if has("--list") {
        list(&if has("--demo") { demo::board() } else { store::load() });
        return Ok(());
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("soroi-dispatch: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    // Two windows would each save their own board, and the last one to save drops the other's tasks.
    let _lock = if opts.demo { None } else { store::lock() };
    if !opts.demo && _lock.is_none() {
        store::ask_raise();
        eprintln!("soroi-dispatch: Dispatch is already open");
        return Ok(());
    }
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Dispatch")
        .with_app_id("soroi-dispatch")
        .with_inner_size([1280.0, 800.0])
        .with_min_inner_size([480.0, 480.0]);
    // X11 shows it in the task bar. Wayland reads the icon from the desktop file.
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    let viewport = crate::theme::window::viewport(viewport);
    let native = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native("Dispatch", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts)))))
        .map_err(|e| e.to_string())
}

fn icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icons/soroi-dispatch-256.png")));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData { rgba: buf, width: info.width, height: info.height })
}

/// `--spawn`: puts the task in the inbox, and the window starts it. Inside a Dispatch turn the
/// runner sets `DISPATCH_TASK` and `DISPATCH_LOGIN`, so the new chat links back and uses the same login.
fn spawn(args: &[String]) -> Result<(), String> {
    let mut title = None;
    let mut words = Vec::new();
    let browser = args.iter().any(|a| a == "--browser");
    let mut it = args.iter().filter(|a| *a != "--spawn" && *a != "--browser");
    while let Some(a) = it.next() {
        if a == "--title" {
            title = Some(it.next().ok_or("--title needs a value")?.clone());
        } else {
            words.push(a.clone());
        }
    }
    let mut prompt = words.join(" ");
    if prompt.trim().is_empty() {
        std::io::Read::read_to_string(&mut std::io::stdin(), &mut prompt).map_err(|e| e.to_string())?;
    }
    let prompt = prompt.trim();
    if prompt.is_empty() {
        return Err("--spawn needs a prompt, as an argument or on stdin".into());
    }
    let title = title.filter(|t| !t.trim().is_empty()).unwrap_or_else(|| model::title_from(prompt));
    let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
    let mut task =
        serde_json::json!({ "title": title.trim(), "cwd": cwd, "prompt": prompt, "start": true, "browser": browser });
    if let Ok(login) = std::env::var("DISPATCH_LOGIN")
        && !login.is_empty()
    {
        task["account"] = login.into();
    }
    if let Some(from) = std::env::var("DISPATCH_TASK").ok().and_then(|v| v.parse::<u64>().ok()) {
        task["from"] = from.into();
    }
    send(&task)?;
    println!("Sent \"{}\" to Dispatch. It starts as a new card when Dispatch is open.", title.trim());
    Ok(())
}

/// `--archive` and `--done`: asks the window to close these cards. It owns the board, so it does the work.
fn close(args: &[String], verb: &str) -> Result<(), String> {
    let board = store::load();
    let mut ids = Vec::new();
    for a in args.iter().filter(|a| **a != format!("--{verb}")) {
        let id: u64 = a.trim_start_matches('#').parse().map_err(|_| format!("{a} is not a task number"))?;
        let t = board.tasks.iter().find(|t| t.id == id && !t.archived).ok_or(format!("no open task #{id}"))?;
        if t.column == model::Column::Working || t.ask.is_some() {
            return Err(format!("#{id} still works or waits for a permission. Nothing was closed."));
        }
        ids.push(id);
    }
    if ids.is_empty() {
        return Err(format!("--{verb} needs a task number"));
    }
    send(&serde_json::json!({ verb: ids }))?;
    let list = ids.iter().map(|i| format!("#{i}")).collect::<Vec<_>>().join(", ");
    println!("Asked Dispatch to {} {list}.", if verb == "done" { "mark done" } else { verb });
    Ok(())
}

/// Puts one JSON file in the inbox. The window reads it.
fn send(v: &serde_json::Value) -> Result<(), String> {
    let dir = dirs::data_dir().ok_or("no data folder")?.join("soroi-dispatch").join("inbox");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let name = format!("{stamp}-{}", std::process::id());
    // The window reads only .json files, so it never sees a half-written one.
    let tmp = dir.join(format!("{name}.tmp"));
    std::fs::write(&tmp, v.to_string()).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dir.join(format!("{name}.json"))).map_err(|e| e.to_string())
}

/// `--list`: one block per column, one line per card.
fn list(b: &store::Board) {
    let open: Vec<&model::Task> = b.tasks.iter().filter(|t| !t.archived).collect();
    if open.is_empty() {
        println!("No tasks. Start soroi-dispatch and press n.");
        return;
    }
    for c in model::Column::ALL {
        let cards: Vec<_> = open.iter().filter(|t| t.column == c).collect();
        if cards.is_empty() {
            continue;
        }
        println!("{} ({})", c.label(), cards.len());
        for t in cards {
            let folder = format::folder_name(&t.cwd);
            let status = if t.status.is_empty() { String::new() } else { format!("  {}", format::line(&t.status, 80)) };
            println!("  #{} {}  [{folder}]{status}", t.id, t.title);
        }
    }
}
