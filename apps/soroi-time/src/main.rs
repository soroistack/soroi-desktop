#[macro_use]
extern crate soroi_desktop_report;

mod account;
mod app;
mod autostart;
mod backend;
mod demo;
mod icon;
mod local;
#[cfg(target_os = "macos")]
mod menubar;
mod model;
mod remote;
mod settings;
mod signin;
mod theme;
#[cfg(target_os = "linux")]
mod tray;
mod tray_menu;
mod views;
mod window;

use chrono::Utc;
use eframe::egui;

use crate::backend::{Backend, Cmd, Failure};

const USAGE: &str = "usage: soroi-time [--popover | --window | --tray | --status | --toggle | --start <project or text>]
                  [--projects | --hyprland] [--demo] [--settings] [--theme <name>]

  (none)    Opens the timer. On Linux it is a popover: Esc or a click elsewhere closes it.
  --popover Opens the timer as a popover, or closes it when it is open. Bind it to a key or a bar click.
  --window  Opens the timer as a normal window that stays open.
  --tray    Shows the timer in the tray (Linux) or the menu bar (macOS), with start and stop in its menu.
  --status  Prints the running timer, like `1:23:45 Code review · Website`, or nothing. For status bars.
  --toggle  Stops the running timer, or starts the last one again. For a keyboard shortcut.
  --start   Starts a timer. A project name or id starts that project with its newest description.
            Other text starts a timer with that description.
  --projects
            Prints the projects, one per line: id, name and client, split by tabs. For Beacon.
  --hyprland Prints the Hyprland window rule that puts the popover under the bar, at the top right.
  --demo    Shows made-up hours kept in memory, for screenshots. Nothing is saved.
  --settings Opens on Settings.
  --theme   system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
            catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula

Hours are saved in ~/.local/share/soroi-time/time.json. Connect Soroi in Settings to use the timer of
your Soroi Time workspace at time.soroi.dev instead.";

const POPOVER_W: f32 = 380.0;
const POPOVER_H: f32 = 660.0;

const HYPRLAND: &str = r#"-- ~/.config/hypr/hyprland.lua: show the Time popover under the bar, at the top right.
hl.window_rule({
  name = "soroi-time-popover",
  match = { class = "^(soroi-time)$" },
  float = true,
  pin = true,
  size = "380 660",
  move = "(monitor_w-window_w-5) 43",
})"#;

fn fail(e: impl std::fmt::Display) -> ! {
    eprintln!("soroi-time: {e}");
    std::process::exit(1);
}

fn bad_usage(e: impl std::fmt::Display) -> ! {
    eprintln!("soroi-time: {e}\n\n{USAGE}");
    std::process::exit(2);
}

/// Where crash reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://0b131ef2bcbf2e76e8168f694311bb7e@monitor.soroi.dev/desktop-time";

fn main() {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("soroi-time", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |a: &str| args.iter().any(|x| x == a);
    if has("-h") || has("--help") {
        println!("{USAGE}");
        return;
    }
    if has("-V") || has("--version") {
        println!("soroi-time {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let mut theme = None;
    let mut start = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--theme" => {
                i += 1;
                let key = args.get(i).map(String::as_str).unwrap_or_default();
                theme = Some(theme::Choice::from_key(key).unwrap_or_else(|| bad_usage(format!("unknown theme {key}"))));
            }
            "--start" => {
                i += 1;
                start = Some(args.get(i).cloned().unwrap_or_else(|| bad_usage("--start needs a value")));
            }
            "--tray" | "--status" | "--toggle" | "--projects" | "--demo" | "--settings" | "--popover" | "--window"
            | "--hyprland" => {}
            other => bad_usage(format!("unknown argument {other}")),
        }
        i += 1;
    }
    if let Some(text) = start {
        return once(Once::Start(text));
    }
    if has("--hyprland") {
        println!("{HYPRLAND}");
        return;
    }
    if has("--projects") {
        return once(Once::Projects);
    }
    if has("--status") || has("--toggle") {
        return once(if has("--toggle") { Once::Toggle } else { Once::Status });
    }
    if has("--tray") {
        #[cfg(target_os = "linux")]
        let res = tray::run();
        #[cfg(target_os = "macos")]
        let res = menubar::run();
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        let res: Result<(), String> = Err("the tray needs Linux or macOS".into());
        if let Err(e) = res {
            fail(e);
        }
        return;
    }
    // On Linux the timer opens as a popover, for a quick start or stop. macOS opens a window from the menu bar.
    let popover = if has("--window") { false } else { has("--popover") || cfg!(target_os = "linux") };
    if has("--popover") && window::close() {
        return;
    }
    let _guard = window::claim();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Time")
        // The popover's window rule matches its app ID, so the window needs its own.
        .with_app_id(if popover { "soroi-time" } else { "soroi-time-window" })
        .with_inner_size([POPOVER_W, POPOVER_H])
        .with_min_inner_size([340.0, 440.0]);
    // X11 shows it in the task bar. Wayland reads the icon from the desktop file.
    if let Some(p) = icon::app() {
        viewport = viewport.with_icon(egui::IconData { rgba: p.rgba, width: p.width, height: p.height });
    }
    let viewport = if popover { viewport.with_decorations(false) } else { crate::theme::window::viewport(viewport) };
    #[cfg(target_os = "macos")]
    let viewport = if popover { viewport.with_window_level(egui::WindowLevel::AlwaysOnTop) } else { viewport };
    let native = eframe::NativeOptions { viewport, ..Default::default() };
    let opts = app::Options { demo: has("--demo"), theme, settings: has("--settings"), popover };
    if let Err(e) = eframe::run_native("Time", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts))))) {
        fail(e);
    }
}

