//! Records an area with wf-recorder. No window: a sticky notice shows that it records.

use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::cli::Options;
use crate::launch;
use crate::platform::{clipboard, notify, paths, pidfile};

const RECORDER: &str = "recorder";
const VAAPI_DEVICE: &str = "/dev/dri/renderD128";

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

fn start(geometry: &str, file: &Path, hardware: bool) -> Result<Child, String> {
    let mut cmd = Command::new("wf-recorder");
    // Constant frame rate. Trimmers cannot read the length of variable-rate files.
    cmd.args(["-y", "-r", "30", "-g", geometry]);
    if hardware {
        cmd.args(["-c", "h264_vaapi", "-d", VAAPI_DEVICE]);
    } else {
        cmd.args(["-c", "libx264", "-p", "preset=veryfast", "-p", "crf=20"]);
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
    let size = geometry.split_whitespace().nth(1).unwrap_or("").to_string();
    let file = paths::new_recording();
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }

    let hardware = Path::new(VAAPI_DEVICE).exists();
    let mut rec = start(geometry, &file, hardware)?;
    pidfile::write(RECORDER, rec.id());
    let mut notice = notify::sticky_action(
        &format!("● Recording {size}"),
        "Run Viewfinder again or click here to stop.",
        "Stop recording",
    );
    watch_notice(&mut notice, rec.id());

    let began = Instant::now();
    let mut status = rec.wait().map_err(|e| e.to_string())?;
    // Some GPUs have no VAAPI H.264 encoder. That fails at once, so retry in software.
    if hardware && !status.success() && began.elapsed() < Duration::from_secs(2) {
        rec = start(geometry, &file, false)?;
        pidfile::write(RECORDER, rec.id());
        status = rec.wait().map_err(|e| e.to_string())?;
    }
    pidfile::remove(RECORDER);
    if let Some(n) = &mut notice {
        let _ = n.kill();
        let _ = n.wait();
    }

    let saved = std::fs::metadata(&file)
        .map(|m| m.len() > 0)
        .unwrap_or(false);
    if !saved {
        let _ = std::fs::remove_file(&file);
        notify::error(
            "Recording failed",
            "No video was saved. See wf-recorder.log in the Viewfinder runtime folder.",
        );
        return Err(format!("wf-recorder ended with {status}"));
    }
    let _ = clipboard::copy_file(&file);
    notify::send(
        "Video saved",
        &format!("{}\nCopied to clipboard.", paths::tilde(&file)),
    );

    let (w, h) = parse_size(&size).unwrap_or((1280.0, 720.0));
    let mut args = vec![
        "trim".to_string(),
        file.display().to_string(),
        "--fresh".into(),
    ];
    args.extend(opts.passed_on());
    launch::open_window(&args, w + 64.0, h + 240.0)
}

/// Stops the recorder when the user clicks the notice.
fn watch_notice(notice: &mut Option<Child>, rec: u32) {
    let Some(mut out) = notice.as_mut().and_then(|n| n.stdout.take()) else {
        return;
    };
    std::thread::spawn(move || {
        let mut s = String::new();
        let _ = out.read_to_string(&mut s);
        if s.trim() == "default" {
            // SAFETY: kill only sends a signal.
            unsafe { libc::kill(rec as i32, libc::SIGINT) };
        }
    });
}

fn parse_size(s: &str) -> Option<(f32, f32)> {
    let (w, h) = s.split_once('x')?;
    Some((w.parse().ok()?, h.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_from_geometry() {
        assert_eq!(parse_size("640x480"), Some((640.0, 480.0)));
        assert_eq!(parse_size("bad"), None);
    }
}
