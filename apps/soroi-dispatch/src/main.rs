mod accounts;
mod app;
mod claude;
mod cleanup;
mod demo;
mod format;
mod mcp;
mod model;
mod runner;
mod settings;
mod store;
mod theme;
mod usage;
mod views;

use eframe::egui;

const USAGE: &str = "usage: soroi-dispatch [--theme <name>] [--demo] [--open <task>] [--new]
       soroi-dispatch --list

  --theme    system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
             catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula
  --demo     Shows made-up tasks, for screenshots. Nothing runs and nothing is saved.
  --open     Starts on this task's view.
  --new      Starts with the \"New task\" form open.
  --list     Prints the board as text and exits.

Board keys: n new task, arrows or hjkl move, Enter open, Tab next card that needs you,
y allow, a always allow, d deny, s start, x stop or archive, Shift+arrows move a card, t theme.
Task keys: Enter send, Shift+Enter new line, Esc back to the board.

Tasks are saved in ~/.local/share/soroi-dispatch/tasks.json. Dispatch runs `claude`, so it uses your
own Claude Code login and subscription.";

fn main() -> Result<(), String> {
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
    if has("--list") {
        list(&if has("--demo") { demo::board() } else { store::load() });
        return Ok(());
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("soroi-dispatch: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Dispatch")
        .with_app_id("soroi-dispatch")
        .with_inner_size([1280.0, 800.0])
        .with_min_inner_size([900.0, 560.0]);
    // X11 shows it in the task bar. Wayland reads the icon from the desktop file.
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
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
