//! Reads video with ffprobe and ffmpeg. Frames come back as RGBA at preview size.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, ColorImage};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Info {
    pub w: u32,
    pub h: u32,
    pub fps: f64,
    pub duration: f64,
}

pub fn probe(path: &Path) -> Result<Info, String> {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,r_frame_rate,duration:format=duration",
        ])
        .args(["-of", "json"])
        .arg(path)
        .output()
        .map_err(|e| format!("ffprobe: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "ffprobe: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    parse_probe(&out.stdout)
}

fn parse_probe(json: &[u8]) -> Result<Info, String> {
    let v: serde_json::Value =
        serde_json::from_slice(json).map_err(|e| format!("ffprobe json: {e}"))?;
    let s = &v["streams"][0];
    let num = |x: &serde_json::Value| {
        x.as_str()
            .and_then(|s| s.parse::<f64>().ok())
            .or_else(|| x.as_f64())
    };
    let fps = s["r_frame_rate"]
        .as_str()
        .and_then(|r| {
            let (a, b) = r.split_once('/')?;
            let (a, b) = (a.parse::<f64>().ok()?, b.parse::<f64>().ok()?);
            (b > 0.0).then(|| a / b)
        })
        .filter(|f| *f > 0.0 && *f < 1000.0)
        .unwrap_or(30.0);
    let duration = num(&v["format"]["duration"])
        .or_else(|| num(&s["duration"]))
        .ok_or("video has no duration")?;
    Ok(Info {
        w: s["width"].as_u64().ok_or("no video stream")? as u32,
        h: s["height"].as_u64().ok_or("no video stream")? as u32,
        fps,
        duration,
    })
}

/// Preview size: at most `max_w` wide, even numbers, same shape as the video.
pub fn preview_size(info: &Info, max_w: u32) -> (u32, u32) {
    let w = info.w.min(max_w).max(2);
    let h = ((info.h as f64 * w as f64 / info.w as f64).round() as u32).max(2);
    (w / 2 * 2, h / 2 * 2)
}

fn ffmpeg_frames(
    path: &Path,
    from: f64,
    size: (u32, u32),
    frames: Option<u32>,
) -> std::io::Result<Child> {
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-v", "error", "-nostdin", "-ss", &format!("{from:.3}")])
        .arg("-i")
        .arg(path);
    if let Some(n) = frames {
        cmd.args(["-frames:v", &n.to_string()]);
    }
    cmd.args([
        "-an",
        "-vf",
        &format!("scale={}:{}:flags=bilinear", size.0, size.1),
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgba",
        "-",
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .spawn()
}

fn read_frame(child: &mut Child, size: (u32, u32)) -> Option<ColorImage> {
    let mut buf = vec![0u8; (size.0 * size.1 * 4) as usize];
    child.stdout.as_mut()?.read_exact(&mut buf).ok()?;
    Some(ColorImage::from_rgba_unmultiplied(
        [size.0 as usize, size.1 as usize],
        &buf,
    ))
}

pub enum Cmd {
    Seek(f64),
    Play { from: f64, until: f64 },
    Pause,
}

/// The newest decoded frame and its time.
pub type Latest = Arc<Mutex<Option<(f64, ColorImage)>>>;

/// Decodes frames on its own thread. Seeks pile up while the user scrubs, so only the newest one runs.
pub struct Player {
    pub tx: Sender<Cmd>,
    pub latest: Latest,
    pub playing: Arc<AtomicBool>,
}

impl Player {
    pub fn start(path: PathBuf, info: Info, size: (u32, u32), ctx: egui::Context) -> Player {
        let (tx, rx) = std::sync::mpsc::channel();
        let latest: Latest = Arc::default();
        let playing = Arc::new(AtomicBool::new(false));
        let (l, p) = (latest.clone(), playing.clone());
        std::thread::spawn(move || worker(rx, path, info, size, l, p, ctx));
        Player {
            tx,
            latest,
            playing,
        }
    }
}

fn worker(
    rx: Receiver<Cmd>,
    path: PathBuf,
    info: Info,
    size: (u32, u32),
    latest: Latest,
    playing: Arc<AtomicBool>,
    ctx: egui::Context,
) {
    let publish = |t: f64, img: ColorImage| {
        if let Ok(mut l) = latest.lock() {
            *l = Some((t, img));
        }
        ctx.request_repaint();
    };
    let mut next = rx.recv().ok();
    while let Some(cmd) = next.take() {
        match cmd {
            Cmd::Pause => playing.store(false, Ordering::SeqCst),
            Cmd::Seek(mut t) => {
                // Skip to the newest seek. Stop at anything else and run it next.
                loop {
                    match rx.try_recv() {
                        Ok(Cmd::Seek(t2)) => t = t2,
                        Ok(other) => {
                            next = Some(other);
                            break;
                        }
                        Err(_) => break,
                    }
                }
                // The last frame starts one frame before the end.
                let t = t.clamp(0.0, (info.duration - 1.0 / info.fps).max(0.0));
                if let Ok(mut child) = ffmpeg_frames(&path, t, size, Some(1)) {
                    if let Some(img) = read_frame(&mut child, size) {
                        publish(t, img);
                    }
                    let _ = child.wait();
                }
            }
            Cmd::Play { from, until } => {
                playing.store(true, Ordering::SeqCst);
                next = play(&rx, &path, &info, size, from, until, &publish);
                playing.store(false, Ordering::SeqCst);
                ctx.request_repaint();
            }
        }
        if next.is_none() {
            next = rx.recv().ok();
        }
    }
}

/// Streams frames at the video's speed. Returns a command that came in meanwhile.
fn play(
    rx: &Receiver<Cmd>,
    path: &Path,
    info: &Info,
    size: (u32, u32),
    from: f64,
    until: f64,
    publish: &dyn Fn(f64, ColorImage),
) -> Option<Cmd> {
    let mut child = ffmpeg_frames(path, from, size, None).ok()?;
    let start = Instant::now();
    let mut i = 0u64;
    let result = loop {
        match rx.try_recv() {
            Ok(Cmd::Pause) => break None,
            Ok(other) => break Some(other),
            Err(TryRecvError::Disconnected) => break None,
            Err(TryRecvError::Empty) => {}
        }
        let t = from + i as f64 / info.fps;
        if t >= until {
            break None;
        }
        let Some(img) = read_frame(&mut child, size) else {
            break None;
        };
        let due = Duration::from_secs_f64(i as f64 / info.fps);
        if let Some(wait) = due.checked_sub(start.elapsed()) {
            std::thread::sleep(wait);
        }
        publish(t, img);
        i += 1;
    };
    let _ = child.kill();
    let _ = child.wait();
    result
}

/// Small frames spread over the video, for the timeline. They arrive one by one.
pub fn filmstrip(
    path: PathBuf,
    info: Info,
    count: u32,
    height: u32,
    ctx: egui::Context,
) -> Arc<Mutex<Vec<ColorImage>>> {
    let out: Arc<Mutex<Vec<ColorImage>>> = Arc::default();
    let slot = out.clone();
    std::thread::spawn(move || {
        let w = ((info.w as f64 * height as f64 / info.h as f64).round() as u32).max(2) / 2 * 2;
        let size = (w, height);
        for i in 0..count {
            let t = info.duration * (i as f64 + 0.5) / count as f64;
            let Ok(mut child) = ffmpeg_frames(&path, t, size, Some(1)) else {
                return;
            };
            let img = read_frame(&mut child, size);
            let _ = child.wait();
            match (img, slot.lock()) {
                (Some(img), Ok(mut v)) => v.push(img),
                _ => return,
            }
            ctx.request_repaint();
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_ffprobe_json() {
        let json = br#"{"streams":[{"width":1280,"height":720,"r_frame_rate":"30/1","duration":"9.9"}],"format":{"duration":"10.033"}}"#;
        let i = parse_probe(json).unwrap();
        assert_eq!((i.w, i.h), (1280, 720));
        assert_eq!(i.fps, 30.0);
        assert!((i.duration - 10.033).abs() < 1e-9);
    }

    #[test]
    fn preview_keeps_shape_and_even_sizes() {
        let i = Info {
            w: 2561,
            h: 1441,
            fps: 30.0,
            duration: 1.0,
        };
        let (w, h) = preview_size(&i, 1280);
        assert_eq!(w, 1280);
        assert_eq!(h % 2, 0);
        assert!((h as f64 - 720.0).abs() <= 2.0);
    }
}
