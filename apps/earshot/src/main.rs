#[macro_use]
extern crate soroi_desktop_report;

mod app;
mod audio;
mod settings;
mod theme;
mod views;

use eframe::egui;

const USAGE: &str = "usage: earshot [--theme <name>] [--demo]
       earshot --list
       earshot --default <device> | --volume <percent> [<device>] | --mute on|off [<device>]

  --theme   system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
            catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula
  --demo    Shows made-up devices and apps instead of this machine's, for screenshots.
  --list    Prints the outputs, inputs and the apps that play or record, with their volume.
  --default Makes this output or input the default. A device is any part of its name.
  --volume  Sets the volume of a device, or of the default output.
  --mute    Mutes a device, or the default output, or unmutes it.

Keys: Up and Down change the default output volume, M mutes it, Esc closes menus.";

/// Where crash reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://86ef27e4008e3a02f229092f2a366bec@monitor.soroi.dev/desktop-earshot";

fn main() -> Result<(), String> {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("earshot", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("earshot {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some(flag @ ("--list" | "--default" | "--volume" | "--mute")) => return command(flag, &args[1..]),
        _ => {}
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("earshot: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Earshot")
        .with_app_id("earshot")
        .with_inner_size([1180.0, 760.0])
        .with_min_inner_size([480.0, 480.0]);
    // X11 shows it in the task bar. Wayland reads the icon from the desktop file.
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    let viewport = crate::theme::window::viewport(viewport);
    let mut native = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    if opts.screenshot.is_some() {
        // Without vsync the app renders on a hidden workspace too.
        native.glow_options.vsync = false;
    }
    eframe::run_native(
        "Earshot",
        native,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts)))),
    )
    .map_err(|e| e.to_string())
}

fn icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!(
        "../assets/icons/earshot-256.png"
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

/// The command-line commands. They talk to the sound server like the window does.
fn command(flag: &str, args: &[String]) -> Result<(), String> {
    use audio::{Cmd, Kind, NORM, Target};
    let a = audio::Audio::connect(egui::Context::default());
    let s = wait(&a, |s| s.connected || s.error.is_some());
    if let Some(e) = s.error {
        return Err(e);
    }
    let pct = |v: &[u32]| (audio::level(v) as u64 * 100 / NORM as u64) as u32;
    let inputs = || s.sources.iter().filter(|d| !d.is_monitor);
    if flag == "--list" {
        for (label, list, default) in [("Outputs", &s.sinks, &s.default_sink), ("Inputs", &s.sources, &s.default_source)] {
            println!("{label}");
            for d in list.iter().filter(|d| !d.is_monitor) {
                let mark = if &d.name == default { "*" } else { " " };
                let muted = if d.muted { ", muted" } else { "" };
                println!("  {mark} {}  {}%{muted}  ({})", d.desc, pct(&d.volume), d.name);
            }
        }
        for (label, list) in [("Playing", &s.playback), ("Recording", &s.record)] {
            if !list.is_empty() {
                println!("{label}");
            }
            for st in list {
                let paused = if st.corked { ", paused" } else { "" };
                println!("    {}: {}  {}%{paused}", st.app, st.title, pct(&st.volume));
            }
        }
        return Ok(());
    }
    // A device is any part of its description or name. None means the default output.
    let find = |text: Option<&String>| -> Result<(Kind, &audio::Device), String> {
        let Some(t) = text.map(|t| t.to_lowercase()) else {
            return s.sinks.iter().find(|d| d.name == s.default_sink).map(|d| (Kind::Sink, d)).ok_or("no default output".into());
        };
        let hit = |d: &&audio::Device| d.desc.to_lowercase().contains(&t) || d.name.to_lowercase().contains(&t);
        s.sinks
            .iter()
            .find(hit)
            .map(|d| (Kind::Sink, d))
            .or_else(|| inputs().find(hit).map(|d| (Kind::Source, d)))
            .ok_or(format!("no device has \"{t}\" in its name; earshot --list shows them"))
    };
    let (kind, d, cmd, said) = match flag {
        "--default" => {
            let (kind, d) = find(Some(args.first().ok_or("--default needs a device")?))?;
            (kind, d, Cmd::Default(kind, d.name.clone()), "is the default now")
        }
        "--volume" => {
            let p: u32 = args.first().and_then(|p| p.trim_end_matches('%').parse().ok()).ok_or("--volume needs a percent")?;
            let (kind, d) = find(args.get(1))?;
            let level = (p.min(150) as u64 * NORM as u64 / 100) as u32;
            (kind, d, Cmd::Volume(Target { kind, index: d.index }, audio::scale(&d.volume, level)), "has the new volume")
        }
        _ => {
            let on = match args.first().map(String::as_str) {
                Some("on") => true,
                Some("off") => false,
                _ => return Err("--mute needs on or off".into()),
            };
            let (kind, d) = find(args.get(1))?;
            (kind, d, Cmd::Mute(Target { kind, index: d.index }, on), if on { "is muted" } else { "is not muted" })
        }
    };
    let (index, name) = (d.index, d.name.clone());
    a.send(cmd.clone());
    let done = |s: &audio::State| {
        let list = if kind == Kind::Sink { &s.sinks } else { &s.sources };
        let now = list.iter().find(|x| x.index == index);
        match &cmd {
            Cmd::Default(Kind::Sink, n) => &s.default_sink == n,
            Cmd::Default(_, n) => &s.default_source == n,
            Cmd::Volume(_, v) => now.is_some_and(|x| audio::level(&x.volume) == audio::level(v)),
            Cmd::Mute(_, m) => now.is_some_and(|x| x.muted == *m),
            _ => true,
        }
    };
    if !done(&wait(&a, done)) {
        return Err("the sound server did not take the change".into());
    }
    println!("{} {said}.", if d.desc.is_empty() { &name } else { &d.desc });
    Ok(())
}

/// The state once `ready` holds, or after 3 seconds.
fn wait(a: &audio::Audio, ready: impl Fn(&audio::State) -> bool) -> audio::State {
    let started = std::time::Instant::now();
    loop {
        let s = a.snapshot();
        if ready(&s) || started.elapsed() > std::time::Duration::from_secs(3) {
            return s;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
}