enum Once {
    Status,
    Toggle,
    Start(String),
    Projects,
}

/// `--status`, `--toggle`, `--start` and `--projects`: one call, no window.
fn once(job: Once) {
    let mut backend = Backend::from_saved().unwrap_or_else(|e| fail(e));
    let explain = |f: Failure| match f {
        Failure::SignedOut => fail("Soroi Time refused the token. Connect again in the app's Settings."),
        Failure::Other(e) => fail(e),
    };
    let mut state = backend.run(&Cmd::Refresh).unwrap_or_else(explain);
    let cmd = match job {
        Once::Status => None,
        Once::Toggle => Some(tray_menu::toggle_cmd(&state)),
        Once::Start(text) => Some(start_cmd(&state, &text)),
        Once::Projects => {
            for p in &state.projects {
                let client = p.client.as_deref().unwrap_or("Soroi Time");
                println!("{}\t{}\t{}", p.id, p.name.replace('\t', " "), client.replace('\t', " "));
            }
            return;
        }
    };
    if let Some(cmd) = cmd {
        state = backend.run(&cmd).unwrap_or_else(explain);
    }
    if let Some(r) = &state.running {
        let work = model::Work { description: r.description.clone(), project_id: r.project_id.clone() };
        println!("{} {}", model::clock(r.length_ms(Utc::now())), state.label(&work));
    }
}

/// A project id or name starts that project with its newest description. Other text is the description.
fn start_cmd(state: &model::State, text: &str) -> Cmd {
    let text = text.trim();
    let Some(p) = state.projects.iter().find(|p| p.id == text || p.name.eq_ignore_ascii_case(text)) else {
        return Cmd::Start { description: text.to_string(), project_id: None };
    };
    let project_id = Some(p.id.clone());
    let description =
        state.recent.iter().find(|w| w.project_id == project_id).map(|w| w.description.clone()).unwrap_or_default();
    Cmd::Start { description, project_id }
}

#[cfg(test)]
mod tests {
    use super::*;
    use model::{Project, State, Work};

    #[test]
    fn start_finds_the_project_or_takes_the_text() {
        let project = |id: &str, name: &str| Project {
            id: id.into(),
            name: name.into(),
            client: None,
            color: "teal".into(),
            bill_percent: 100,
        };
        let state = State {
            projects: vec![project("p1", "Website"), project("p2", "Docs")],
            recent: vec![Work { description: "Review".into(), project_id: Some("p1".into()) }],
            ..State::default()
        };
        let start = |d: &str, p: Option<&str>| Cmd::Start { description: d.into(), project_id: p.map(String::from) };
        assert_eq!(start_cmd(&state, "website"), start("Review", Some("p1")));
        assert_eq!(start_cmd(&state, "p2"), start("", Some("p2")));
        assert_eq!(start_cmd(&state, " Write the report "), start("Write the report", None));
    }
}
