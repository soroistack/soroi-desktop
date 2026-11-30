//! Starts each stage as its own process. Hyprland gets window rules per stage:
//! the overlay is fullscreen without the open animation, the editor and trimmer float.

use std::process::{Command, Stdio};

use crate::cli::Options;
use crate::features::record;
use crate::platform::{hypr, pidfile};

pub const OVERLAY: &str = "overlay";

fn exe() -> String {
    std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "viewfinder".into())
}

/// The hotkey entry point. A second press stops a recording, or does nothing while the overlay is open.
pub fn launch(opts: &Options) -> Result<(), String> {
    if record::stop() {
        return Ok(());
    }
    if pidfile::alive(OVERLAY).is_some() {
        return Ok(());
    }
    let mut argv = vec![exe(), "select".into()];
    argv.extend(opts.passed_on());
    if hypr::running()
        && let Some(mon) = hypr::focused_monitor()
    {
        argv.extend(["--monitor".into(), mon.name]);
        // Without the animation, the frozen picture lines up with the real screen at once.
        return hypr::exec_with_rules(&argv, "fullscreen = true, no_anim = true");
    }
    crate::features::select::run(Options {
        cmd: crate::cli::Cmd::Select,
        ..opts.clone()
    })
}

/// Opens a floating window of about `w` x `h` logical pixels, centered on the focused monitor.
pub fn open_window(args: &[String], w: f32, h: f32) -> Result<(), String> {
    let mut argv = vec![exe()];
    argv.extend(args.iter().cloned());
    if crate::platform::dry() {
        eprintln!("dry: open window {w:.0}x{h:.0}: {}", argv.join(" "));
        return Ok(());
    }
    if hypr::running() {
        let (mw, mh) = hypr::focused_monitor()
            .map(|m| (m.w, m.h))
            .unwrap_or((1920.0, 1080.0));
        let w = w.clamp(760.0_f32.min(mw), mw * 0.9).round();
        let h = h.clamp(520.0_f32.min(mh), mh * 0.9).round();
        return hypr::exec_with_rules(
            &argv,
            &format!("float = true, size = \"{w} {h}\", center = true"),
        );
    }
    spawn_detached(&argv)
}

/// Starts a background process that outlives this one.
pub fn spawn_detached(argv: &[String]) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    Command::new(&argv[0])
        .args(&argv[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("{}: {e}", argv[0]))
}

pub fn self_argv(args: &[String]) -> Vec<String> {
    let mut v = vec![exe()];
    v.extend(args.iter().cloned());
    v
}
