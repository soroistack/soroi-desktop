//! Records an area with wf-recorder. A small bar next to the area shows the time and stops the recording.
//! Desktops without layer surfaces get a sticky notice instead.

#[cfg(target_os = "linux")]
mod controls;
#[cfg(not(target_os = "linux"))]
#[path = "controls_none.rs"]
mod controls;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod pill;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod place;

use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::cli::Options;
use crate::launch;
use crate::platform::stopkey::StopKey;
use crate::platform::{clipboard, notify, paths, pidfile};
use crate::theme::{self, Choice, Palette};
use controls::{Action, Controls};
use place::Area;

const RECORDER: &str = "recorder";
const VAAPI_DEVICE: &str = "/dev/dri/renderD128";
const COLOR_LABELS: &str = "h264_metadata=video_full_range_flag=0:colour_primaries=1:transfer_characteristics=1:matrix_coefficients=1";
/// The compositor fades new surfaces in, and the selection overlay out. Both must be over before the first frame.
const SETTLE: Duration = Duration::from_millis(250);
/// How long the pill explains itself before it hides in a recording of the whole screen.
const INTRO: Duration = Duration::from_millis(2000);

/// Stops a running recording. Returns false when none runs.
pub fn stop() -> bool {
    let Some(pid) = pidfile::alive(RECORDER) else {
        return false;
    };
    // SIGINT lets wf-recorder write the mp4 index. Other signals leave a broken file.
    // SAFETY: kill only sends a signal.
    unsafe { libc::kill(pid, libc::SIGINT) };
    true
}

/// macOS records with screencapture. "screen" records the main screen, a geometry records that area.
#[cfg(target_os = "macos")]
fn start(geometry: &str, file: &Path, _hardware: bool) -> Result<Child, String> {
    let mut cmd = Command::new("screencapture");
    cmd.args(["-v", "-x"]);
    if let Some(a) = Area::parse(geometry) {
        cmd.arg("-R").arg(format!("{},{},{},{}", a.x, a.y, a.w, a.h));
    }
    cmd.arg(file).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    cmd.spawn().map_err(|e| format!("screencapture: {e}"))
}

#[cfg(not(target_os = "macos"))]
fn start(geometry: &str, file: &Path, hardware: bool) -> Result<Child, String> {
    let mut cmd = Command::new("wf-recorder");
    // Without -D, a stop on a still screen waits until something on it changes.
    // Constant frame rate. Trimmers cannot read the length of variable-rate files.
    cmd.args(["-y", "-D", "-r", "30", "-g", geometry]);
    if hardware {
        cmd.args(["-c", "h264_vaapi", "-d", VAAPI_DEVICE]);
        cmd.args(["-F", "scale_vaapi=format=nv12:out_range=limited"]);
    } else {
        cmd.args(["-c", "libx264", "-p", "preset=veryfast", "-p", "crf=20"]);
        cmd.args(["-F", "scale=out_range=limited,format=yuv420p"]);
    }
    let log = std::fs::File::create(paths::runtime().join("wf-recorder.log")).ok();
    cmd.arg("-f")
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::null());
    match log {
        Some(f) => cmd.stderr(f),
        None => cmd.stderr(Stdio::null()),
    };
    cmd.spawn().map_err(|e| format!("wf-recorder: {e}"))
}

