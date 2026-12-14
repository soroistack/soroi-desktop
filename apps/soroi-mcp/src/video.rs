//! Video tools for Matinee: ffprobe and ffmpeg read the file, Claude looks at the frames.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::apps;
use crate::tools::text;

const SUBTITLE_FILES: [&str; 4] = ["srt", "vtt", "ass", "ssa"];
/// The grid is about as wide as the largest image Claude reads at full size.
const SHEET_WIDTH: usize = 1920;
const MAX_LINES: usize = 300;

pub fn info(path: &Path) -> Result<String, String> {
    let file = path.display().to_string();
    let probe = apps::run(
        "ffprobe",
        &[
            "-v",
            "error",
            "-show_entries",
            "format=duration:stream=codec_type,codec_name,width,height:stream_tags=language,title",
            "-of",
            "json",
            &file,
        ],
        None,
    )?;
    let probe: Value = serde_json::from_str(&probe).map_err(|e| e.to_string())?;
    let length = probe["format"]["duration"].as_str().and_then(|d| d.parse::<f64>().ok()).unwrap_or_default();
    let mut lines = vec![format!("Length {} ({length:.0} s)", clock(length))];
    let mut sub = 0;
    for s in probe["streams"].as_array().into_iter().flatten() {
        let tag = |k: &str| s["tags"][k].as_str().unwrap_or_default().to_string();
        let codec = s["codec_name"].as_str().unwrap_or_default();
        let named =
            [tag("language"), tag("title")].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ");
        match s["codec_type"].as_str().unwrap_or_default() {
            "video" => lines.push(format!("Video {codec} {}x{}", s["width"], s["height"])),
            "audio" => lines.push(format!("Audio {codec} {named}")),
            "subtitle" => {
                lines.push(format!("Subtitle track {sub}: {codec} {named}"));
                sub += 1;
            }
            _ => {}
        }
    }
    for f in subtitle_files(path) {
        lines.push(format!("Subtitle file: {}", f.display()));
    }
    Ok(lines.join("\n"))
}

/// A grid of `count` frames between `from` and `to`, and the time of each one.
pub fn frames(path: &Path, from: Option<f64>, to: Option<f64>, count: usize) -> Result<Vec<Value>, String> {
    let length = length(path)?;
    let from = from.unwrap_or(0.0).clamp(0.0, length);
    let to = to.unwrap_or(length).clamp(from, length);
    let step = (to - from) / count as f64;
    let times: Vec<f64> = (0..count).map(|i| from + (i as f64 + 0.5) * step).collect();
    let cols = match count {
        1..=4 => count,
        5..=16 => 4,
        _ => 6,
    };
    let width = (SHEET_WIDTH / cols).min(960) / 2 * 2;
    let dir = std::env::temp_dir().join(format!("soroi-mcp-{}-{}", std::process::id(), nanos()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let sheet = grid(path, &dir, &times, cols, width);
    let _ = std::fs::remove_dir_all(&dir);
    let rows: Vec<String> = times
        .chunks(cols)
        .enumerate()
        .map(|(r, ts)| format!("Row {}: {}", r + 1, ts.iter().map(|&t| clock(t)).collect::<Vec<_>>().join(", ")))
        .collect();
    let note = format!(
        "{count} frames from {} to {}, left to right, top to bottom. The video is {} long.\n{}",
        clock(from),
        clock(to),
        clock(length),
        rows.join("\n")
    );
    Ok(vec![text(&note), json!({ "type": "image", "data": base64(&sheet?), "mimeType": "image/jpeg" })])
}

fn grid(path: &Path, dir: &Path, times: &[f64], cols: usize, width: usize) -> Result<Vec<u8>, String> {
    let file = path.display().to_string();
    let scale = format!("scale={width}:-2");
    // One ffmpeg per frame: a seek before the input jumps straight to the frame, which is much
    // faster than decoding the whole span.
    std::thread::scope(|s| {
        let jobs: Vec<_> = times
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let out = dir.join(format!("{i:03}.jpg")).display().to_string();
                let (file, scale) = (&file, &scale);
                s.spawn(move || {
                    let at = format!("{t:.3}");
                    let args = [
                        "-v",
                        "error",
                        "-ss",
                        &at,
                        "-i",
                        file,
                        "-frames:v",
                        "1",
                        "-vf",
                        scale,
                        "-q:v",
                        "4",
                        "-y",
                        &out,
                    ];
                    apps::run("ffmpeg", &args, None)
                })
            })
            .collect();
        jobs.into_iter().try_for_each(|j| j.join().unwrap_or_else(|_| Err("ffmpeg stopped".into())).map(drop))
    })?;
    let rows = times.len().div_ceil(cols);
    let input = dir.join("%03d.jpg").display().to_string();
    let sheet = dir.join("sheet.jpg");
    let tile = format!("tile={cols}x{rows}:padding=4");
    let out = sheet.display().to_string();
    apps::run("ffmpeg", &["-v", "error", "-i", &input, "-vf", &tile, "-frames:v", "1", "-q:v", "4", "-y", &out], None)?;
    std::fs::read(&sheet).map_err(|e| e.to_string())
}

