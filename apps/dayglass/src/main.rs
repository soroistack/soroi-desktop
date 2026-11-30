mod app;
mod demo;
mod expand;
mod ics;
#[cfg(target_os = "macos")]
mod menubar;
mod settings;
mod single;
mod store;
mod sync;
mod theme;
mod tz;
mod views;
mod waybar;

use eframe::egui;

const USAGE: &str = "usage: dayglass [--toggle | --popover] [--theme <name>] [--demo]
       dayglass --waybar | --sync | --hyprland

  On macOS, dayglass with no options puts the next event in the menu bar. A click on it opens the
  calendar. --window opens the calendar as a normal window instead.

  --toggle    Opens the calendar as a popover, or closes it when it is open. Bind it to a bar click.
  --popover   Opens the calendar as a popover. It closes when it loses focus.
  --waybar    Prints JSON for a waybar custom module: the next event, today and tomorrow in the tooltip.
  --sync      Downloads every calendar now and prints the result.
  --hyprland  Prints the Hyprland window rule and the waybar config for the popover.
  --theme     system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
              catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula
  --demo      Shows made-up calendars, for screenshots and a first look. Nothing is saved.
  --date      Opens on this day, YYYY-MM-DD.

Keys: arrows or hjkl move the day, PgUp PgDn month, T today, R sync, comma calendars, Esc close.";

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

fn main() -> Result<(), String> {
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
        Some("--sync") => return sync_now(),
        Some("--hyprland") => {
            println!("{HYPRLAND}");
            return Ok(());
        }
        Some("--toggle") if single::close_running() => return Ok(()),
        #[cfg(target_os = "macos")]
        None | Some("--menubar") => {
            if !single::claim_menubar() {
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
    if opts.screenshot.is_none() {
        single::claim();
    }
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Dayglass")
        .with_app_id("dayglass")
        .with_inner_size([400.0, 700.0])
        .with_min_inner_size([360.0, 560.0]);
    // Hyprland draws no title bars. A popover has none on any desktop.
    if cfg!(target_os = "linux") || opts.popover {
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
    if s.calendars.is_empty() {
        println!("No calendars yet. Run dayglass and add one.");
        return Ok(());
    }
    let mut failed = 0;
    for c in &s.calendars {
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
