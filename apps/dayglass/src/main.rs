mod account;
mod app;
mod demo;
mod expand;
mod ics;
mod local;
#[cfg(target_os = "macos")]
mod menubar;
mod notes;
mod notify;
mod remind;
mod settings;
mod signin;
mod single;
mod soroi;
mod store;
mod sync;
mod theme;
mod tz;
mod views;
mod waybar;

use eframe::egui;

const USAGE: &str = "usage: dayglass [--toggle | --popover] [--theme <name>] [--demo]
       dayglass --window
       dayglass --waybar | --remind | --sync | --hyprland

  On macOS, dayglass with no options puts the next event in the menu bar. A click on it opens the
  calendar.

  --toggle    Opens the calendar as a popover, or closes it when it is open. Bind it to a bar click.
  --popover   Opens the calendar as a popover. It closes when it loses focus.
  --window    Opens the full calendar: a large month with the events in it, and the day beside it.
  --waybar    Prints JSON for a waybar custom module: the next event, today and tomorrow in the tooltip.
  --remind    Sends the desktop notifications for Remind me, from events and from pages in Notes. It keeps
              running. The bar, the calendar and Notes start it when there is something to remind of.
  --sync      Downloads every calendar feed now and prints the result.
  --hyprland  Prints the Hyprland window rule and the waybar config for the popover.
  --theme     system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
              catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula
  --demo      Shows made-up calendars, for screenshots and a first look. Nothing is saved.
  --date      Opens on this day, YYYY-MM-DD.
  --new-event Opens the form for a new event. Events you add stay on this computer.

Keys: arrows or hjkl move the day, PgUp PgDn month, N new event, T today, R sync, comma calendars,
Esc close.";

const HYPRLAND: &str = r#"-- ~/.config/hypr/hyprland.lua: show the Dayglass popover under the bar, on top of other windows.
hl.window_rule({
  name = "dayglass-popover",
  match = { class = "^(dayglass)$" },
  float = true,
  pin = true,
  size = "400 700",
  move = "5 43",
})

// ~/.config/waybar/config.jsonc: open it from the clock, and show the next event in a module.
"clock": { ..., "on-click": "dayglass --toggle" },
"custom/dayglass": {
  "exec": "dayglass --waybar",
  "return-type": "json",
  "interval": 60,
  "on-click": "dayglass --toggle",
  "format": "󰃭  {}",
},"#;

/// Where crash and bug reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://7ea85238d8977298eeb80375892dfdca@errors.soroi.dev/desktop-dayglass";

fn main() -> Result<(), String> {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("dayglass", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("dayglass {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("--waybar") => {
            println!("{}", waybar::run());
            return Ok(());
        }
        Some("--remind") => {
            remind::run();
            return Ok(());
        }
        Some("--sync") => return sync_now(),
        Some("--hyprland") => {
            println!("{HYPRLAND}");
            return Ok(());
        }
        Some("--toggle") if single::close_running() => return Ok(()),
        #[cfg(target_os = "macos")]
        None | Some("--menubar") => {
            if !single::claim_lock("dayglass-menubar.lock") {
                println!("Dayglass is in the menu bar already.");
                return Ok(());
            }
            return menubar::run();
        }
        _ => {}
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("dayglass: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    // The full window is not the popover that --toggle closes.
    if opts.screenshot.is_none() && !opts.full {
        single::claim();
    }
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Dayglass")
        // The popover's window rule matches its app ID, so the full window needs its own.
        .with_app_id(if opts.full {
            "dayglass-window"
        } else {
            "dayglass"
        })
        .with_inner_size(if opts.full {
            [1240.0, 820.0]
        } else {
            [400.0, 700.0]
        })
        .with_min_inner_size(if opts.full {
            [900.0, 580.0]
        } else {
            [360.0, 560.0]
        });
    // Hyprland draws no title bars. A popover has none on any desktop.
    if (cfg!(target_os = "linux") && !opts.full) || opts.popover {
        viewport = viewport.with_decorations(false);
    }
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    if let Some(at) = opts.at {
        viewport = viewport.with_position(at);
    }
    #[cfg(target_os = "macos")]
    if opts.popover {
        viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnTop);
    }
    #[allow(unused_mut)]
    let mut native = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    #[cfg(target_os = "macos")]
    if opts.popover {
        // A popover from the menu bar gets no Dock icon and no app menu.
        native.event_loop_builder = Some(Box::new(|b| {
            use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
            b.with_activation_policy(ActivationPolicy::Accessory);
        }));
    }
    if opts.screenshot.is_some() {
        // Without vsync the app renders on a hidden workspace too.
        native.glow_options.vsync = false;
    }
    let result = eframe::run_native(
        "Dayglass",
        native,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts)))),
    )
    .map_err(|e| e.to_string());
    single::release();
    result
}

fn sync_now() -> Result<(), String> {
    let s = settings::Settings::load();
    let feeds: Vec<_> = s
        .calendars
        .iter()
        .filter(|c| !notes::is_builtin(&c.url))
        .collect();
    if feeds.is_empty() {
        println!("No calendar feeds. Events you add in Dayglass stay on this computer.");
        return Ok(());
    }
    let mut failed = 0;
    for c in feeds {
        let name = if c.name.is_empty() {
            "(unnamed)"
        } else {
            &c.name
        };
        match sync::fetch(&c.url) {
            Ok(text) => println!("ok    {name}: {} events", ics::parse(&text).events.len()),
            Err(e) => {
                failed += 1;
                println!("fail  {name}: {e}");
            }
        }
    }
    if failed > 0 {
        Err(format!("{failed} calendar(s) failed"))
    } else {
        Ok(())
    }
}

fn icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!(
        "../assets/icons/dayglass-256.png"
    )));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData {
        rgba: buf,
        width: info.width,
        height: info.height,
    })
}
