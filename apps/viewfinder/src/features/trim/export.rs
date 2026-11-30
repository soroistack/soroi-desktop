//! Cuts and crops the video with ffmpeg. It writes a temporary file first, so a failed export never
//! damages the recording.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

/// Area to keep, in video pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Crop {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub src: PathBuf,
    pub dst: PathBuf,
    pub from: f64,
    pub to: f64,
    pub crop: Option<Crop>,
}

pub fn args(job: &Job, tmp: &Path) -> Vec<String> {
    let mut a: Vec<String> = [
        "-y",
        "-v",
        "error",
        "-nostdin",
        "-progress",
        "pipe:1",
        "-nostats",
    ]
    .map(String::from)
    .to_vec();
    a.extend([
        "-ss".into(),
        format!("{:.3}", job.from),
        "-i".into(),
        job.src.display().to_string(),
    ]);
    a.extend(["-t".into(), format!("{:.3}", (job.to - job.from).max(0.05))]);
    if let Some(c) = job.crop {
        // yuv420p needs even sizes and offsets.
        let even = |v: u32| v / 2 * 2;
        a.extend([
            "-vf".into(),
            format!(
                "crop={}:{}:{}:{}",
                even(c.w).max(2),
                even(c.h).max(2),
                even(c.x),
                even(c.y)
            ),
        ]);
    }
    let rest = [
        "-an",
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-crf",
        "20",
        "-pix_fmt",
        "yuv420p",
        "-movflags",
        "+faststart",
    ];
    a.extend(rest.map(String::from));
    a.push(tmp.display().to_string());
    a
}

/// Runs the job. `progress` goes from 0 to 1. Returns the saved file.
pub fn run(job: &Job, progress: Arc<Mutex<f32>>) -> Result<PathBuf, String> {
    let name = job
        .dst
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "video.mp4".into());
    let tmp = job.dst.with_file_name(format!(".{name}.part.mp4"));
    let mut child = Command::new("ffmpeg")
        .args(args(job, &tmp))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("ffmpeg: {e}"))?;
    let total = (job.to - job.from).max(0.05);
    if let Some(out) = child.stdout.take() {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            // ffmpeg reports out_time_us in microseconds despite older names saying ms.
            if let Some(us) = line
                .strip_prefix("out_time_us=")
                .and_then(|v| v.trim().parse::<f64>().ok())
                && let Ok(mut p) = progress.lock()
            {
                *p = ((us / 1e6) / total).clamp(0.0, 1.0) as f32;
            }
        }
    }
    let output = child
        .wait_with_output()
        .map_err(|e| format!("ffmpeg: {e}"))?;
    if !output.status.success() {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!(
            "ffmpeg: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    std::fs::rename(&tmp, &job.dst).map_err(|e| format!("{}: {e}", job.dst.display()))?;
    Ok(job.dst.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_is_even_and_cut_uses_duration() {
        let job = Job {
            src: "/v/in.mp4".into(),
            dst: "/v/out.mp4".into(),
            from: 1.5,
            to: 4.0,
            crop: Some(Crop {
                x: 11,
                y: 7,
                w: 301,
                h: 199,
            }),
        };
        let a = args(&job, Path::new("/v/.out.part.mp4")).join(" ");
        assert!(a.contains("-ss 1.500 -i /v/in.mp4 -t 2.500"), "{a}");
        assert!(a.contains("crop=300:198:10:6"), "{a}");
        assert!(a.ends_with("/v/.out.part.mp4"));
    }

    /// Cuts 2 s to 5 s of a real clip and crops it.
    /// Run: VF_IN=clip.mp4 VF_OUT=out.mp4 cargo test -p viewfinder export_clip -- --ignored
    #[test]
    #[ignore]
    fn export_clip() {
        let (Some(src), Some(dst)) = (std::env::var_os("VF_IN"), std::env::var_os("VF_OUT")) else {
            return;
        };
        let job = Job {
            src: src.into(),
            dst: dst.into(),
            from: 2.0,
            to: 5.0,
            crop: Some(Crop {
                x: 101,
                y: 51,
                w: 641,
                h: 361,
            }),
        };
        let progress = Arc::new(Mutex::new(0.0));
        let out = run(&job, progress.clone()).unwrap();
        assert!(out.exists());
        assert!(*progress.lock().unwrap() > 0.9);
    }
}
