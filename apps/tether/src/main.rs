#[macro_use]
extern crate soroi_desktop_report;

mod actions;
mod app;
mod atlas;
mod colors;
mod config;
mod font;
mod fontcache;
mod graphics;
mod keys;
mod layout;
mod pane;
mod render;
mod scan;
mod shell;
mod sprites;
mod view;
mod theme {
    pub use eframe::egui::Color32;
    pub use soroi_desktop_theme::*;
}

use std::path::PathBuf;

use eframe::egui;
use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, wgpu};

const ERRORS_DSN: &str = "https://48aa01e16fee86821193502e881e7d37@monitor.soroi.dev/desktop-tether";

const USAGE: &str = "usage: tether [options] [-e] [command [args...]]

  -e, --        Runs the command instead of the shell. Everything after it is the command.
  -d, --directory <dir>
                Starts in this folder.
  --hold        Keeps the pane open after the command exits.
  --theme <name>
                system, rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
                catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula.
                The config file's `theme` is the default.
  --screenshot <file.png> [--delay <seconds>]
                Saves the window as a PNG after the delay (1.5 s), then exits.
  -V, --version

Config: ~/.config/tether/tether.conf, with Kitty's syntax and option names.
Ctrl+Shift+P opens the command palette.";

fn parse(args: &[String]) -> Result<app::Options, String> {
    let mut o = app::Options {
        shot_delay: 1.5,
        ..Default::default()
    };
    let mut i = 0;
    while i < args.len() {
        let a = args[i].clone();
        let mut value = || {
            i += 1;
            args.get(i).cloned().ok_or(format!("{a} needs a value"))
        };
        match a.as_str() {
            "-e" | "--" => {
                o.command = Some(args[i + 1..].to_vec()).filter(|c| !c.is_empty());
                break;
            }
            "-d" | "--directory" | "--working-directory" => o.cwd = Some(PathBuf::from(value()?)),
            "--hold" => o.hold = true,
            "--theme" => {
                let v = value()?;
                o.theme = Some(theme::Choice::from_key(&v).ok_or(format!("unknown theme {v}"))?);
            }
            "--screenshot" => o.screenshot = Some(PathBuf::from(value()?)),
            "--delay" => {
                o.shot_delay = value()?
                    .parse()
                    .map_err(|_| "--delay needs seconds".to_string())?
            }
            s if s.starts_with('-') => return Err(format!("unknown option {s}")),
            _ => {
                o.command = Some(args[i..].to_vec());
                break;
            }
        }
        i += 1;
    }
    Ok(o)
}

/// When the process started, for `TETHER_TRACE=1` startup timing.
pub static STARTED: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

fn main() -> Result<(), String> {
    STARTED.get_or_init(std::time::Instant::now);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("tether {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        _ => {}
    }
    let opts = parse(&args).unwrap_or_else(|e| {
        eprintln!("tether: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    // Font loading reads every installed font. It runs while the window and the GPU start.
    let db = std::thread::spawn(font::load_db);
    if opts.screenshot.is_none() {
        config::first_run();
    }
    // Screenshots use the defaults, unless TETHER_CONFIG points at a config to test.
    let cfg = if opts.screenshot.is_some() && std::env::var_os("TETHER_CONFIG").is_none() {
        config::Config::default()
    } else {
        config::Config::load()
    };
    let reports = cfg.crash_reports && opts.screenshot.is_none();
    soroi_desktop_report::init("tether", ERRORS_DSN, env!("CARGO_PKG_VERSION"), reports);
    let early = app::start_early(&opts, &cfg);

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Tether")
        .with_app_id("tether")
        .with_inner_size([960.0, 600.0])
        .with_min_inner_size([320.0, 200.0]);
    if cfg.opacity < 1.0 {
        viewport = viewport.with_transparent(true);
    }
    let viewport = theme::window::viewport(viewport);
    let mut wgpu_options = WgpuConfiguration::default();
    let mut vulkan_only = false;
    // One frame in flight keeps the time from key press to pixels short.
    wgpu_options.surface.desired_maximum_frame_latency = Some(1);
    if opts.screenshot.is_some() {
        // Without vsync the window renders on a hidden workspace too.
        wgpu_options.surface.present_mode = wgpu::PresentMode::AutoNoVsync;
    }
    if let WgpuSetup::CreateNew(c) = &mut wgpu_options.wgpu_setup {
        // The integrated GPU wakes faster and draws a terminal easily.
        c.power_preference = wgpu::PowerPreference::LowPower;
        // Starting OpenGL next to Vulkan adds 40-90 ms. OpenGL stays only for machines without Vulkan.
        if std::env::var_os("WGPU_BACKEND").is_none() && has_vulkan() {
            c.instance_descriptor.backends = wgpu::Backends::PRIMARY;
            vulkan_only = true;
        }
    }
    let native = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Wgpu,
        wgpu_options,
        multisampling: 0,
        ..Default::default()
    };
    let result = eframe::run_native(
        "Tether",
        native,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts, cfg, db, early)))),
    );
    #[cfg(unix)]
    if cfg!(target_os = "linux")
        && vulkan_only
        && let Err(e @ eframe::Error::Wgpu(_)) = &result
    {
        // A Vulkan driver file can exist without a GPU that runs it. Start again with OpenGL.
        use std::os::unix::process::CommandExt;
        eprintln!("tether: {e}. Trying OpenGL.");
        let err = std::process::Command::new("/proc/self/exe")
            .args(&args)
            .env("WGPU_BACKEND", "gl")
            .exec();
        eprintln!("tether: {err}");
    }
    result.map_err(|e| e.to_string())
}

/// True when a Vulkan driver is installed. On macOS and Windows the primary backends always work.
fn has_vulkan() -> bool {
    if !cfg!(target_os = "linux") {
        return true;
    }
    let mut dirs: Vec<PathBuf> = [
        "/usr/share/vulkan/icd.d",
        "/usr/local/share/vulkan/icd.d",
        "/etc/vulkan/icd.d",
    ]
    .map(PathBuf::from)
    .to_vec();
    if let Some(d) = dirs::data_dir() {
        dirs.push(d.join("vulkan/icd.d"));
    }
    std::env::var_os("VK_ICD_FILENAMES").is_some()
        || std::env::var_os("VK_DRIVER_FILES").is_some()
        || dirs.iter().any(|d| {
            std::fs::read_dir(d).is_ok_and(|mut r| {
                r.any(|e| e.is_ok_and(|e| e.path().extension().is_some_and(|x| x == "json")))
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_line() {
        let a = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
        let o = parse(&a("-d /tmp -e nvim -u NONE")).unwrap();
        assert_eq!(o.cwd, Some(PathBuf::from("/tmp")));
        assert_eq!(o.command, Some(a("nvim -u NONE")));
        let o = parse(&a("htop")).unwrap();
        assert_eq!(o.command, Some(a("htop")));
        assert!(parse(&a("--nope")).is_err());
    }
}
