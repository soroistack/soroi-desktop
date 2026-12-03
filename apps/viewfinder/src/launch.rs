//! Starts each stage as its own process. Hyprland gets window rules per stage:
//! the overlay floats fullscreen without the open animation, the editor and trimmer float.

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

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
    if cfg!(target_os = "macos") && opts.frozen.is_none() {
        return capture_mac(opts);
    }
    settle();
    let mut argv = vec![exe(), "select".into()];
    argv.extend(opts.passed_on());
    if hypr::running()
        && let Some(mon) = hypr::focused_monitor()
    {
        argv.extend(["--monitor".into(), mon.name]);
        if crate::platform::dry() {
            eprintln!("dry: open overlay: {}", argv.join(" "));
            return Ok(());
        }
        // Without the animation, the frozen picture lines up with the real screen at once.
        // A tiled overlay takes half of a window's tile, and the window jumps back when the overlay closes.
        return hypr::exec_with_rules(&argv, "float = true, fullscreen = true, no_anim = true");
    }
    crate::features::select::run(Options {
        cmd: crate::cli::Cmd::Select,
        ..opts.clone()
    })
}

/// macOS selects with its own screencapture: drag an area, or press Space and click a window.
/// The capture then opens in the editor. Esc in screencapture leaves no file, and nothing opens.
pub fn capture_mac(opts: &Options) -> Result<(), String> {
    let file = crate::platform::paths::runtime().join(format!(
        "{}-capture.png",
        crate::platform::paths::timestamp()
    ));
    if crate::platform::dry() {
        eprintln!("dry: screencapture -i -x {}", file.display());
        return Ok(());
    }
    let status = Command::new("screencapture")
        .args(["-i", "-x"])
        .arg(&file)
        .status()
        .map_err(|e| format!("screencapture: {e}"))?;
    if !status.success() || !file.is_file() {
        return Ok(());
    }
    crate::features::edit::run(
        file.clone(),
        Options {
            cmd: crate::cli::Cmd::Edit(file),
            fresh: true,
            ..opts.clone()
        },
    )
}

/// Launchers that start apps. Their window or layer must be gone before the screen freezes.
const LAUNCHERS: [&str; 12] = [
    "vicinae",
    "beacon",
    "rofi",
    "wofi",
    "fuzzel",
    "walker",
    "anyrun",
    "tofi",
    "ulauncher",
    "albert",
    "sherlock",
    "krunner",
];

const SHELLS: [&str; 5] = ["sh", "bash", "dash", "zsh", "fish"];

/// Waits until the launcher that started Viewfinder has closed and faded out.
/// Launchers start the app first and close after it, so an early grim would catch them.
/// A hotkey starts Viewfinder straight from Hyprland, and then nothing waits.
fn settle() {
    if !hypr::running() || from_hyprland(&ancestors()) {
        return;
    }
    let deadline = Instant::now() + Duration::from_millis(1500);
    while hypr::any_visible(&LAUNCHERS) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    // Hyprland still draws a closed window or layer while it fades out. Here that takes about 150 ms.
    std::thread::sleep(Duration::from_millis(220));
}

/// True when the first parent that is not a shell is Hyprland, as with a key binding.
fn from_hyprland(ancestors: &[String]) -> bool {
    ancestors
        .iter()
        .find(|name| !SHELLS.contains(&name.as_str()))
        .is_some_and(|name| name.eq_ignore_ascii_case("hyprland"))
}

/// Process names from the parent upward, at most four.
fn ancestors() -> Vec<String> {
    let mut out = Vec::new();
    let mut pid = std::os::unix::process::parent_id();
    for _ in 0..4 {
        if pid <= 1 {
            break;
        }
        let Ok(comm) = std::fs::read_to_string(format!("/proc/{pid}/comm")) else {
            break;
        };
        out.push(comm.trim().to_string());
        // The parent pid is the second field after the name, which ends at the last ')'.
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        let after = stat.rsplit_once(')').map(|(_, rest)| rest).unwrap_or("");
        pid = after
            .split_whitespace()
            .nth(1)
            .and_then(|p| p.parse().ok())
            .unwrap_or(0);
    }
    out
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

#[cfg(test)]
mod tests {
    use super::*;

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn hotkey_comes_from_hyprland_maybe_through_a_shell() {
        assert!(from_hyprland(&names(&["Hyprland"])));
        assert!(from_hyprland(&names(&["sh", "Hyprland"])));
        assert!(!from_hyprland(&names(&["beacon"])));
        assert!(!from_hyprland(&names(&["vicinae-server", "systemd"])));
        assert!(
            !from_hyprland(&names(&["bash", "kitty", "Hyprland"])),
            "a terminal is not a hotkey"
        );
        assert!(!from_hyprland(&[]));
    }
}
