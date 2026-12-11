//! `--demo`: makes three short episodes with ffmpeg in a temp folder, with subtitles, so the
//! player, the playlist and the tracks panel have something to show.

use std::path::PathBuf;
use std::process::{Command, Stdio};

const SUBS: &str = "1
00:00:01,000 --> 00:00:09,000
The light came in low over the hills.

2
00:00:10,000 --> 00:00:19,000
Nobody had told the morning it was a Monday.

3
00:00:20,000 --> 00:00:29,000
So it took its time, the way mornings do.
";

pub fn write() -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join("matinee-demo");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let names = ["Morning Light - 01 - Dawn.mkv", "Morning Light - 02 - Tide.mkv", "Morning Light - 03 - Dusk.mkv"];
    let colors = [
        ["0x191724", "0x31748f", "0xc4a7e7", "0xebbcba"],
        ["0x191724", "0x9ccfd8", "0x31748f", "0xc4a7e7"],
        ["0x191724", "0xeb6f92", "0xf6c177", "0xc4a7e7"],
    ];
    let srt = dir.join("subs.srt");
    std::fs::write(&srt, SUBS).map_err(|e| e.to_string())?;
    for (name, c) in names.iter().zip(colors) {
        let out = dir.join(name);
        if out.exists() {
            continue;
        }
        let part = dir.join(format!("{name}.part.mkv"));
        let video =
            format!("gradients=s=1280x720:r=24:c0={}:c1={}:c2={}:c3={}:n=4:speed=0.01:d=90", c[0], c[1], c[2], c[3]);
        let ok = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i", &video])
            .args(["-f", "lavfi", "-i", "sine=frequency=196:sample_rate=48000:d=90"])
            .arg("-i")
            .arg(&srt)
            .args(["-map", "0:v", "-map", "1:a", "-map", "2:s", "-c:v", "libx264", "-preset", "veryfast", "-crf", "30"])
            .args(["-c:a", "aac", "-b:a", "96k", "-c:s", "srt", "-metadata:s:a:0", "language=eng"])
            .args([
                "-metadata:s:s:0",
                "language=eng",
                "-metadata:s:s:0",
                "title=English",
                "-disposition:s:0",
                "default",
            ])
            .arg(&part)
            .stdin(Stdio::null())
            .status()
            .map_err(|_| "--demo needs ffmpeg".to_string())?;
        if !ok.success() {
            let _ = std::fs::remove_file(&part);
            return Err("ffmpeg could not make the demo video".into());
        }
        std::fs::rename(&part, &out).map_err(|e| e.to_string())?;
    }
    Ok(dir)
}