/// Subtitle lines as `h:mm:ss  text`, from a file next to the video or a track in it.
pub fn subtitles(
    path: &Path,
    track: Option<usize>,
    words: &[String],
    from: Option<f64>,
    to: Option<f64>,
) -> Result<String, String> {
    let file = path.display().to_string();
    let srt = match (track, subtitle_files(path).first()) {
        (None, Some(side)) => {
            apps::run("ffmpeg", &["-v", "error", "-i", &side.display().to_string(), "-f", "srt", "-"], None)?
        }
        (t, _) => {
            let map = format!("0:s:{}", t.unwrap_or(0));
            apps::run("ffmpeg", &["-v", "error", "-i", &file, "-map", &map, "-f", "srt", "-"], None).map_err(|e| {
                format!(
                    "{e}\nmatinee_video_info lists the subtitle tracks. Picture subtitles (PGS, VobSub) have no text."
                )
            })?
        }
    };
    let lines: Vec<String> = cues(&srt)
        .into_iter()
        .filter(|(t, _)| from.is_none_or(|f| *t >= f) && to.is_none_or(|e| *t <= e))
        .filter(|(_, line)| words.is_empty() || words.iter().any(|w| line.to_lowercase().contains(w)))
        .map(|(t, line)| format!("{}  {line}", clock(t)))
        .collect();
    if lines.is_empty() {
        return Ok("No subtitle line matches.".into());
    }
    Ok(apps::first_lines(&lines.join("\n"), MAX_LINES))
}

/// The start time and the text of each SRT cue.
fn cues(srt: &str) -> Vec<(f64, String)> {
    srt.replace('\r', "")
        .split("\n\n")
        .filter_map(|block| {
            let mut lines = block.lines().skip_while(|l| !l.contains("-->"));
            let start = seconds(lines.next()?.split("-->").next()?.trim())?;
            let text = lines.map(strip_tags).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
            (!text.is_empty()).then_some((start, text))
        })
        .collect()
}

/// `01:02:03,450` as seconds.
fn seconds(t: &str) -> Option<f64> {
    let mut p = t.replace(',', ".").split(':').map(|x| x.parse::<f64>().ok()).collect::<Option<Vec<_>>>()?.into_iter();
    Some(p.next()? * 3600.0 + p.next()? * 60.0 + p.next()?)
}

/// Removes `<i>` and `{\an8}` style markup.
fn strip_tags(line: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for c in line.chars() {
        match c {
            '<' | '{' => depth += 1,
            '>' | '}' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.trim().to_string()
}

fn subtitle_files(path: &Path) -> Vec<PathBuf> {
    let (Some(dir), Some(stem)) = (path.parent(), path.file_stem().and_then(|s| s.to_str())) else { return Vec::new() };
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(stem)))
        .filter(|p| {
            p.extension().and_then(|e| e.to_str()).is_some_and(|e| SUBTITLE_FILES.contains(&e.to_lowercase().as_str()))
        })
        .collect();
    // SRT first: it is the plainest.
    found.sort_by_key(|p| (p.extension().is_none_or(|e| e != "srt"), p.clone()));
    found
}

fn length(path: &Path) -> Result<f64, String> {
    let out = apps::run(
        "ffprobe",
        &["-v", "error", "-show_entries", "format=duration", "-of", "default=nw=1:nk=1", &path.display().to_string()],
        None,
    )?;
    out.trim().parse().map_err(|_| format!("{} has no length; is it a video?", path.display()))
}

fn clock(s: f64) -> String {
    let s = s.max(0.0) as u64;
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

fn nanos() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos())
}

/// The screen from `viewfinder shot`, made smaller as a JPEG, so it stays under the image size limit.
pub fn screenshot(monitor: &str) -> Result<Vec<Value>, String> {
    let dir = std::env::temp_dir().join(format!("soroi-mcp-{}-{}", std::process::id(), nanos()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let (png, jpg) = (dir.join("screen.png").display().to_string(), dir.join("screen.jpg").display().to_string());
    let mut a = vec!["shot", &png];
    if !monitor.is_empty() {
        a.extend(["--monitor", monitor]);
    }
    let shot = apps::run("viewfinder", &a, None).and_then(|_| {
        apps::run(
            "ffmpeg",
            &["-v", "error", "-i", &png, "-vf", "scale='min(1600,iw)':-2", "-q:v", "4", "-y", &jpg],
            None,
        )?;
        std::fs::read(&jpg).map_err(|e| e.to_string())
    });
    let _ = std::fs::remove_dir_all(&dir);
    Ok(vec![json!({ "type": "image", "data": base64(&shot?), "mimeType": "image/jpeg" })])
}

fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { ABC[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_srt_cues() {
        let srt = "1\r\n00:00:01,500 --> 00:00:03,000\r\n<i>Run, Forrest,</i>\r\nrun!\r\n\r\n2\n01:02:03,000 --> 01:02:05,000\n{\\an8}Hello\n";
        assert_eq!(cues(srt), vec![(1.5, "Run, Forrest, run!".into()), (3723.0, "Hello".into())]);
    }

    #[test]
    fn encodes_base64() {
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"M"), "TQ==");
    }
}
