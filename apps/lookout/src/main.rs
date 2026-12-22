mod app;
mod battery;
mod demo;
mod format;
mod procs;
mod sampler;
mod settings;
mod signal;
mod theme;
mod views;

use eframe::egui;

const USAGE: &str = "usage: lookout [--theme <name>] [--demo]
       lookout --list [cpu|mem] [<filter>]

  --theme   system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
            catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula
  --demo    Shows made-up processes instead of this machine's, for screenshots.
  --list    Prints CPU and memory use, then the 25 busiest apps, each with the processes it started.
            Sorts by CPU (default) or memory. A filter keeps processes whose name, command,
            user or folder has it.

Keys: / filter, arrows select, Del terminate, Shift+Del kill, Tab list or tree, Space pause.";

/// Where crash and bug reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://d79629140bb3fa4dc4d3d9e5835e429b@errors.soroi.dev/desktop-lookout";

fn main() -> Result<(), String> {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("lookout", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            print_out(USAGE);
            return Ok(());
        }
        Some("-V" | "--version") => {
            print_out(&format!("lookout {}", env!("CARGO_PKG_VERSION")));
            return Ok(());
        }
        Some("--list") => {
            print_list(&args[1..]);
            return Ok(());
        }
        _ => {}
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("lookout: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Lookout")
        .with_app_id("lookout")
        .with_inner_size([1360.0, 860.0])
        .with_min_inner_size([480.0, 480.0]);
    // macOS shows it in the Dock and X11 in the task bar. Wayland reads the icon from the desktop file.
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    let viewport = crate::theme::window::viewport(viewport);
    let mut native = eframe::NativeOptions { viewport, ..Default::default() };
    if opts.screenshot.is_some() {
        // Without vsync the app renders on a hidden workspace too.
        native.glow_options.vsync = false;
    }
    eframe::run_native("Lookout", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts))))).map_err(|e| e.to_string())
}

/// `--list`: the tree view's top rows, so an app's helper processes count with it.
fn print_list(args: &[String]) {
    let sort = match args.first().map(String::as_str) {
        Some("mem") => procs::SortKey::Mem,
        _ => procs::SortKey::Cpu,
    };
    let filter = args.iter().skip(1).chain(args.first().filter(|a| !matches!(a.as_str(), "cpu" | "mem"))).cloned();
    let view = procs::View { sort, desc: true, tree: true, filter: filter.collect::<Vec<_>>().join(" "), me: signal::my_uid() };
    let Ok(s) = sampler::spawn(egui::Context::default(), sampler::INTERVAL, None).recv() else {
        eprintln!("lookout: cannot read system information");
        return;
    };
    let mut out = format!(
        "CPU {:.0} %, memory {}, swap {}, load {:.2} {:.2} {:.2}, up {}\n",
        s.cpu_total,
        format::used_of(s.mem_used, s.mem_total),
        format::used_of(s.swap_used, s.swap_total),
        s.load[0],
        s.load[1],
        s.load[2],
        format::uptime(s.uptime)
    );
    out += &format!("{:>7}  {:>9}  {:>7}  COMMAND", "CPU %", "MEMORY", "PID");
    for r in procs::rows(&s.procs, &view).iter().filter(|r| r.prefix.is_empty()).take(25) {
        let p = &s.procs[r.idx];
        let more = if r.descendants > 0 { format!(" (+{} processes)", r.descendants) } else { String::new() };
        let cmd: String = if p.cmd.is_empty() { p.name.clone() } else { p.cmd.chars().take(100).collect() };
        out += &format!("\n{:>7.1}  {:>9}  {:>7}  {cmd}{more}", r.usage.cpu, format::bytes_short(r.usage.mem), p.pid);
    }
    print_out(&out);
}

/// Writes a line to stdout. `println!` panics when the reader is gone, like `lookout --list | head`.
fn print_out(text: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stdout(), "{text}");
}

fn icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icons/lookout-256.png")));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData { rgba: buf, width: info.width, height: info.height })
}