pub fn run(geometry: &str, opts: &Options) -> Result<(), String> {
    if pidfile::alive(RECORDER).is_some() {
        return Err("a recording already runs".into());
    }
    let area = match Area::parse(geometry) {
        Some(a) => a,
        // The trimmer window takes the size of the area. A whole screen gets a common one.
        None if cfg!(target_os = "macos") && geometry == "screen" => Area { x: 0, y: 0, w: 1280, h: 800 },
        None => return Err("the geometry must look like \"0,0 640x480\"".into()),
    };
    let file = paths::new_recording();
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    // Until wf-recorder runs, a second press of the key cancels this process.
    pidfile::write(RECORDER, std::process::id());

    let stop_key = StopKey::bind(&launch::self_argv(&["stop".into()]));
    let chosen = Arc::new(Mutex::new(Action::Stop));
    let controls = open_controls(area, opts, stop_key.as_ref(), chosen.clone());
    if let Some(c) = &controls {
        std::thread::sleep(if c.inside { INTRO } else { SETTLE });
        c.recording();
        if c.inside {
            std::thread::sleep(SETTLE);
        }
    }

    let recorded = record(geometry, &file, controls.is_none(), || {
        chosen.lock().is_ok_and(|a| *a == Action::Discard)
    });
    if let Some(c) = &controls {
        c.saving();
    }
    drop(stop_key);
    let action = chosen.lock().map(|a| *a).unwrap_or(Action::Stop);
    if action == Action::Discard {
        let _ = std::fs::remove_file(&file);
        pidfile::remove(RECORDER);
        return Ok(());
    }
    let saved = std::fs::metadata(&file).is_ok_and(|m| m.len() > 0);
    if !saved {
        let _ = std::fs::remove_file(&file);
        pidfile::remove(RECORDER);
        notify::error(
            "Recording failed",
            "No video was saved. See wf-recorder.log in the Viewfinder runtime folder.",
        );
        return Err(match recorded {
            Ok(status) => format!("wf-recorder ended with {status}"),
            Err(e) => e,
        });
    }
    if cfg!(target_os = "linux")
        && let Err(e) = fix_colors(&file)
    {
        eprintln!("viewfinder: cannot fix the colors of the recording: {e}");
    }
    pidfile::remove(RECORDER);
    let _ = clipboard::copy_file(&file);
    notify::send(
        "Video saved",
        &format!("{}\nCopied to clipboard.", paths::tilde(&file)),
    );
    drop(controls);

    // The trimmer shows the video in the file manager when it closes.
    let mut args = vec![
        "trim".to_string(),
        file.display().to_string(),
        "--fresh".into(),
    ];
    args.extend(opts.passed_on());
    launch::open_window(&args, area.w as f32 + 64.0, area.h as f32 + 240.0)
}

fn open_controls(
    area: Area,
    opts: &Options,
    key: Option<&StopKey>,
    chosen: Arc<Mutex<Action>>,
) -> Option<Controls> {
    let palette = match opts.theme {
        Some(Choice::Fixed(p)) => p,
        _ => theme::detect_system().unwrap_or(Palette::RosePine),
    };
    let key = key.map(|k| k.label.to_string());
    let act = move |action| {
        if let Ok(mut a) = chosen.lock() {
            *a = action;
        }
        stop();
    };
    Controls::open(area, palette.theme(), key, opts.monitor.clone(), act)
        .inspect_err(|e| eprintln!("viewfinder: no recording controls: {e}"))
        .ok()
}

/// Runs wf-recorder until it stops.
fn record(
    geometry: &str,
    file: &Path,
    notice: bool,
    discarded: impl Fn() -> bool,
) -> Result<ExitStatus, String> {
    let hardware = Path::new(VAAPI_DEVICE).exists();
    let mut rec = start(geometry, file, hardware)?;
    pidfile::write(RECORDER, rec.id());
    let mut notice = notice
        .then(|| {
            notify::sticky_action(
                "● Recording",
                "Run Viewfinder again or click here to stop.",
                "Stop recording",
            )
        })
        .flatten();
    watch_notice(&mut notice);

    let began = Instant::now();
    let mut status = rec.wait().map_err(|e| e.to_string())?;
    // Some GPUs have no VAAPI H.264 encoder. That fails at once, so retry in software.
    if hardware && !status.success() && !discarded() && began.elapsed() < Duration::from_secs(2) {
        rec = start(geometry, file, false)?;
        pidfile::write(RECORDER, rec.id());
        status = rec.wait().map_err(|e| e.to_string())?;
    }
    if let Some(n) = &mut notice {
        let _ = n.kill();
        let _ = n.wait();
    }
    Ok(status)
}

/// wf-recorder labels its limited-range picture as full range, so players show it washed out. This changes only the
/// label, without a new encode.
fn fix_colors(file: &Path) -> Result<(), String> {
    let tmp = file.with_extension("part.mp4");
    let out = Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-nostdin", "-i"])
        .arg(file)
        .args([
            "-c",
            "copy",
            "-bsf:v",
            COLOR_LABELS,
            "-movflags",
            "+faststart",
        ])
        .arg(&tmp)
        .output()
        .map_err(|e| format!("ffmpeg: {e}"))?;
    if !out.status.success() {
        let _ = std::fs::remove_file(&tmp);
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    std::fs::rename(&tmp, file).map_err(|e| e.to_string())
}

/// Stops the recorder when the user clicks the notice.
fn watch_notice(notice: &mut Option<Child>) {
    let Some(mut out) = notice.as_mut().and_then(|n| n.stdout.take()) else {
        return;
    };
    std::thread::spawn(move || {
        let mut s = String::new();
        let _ = out.read_to_string(&mut s);
        if s.trim() == "default" {
            stop();
        }
    });
}
