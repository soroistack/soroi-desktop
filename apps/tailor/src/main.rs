#[macro_use]
extern crate soroi_desktop_report;

mod app;
mod demo;
mod draft;
mod settings;
mod state;
mod sys;
mod theme;
mod views;
mod worker;

use eframe::egui;

const USAGE: &str = "usage: tailor [--page <name>] [--theme <name>] [--demo]

  --page    appearance (default), fonts, cursor, keyboard, shortcuts, pointer, display, apps
            or network (shortcuts needs Hyprland with a hyprland.lua)
  --theme   Tailor's own colors: system (default), rose-pine, rose-pine-moon, rose-pine-dawn,
            catppuccin-mocha, catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula
  --demo    Shows made-up settings and changes nothing, for screenshots.
  --status  Prints the color scheme, themes, fonts, keyboard layouts, night light and default apps.
  --set     Changes one setting without a window:
              scheme dark|light|default
              night off|on|schedule
              keyboard <layouts, like us,ru>
              default browser|mail|files|terminal|text|images|video|music|pdf|sheets|docs|markdown|code <app>
  --print   Prints the tailor.lua that Tailor would write from the current settings.

Every change applies at once. GTK settings go to gsettings and settings.ini, Qt settings to
qt6ct, qt5ct and Kvantum, Hyprland settings to ~/.config/hypr/tailor.lua.
Keys: Ctrl+1..9 or Ctrl+Up/Down switch pages, F5 reads everything again.";

/// Where crash reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://5a0f20d9d3de119e9a6f7c41d3ff00ba@monitor.soroi.dev/desktop-tailor";

fn main() -> Result<(), String> {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("tailor", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("tailor {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("--status") => {
            print_status(&state::read(&sys::Paths::system()));
            return Ok(());
        }
        Some("--set") => return set(&args[1..]),
        Some("--print") => {
            let s = state::read(&sys::Paths::system());
            print!("{}", sys::hypr::render(&s.sidecar()));
            return Ok(());
        }
        _ => {}
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("tailor: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Tailor")
        .with_app_id("tailor")
        .with_inner_size([1240.0, 820.0])
        .with_min_inner_size([480.0, 480.0]);
    // X11 shows it in the task bar. Wayland reads the icon from the desktop file.
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    let viewport = crate::theme::window::viewport(viewport);
    let mut native = eframe::NativeOptions { viewport, ..Default::default() };
    if opts.screenshot.is_some() {
        // Without vsync the app renders on a hidden workspace too.
        native.glow_options.vsync = false;
    }
    eframe::run_native("Tailor", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts))))).map_err(|e| e.to_string())
}

fn icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icons/tailor-256.png")));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData { rgba: buf, width: info.width, height: info.height })
}

fn print_status(s: &state::Snapshot) {
    let g = &s.gtk;
    println!("scheme    {}", g.scheme.label());
    println!("theme     {}  icons {}", g.theme, g.icons);
    println!("font      {}  monospace {}", g.font, g.mono);
    println!("cursor    {} {}", g.cursor, g.cursor_size);
    let variant = if s.input.kb_variant.is_empty() { String::new() } else { format!(" ({})", s.input.kb_variant) };
    println!("keyboard  {}{variant}", s.input.kb_layout);
    println!("night     {}, {} K", s.night.mode.label(), s.night.temperature);
    for c in &s.apps {
        let name = c.current.as_ref().and_then(|id| c.apps.iter().find(|a| &a.id == id)).map_or("not set", |a| a.name.as_str());
        println!("default   {}: {name}", c.cat.label());
    }
}

/// `--set`: the same changes the pages make.
fn set(args: &[String]) -> Result<(), String> {
    use sys::apps::Cat;
    use worker::Change;
    let paths = sys::Paths::system();
    let s = state::read(&paths);
    let mut sidecar = s.sidecar();
    let arg = |i: usize| args.get(i).map(|a| a.trim().to_lowercase()).ok_or("--set needs a setting and a value");
    let change = match arg(0)?.as_str() {
        "scheme" => Change::Gtk(sys::gtk::Set::Scheme(match arg(1)?.as_str() {
            "dark" => sys::gtk::Scheme::Dark,
            "light" => sys::gtk::Scheme::Light,
            "default" => sys::gtk::Scheme::Default,
            _ => return Err("scheme takes dark, light or default".into()),
        })),
        "night" => {
            let mode = match arg(1)?.as_str() {
                "off" => sys::light::Mode::Off,
                "on" => sys::light::Mode::Always,
                "schedule" => sys::light::Mode::Schedule,
                _ => return Err("night takes off, on or schedule".into()),
            };
            sidecar.night_light = mode != sys::light::Mode::Off;
            Change::Night(sys::light::Night { mode, ..s.night.clone() })
        }
        "keyboard" => {
            let layouts = arg(1)?.replace(' ', "");
            // One variant per layout. Keep the old variants of the layouts that stay.
            let old: Vec<(&str, &str)> = s.input.kb_layout.split(',').zip(s.input.kb_variant.split(',').chain(std::iter::repeat(""))).collect();
            let variants: Vec<&str> = layouts.split(',').map(|l| old.iter().find(|(o, _)| *o == l).map_or("", |(_, v)| *v)).collect();
            let input = sys::hypr::Input { kb_layout: layouts.clone(), kb_variant: variants.join(","), ..s.input.clone() };
            sidecar.input = input.clone();
            Change::Input(input)
        }
        "default" => {
            let cat = [
                ("browser", Cat::Browser),
                ("mail", Cat::Mail),
                ("files", Cat::Files),
                ("terminal", Cat::Terminal),
                ("text", Cat::Text),
                ("images", Cat::Images),
                ("video", Cat::Video),
                ("music", Cat::Music),
                ("pdf", Cat::Pdf),
                ("sheets", Cat::Sheets),
                ("docs", Cat::Docs),
                ("markdown", Cat::Markdown),
                ("code", Cat::Code),
            ]
            .into_iter()
            .find(|(k, _)| *k == arg(1).unwrap_or_default())
            .map(|(_, c)| c)
            .ok_or("default takes browser, mail, files, terminal, text, images, video, music, pdf, sheets, docs, markdown or code")?;
            let want = args.get(2..).ok_or("default needs an app")?.join(" ").to_lowercase();
            let choice = s.apps.iter().find(|c| c.cat == cat).ok_or("no apps for this")?;
            let app = choice
                .apps
                .iter()
                .find(|a| a.id.to_lowercase() == want || a.name.to_lowercase() == want)
                .or_else(|| choice.apps.iter().find(|a| a.name.to_lowercase().contains(&want)))
                .ok_or_else(|| {
                    let names: Vec<&str> = choice.apps.iter().map(|a| a.name.as_str()).collect();
                    format!("no app like \"{want}\"; it can be {}", names.join(", "))
                })?;
            println!("{}: {}", cat.label(), app.name);
            Change::Default(cat, app.id.clone())
        }
        other => return Err(format!("unknown setting {other}")),
    };
    let note = worker::apply(&paths, s.provider, &change, &sidecar)?;
    println!("{}", if note.is_empty() { "Saved." } else { &note });
    Ok(())
}
