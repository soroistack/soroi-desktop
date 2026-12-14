// The Wayland bar, the tray and the Hyprland readers are Linux-only. The Linux build checks them.
#![cfg_attr(target_os = "macos", allow(dead_code))]

#[cfg(not(target_os = "macos"))]
mod bar;
#[cfg(target_os = "macos")]
#[path = "bar_mac.rs"]
mod bar;
mod demo;
mod format;
mod model;
mod render;
mod settings;
mod sources;
#[cfg(not(target_os = "macos"))]
mod tray;

use std::process::exit;

use render::paint::{Rgba, fill, rounded};
use render::{Hover, Painter, Target};
use settings::{Module, Settings};
use tiny_skia::Pixmap;

const HELP: &str = "skyline: a status bar for Hyprland, other wlroots compositors and macOS.

Usage:
  skyline                      show the bar on every output (or the ones in the settings)
  skyline --output DP-1        show it on these outputs only (repeat or use commas)
  skyline --demo               show sample data instead of reading the system
  skyline --preview FILE.png   draw the bar with sample data to a PNG, without Wayland
        [--width 1920] [--scale 1] [--hover MODULE] [--menu] [--tooltip MODULE]
  skyline --tray               list the tray items and their menus, then exit
  skyline --version

Settings live in ~/.config/skyline/settings, one `key = value` per line. Saved changes apply within a second:
  theme = rose-pine            or rose-pine-moon, catppuccin-mocha, tokyo-night, nord, system, ...
  output = DP-1, eDP-1         empty: every output
  position = top               or bottom
  left = clock | calendar | workspaces
  center = window
  right = tray | network battery | backlight | notifications volume updates
                               `|` starts a new pill; modules in one pill share it
  clock_format = %A   %d. %B %Y   %H:%M:%S
  font = Fira Sans             any installed family; empty: the bundled Geist
  font_size = 16               text px, 8 to 32; the bar, pills and icons grow with it
  volume.right_click = earshot <module>.<click|middle_click|right_click> runs a command;
                               an empty value turns a default off

Modules: clock calendar workspaces window tray network battery backlight notifications volume updates";

/// Where crash and bug reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://72b8b8d7d421e60fd6428acb9d396d28@errors.soroi.dev/desktop-skyline";

fn main() {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("skyline", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |f: &str| args.iter().any(|a| a == f);
    let opt = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).map(String::as_str);
    if has("--help") || has("-h") {
        print_out(HELP);
        return;
    }
    if has("--version") || has("-V") {
        print_out(&format!("skyline {}", env!("CARGO_PKG_VERSION")));
        return;
    }
    #[cfg(not(target_os = "macos"))]
    if has("--tray") {
        if let Err(e) = tray::dump() {
            eprintln!("skyline: tray: {e}");
            exit(1);
        }
        return;
    }
    let known = ["--output", "--demo", "--preview", "--width", "--scale", "--hover", "--menu", "--tooltip"];
    let mut skip = false;
    for a in &args {
        if skip {
            skip = false;
            continue;
        }
        if !known.contains(&a.as_str()) {
            eprintln!("skyline: unknown option {a}. See skyline --help.");
            exit(2);
        }
        skip = matches!(a.as_str(), "--output" | "--preview" | "--width" | "--scale" | "--hover" | "--tooltip");
    }

    let settings = Settings::load();
    if let Some(out) = opt("--preview") {
        preview(&settings, out, &opt);
        return;
    }
    let outputs = args
        .iter()
        .enumerate()
        .filter(|(_, a)| *a == "--output")
        .filter_map(|(i, _)| args.get(i + 1))
        .flat_map(|v| v.split(',').map(|s| s.trim().to_string()))
        .filter(|s| !s.is_empty())
        .collect();
    if let Err(e) = bar::run(settings, bar::Options { outputs, demo: has("--demo") }) {
        eprintln!("skyline: {e}");
        exit(1);
    }
}

/// Draws the demo bar, and optionally a menu or tooltip under it, on a dark backdrop.
fn preview<'a>(settings: &Settings, out: &str, opt: &dyn Fn(&str) -> Option<&'a str>) {
    let width: u32 = opt("--width").and_then(|s| s.parse().ok()).unwrap_or(1920);
    let scale: f32 = opt("--scale").and_then(|s| s.parse().ok()).unwrap_or(1.0);
    let painter = Painter::new(&settings.palette(), settings.font.as_deref(), settings.font_size);
    let mut model = demo::model();
    model.clock = bar::clock_text(&settings.clock_format);
    let hover_module = opt("--hover").and_then(Module::from_key);
    let hover = Hover(hover_module.map(Target::Module));
    let (bar, hits) = painter.bar(&model, settings, demo::OUTPUT, width, scale, &hover);

    let popup: Option<(Pixmap, f32)> = if std::env::args().any(|a| a == "--menu") {
        let x = hits.iter().find(|h| matches!(h.target, Target::Tray(_))).map_or(0.0, |h| (h.x0 + h.x1) / 2.0);
        Some((painter.menu(&demo::menu(), Some(1), scale), x))
    } else {
        opt("--tooltip").and_then(Module::from_key).and_then(|m| {
            let t = Target::Module(m);
            let lines = format::tooltip(&model, &t)?;
            let x = hits.iter().find(|h| h.target == t).map_or(0.0, |h| (h.x0 + h.x1) / 2.0);
            Some((painter.tooltip(&lines, scale), x))
        })
    };

    let extra = popup.as_ref().map_or(0, |(p, _)| p.height() + (14.0 * scale) as u32);
    let mut canvas = Pixmap::new(bar.width(), bar.height() + extra + (20.0 * scale) as u32).expect("preview size");
    let bg = Rgba(0.16, 0.14, 0.2, 1.0).mix(Rgba::of(settings.palette().overlay), 0.5);
    if let Some(r) = rounded(0.0, 0.0, canvas.width() as f32, canvas.height() as f32, 0.0) {
        fill(&mut canvas, &r, bg);
    }
    let paint = tiny_skia::PixmapPaint::default();
    canvas.draw_pixmap(0, 0, bar.as_ref(), &paint, tiny_skia::Transform::identity(), None);
    if let Some((p, x)) = popup {
        let px =
            (x * scale - p.width() as f32 / 2.0).clamp(4.0 * scale, (bar.width() - p.width()) as f32 - 4.0 * scale);
        canvas.draw_pixmap(
            px as i32,
            (bar.height() as f32 + 2.0 * scale) as i32,
            p.as_ref(),
            &paint,
            tiny_skia::Transform::identity(),
            None,
        );
    }
    if let Err(e) = canvas.save_png(out) {
        eprintln!("skyline: cannot write {out}: {e}");
        exit(1);
    }
    print_out(out);
}

/// Writes a line to stdout. `println!` panics when the reader is gone, like `skyline --tray | head`.
fn print_out(text: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stdout(), "{text}");
}
