//! The mpv player and what the views read from it each frame.

use std::sync::Arc;

use crate::mpv::{Event, Mpv};

/// The loudest volume, in percent. Quiet files need more than 100.
pub const VOLUME_MAX: f64 = 150.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Video,
    Audio,
    Sub,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub id: i64,
    pub kind: Kind,
    pub title: String,
    pub lang: String,
    pub codec: String,
    pub selected: bool,
    pub external: bool,
    /// Audio channels, like 6 for 5.1.
    pub channels: i64,
}

impl Track {
    /// "English · AC-3 5.1", or "Track 2" when the file names nothing.
    pub fn label(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if !self.title.is_empty() {
            parts.push(self.title.clone());
        }
        if !self.lang.is_empty() {
            let lang = language(&self.lang);
            if !lang.is_empty() && !parts.iter().any(|p| p.eq_ignore_ascii_case(&lang)) {
                parts.push(lang);
            }
        }
        if parts.is_empty() {
            parts.push(format!("Track {}", self.id));
        }
        parts.join(" · ")
    }

    pub fn detail(&self) -> String {
        let mut d = self.codec.to_uppercase();
        if self.kind == Kind::Audio && self.channels > 0 {
            d = format!("{d} {}", channels(self.channels));
        }
        if self.external {
            d = format!("{d} · file");
        }
        d.trim().to_string()
    }
}

fn channels(n: i64) -> String {
    match n {
        1 => "mono".into(),
        2 => "stereo".into(),
        6 => "5.1".into(),
        8 => "7.1".into(),
        n => format!("{n} ch"),
    }
}

/// English names for the language codes films use most. Others show as the code.
pub fn language(code: &str) -> String {
    let name = match code.to_ascii_lowercase().as_str() {
        "en" | "eng" => "English",
        "et" | "est" => "Estonian",
        "de" | "ger" | "deu" => "German",
        "fr" | "fre" | "fra" => "French",
        "es" | "spa" => "Spanish",
        "it" | "ita" => "Italian",
        "ru" | "rus" => "Russian",
        "fi" | "fin" => "Finnish",
        "sv" | "swe" => "Swedish",
        "no" | "nor" | "nob" => "Norwegian",
        "da" | "dan" => "Danish",
        "nl" | "dut" | "nld" => "Dutch",
        "pl" | "pol" => "Polish",
        "pt" | "por" => "Portuguese",
        "ja" | "jpn" => "Japanese",
        "ko" | "kor" => "Korean",
        "zh" | "chi" | "zho" => "Chinese",
        "uk" | "ukr" => "Ukrainian",
        "lv" | "lav" => "Latvian",
        "lt" | "lit" => "Lithuanian",
        "und" => "",
        _ => return code.to_string(),
    };
    name.to_string()
}

/// What the views show. Read from mpv once per frame.
#[derive(Clone, Debug, Default)]
pub struct Status {
    pub pos: f64,
    pub dur: f64,
    pub paused: bool,
    pub volume: f64,
    pub muted: bool,
    pub speed: f64,
    pub eof: bool,
    pub idle: bool,
    pub buffering: bool,
    /// Seconds of the stream that are loaded ahead of the position.
    pub cached: f64,
    pub title: String,
    /// Display size of the video, None for audio.
    pub video: Option<(i64, i64)>,
    pub sub_delay: f64,
    pub audio_delay: f64,
    pub sub_scale: f64,
    pub sub_visible: bool,
    pub ab: (Option<f64>, Option<f64>),
    pub loop_file: bool,
}

pub struct Player {
    pub mpv: Arc<Mpv>,
    pub status: Status,
    pub tracks: Vec<Track>,
    track_count: i64,
}

impl Player {
    pub fn new(screenshot_dir: &str) -> Result<Player, String> {
        let max = VOLUME_MAX.to_string();
        // MATINEE_MPV_LOG names a file for mpv's own log, for bug hunts.
        let log = std::env::var("MATINEE_MPV_LOG").unwrap_or_default();
        let mpv = Mpv::new(&[
            ("log-file", &log),
            ("vo", "libmpv"),
            // Uses the user's GPU decoder when it is known to work, else decodes on the CPU.
            ("hwdec", "auto-safe"),
            ("config", "no"),
            ("load-scripts", "no"),
            ("osc", "no"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("terminal", "no"),
            ("idle", "yes"),
            // Stops on the last frame. Matinee picks the next file itself, with its own resume.
            ("keep-open", "yes"),
            ("osd-level", "0"),
            ("ytdl", "yes"),
            ("sub-auto", "fuzzy"),
            ("volume-max", &max),
            ("screenshot-directory", screenshot_dir),
            ("screenshot-format", "png"),
            ("hr-seek", "yes"),
            ("cache", "auto"),
            ("demuxer-max-bytes", "150MiB"),
        ])?;
        Ok(Player { mpv: Arc::new(mpv), status: Status::default(), tracks: Vec::new(), track_count: -1 })
    }

    pub fn on_wakeup(&mut self, f: impl Fn() + Send + Sync + 'static) {
        if let Some(m) = Arc::get_mut(&mut self.mpv) {
            m.on_wakeup(f);
        }
    }

    pub fn events(&self) -> Vec<Event> {
        std::iter::from_fn(|| self.mpv.event()).collect()
    }

    /// Reads the status. The track list is read again only when it changed size or a file loaded.
    pub fn poll(&mut self, file_loaded: bool) {
        let m = &self.mpv;
        let s = &mut self.status;
        s.pos = m.f64("time-pos").unwrap_or(0.0);
        s.dur = m.f64("duration").unwrap_or(0.0);
        s.paused = m.flag("pause").unwrap_or(true);
        s.volume = m.f64("volume").unwrap_or(100.0);
        s.muted = m.flag("mute").unwrap_or(false);
        s.speed = m.f64("speed").unwrap_or(1.0);
        s.eof = m.flag("eof-reached").unwrap_or(false);
        s.idle = m.flag("idle-active").unwrap_or(true);
        s.buffering = m.flag("paused-for-cache").unwrap_or(false) || m.flag("seeking").unwrap_or(false);
        s.cached = m.f64("demuxer-cache-time").map(|t| t - s.pos).unwrap_or(0.0).max(0.0);
        s.sub_delay = m.f64("sub-delay").unwrap_or(0.0);
        s.audio_delay = m.f64("audio-delay").unwrap_or(0.0);
        s.sub_scale = m.f64("sub-scale").unwrap_or(1.0);
        s.sub_visible = m.flag("sub-visibility").unwrap_or(true);
        s.ab = (m.f64("ab-loop-a"), m.f64("ab-loop-b"));
        s.loop_file = m.str("loop-file").is_some_and(|v| v != "no");
        let w = m.i64("dwidth");
        let h = m.i64("dheight");
        let has_video = m.str("vid").is_some_and(|v| v != "no");
        s.video = match (w, h) {
            (Some(w), Some(h)) if has_video && w > 0 && h > 0 => Some((w, h)),
            _ => None,
        };
        if file_loaded || s.title.is_empty() {
            s.title = m.str("media-title").unwrap_or_default();
        }
        let count = m.i64("track-list/count").unwrap_or(0);
        if file_loaded || count != self.track_count {
            self.read_tracks();
        }
    }

    pub fn read_tracks(&mut self) {
        let m = &self.mpv;
        let count = m.i64("track-list/count").unwrap_or(0);
        self.track_count = count;
        self.tracks = (0..count)
            .filter_map(|i| {
                let p = |k: &str| m.str(&format!("track-list/{i}/{k}"));
                let kind = match p("type")?.as_str() {
                    "video" => Kind::Video,
                    "audio" => Kind::Audio,
                    "sub" => Kind::Sub,
                    _ => return None,
                };
                Some(Track {
                    id: m.i64(&format!("track-list/{i}/id"))?,
                    kind,
                    title: p("title").unwrap_or_default(),
                    lang: p("lang").unwrap_or_default(),
                    codec: p("codec").unwrap_or_default(),
                    selected: m.flag(&format!("track-list/{i}/selected")).unwrap_or(false),
                    external: m.flag(&format!("track-list/{i}/external")).unwrap_or(false),
                    channels: m.i64(&format!("track-list/{i}/demux-channel-count")).unwrap_or(0),
                })
            })
            .collect();
    }

    pub fn tracks(&self, kind: Kind) -> impl Iterator<Item = &Track> {
        self.tracks.iter().filter(move |t| t.kind == kind)
    }

    pub fn load(&self, source: &str, start: Option<f64>) -> Result<(), String> {
        let start = start.map(|s| format!("{s:.3}")).unwrap_or_else(|| "none".into());
        let _ = self.mpv.set_str("start", &start);
        self.mpv.command(&["loadfile", source, "replace"])
    }

    pub fn stop(&self) {
        let _ = self.mpv.command(&["stop"]);
    }

    pub fn set_pause(&self, on: bool) {
        let _ = self.mpv.set_flag("pause", on);
    }

    pub fn toggle_pause(&self) {
        // At the end, play starts the file over, like other players.
        if self.status.eof {
            let _ = self.mpv.command(&["seek", "0", "absolute"]);
            self.set_pause(false);
            return;
        }
        let _ = self.mpv.command(&["cycle", "pause"]);
    }

    pub fn seek_to(&self, secs: f64) {
        let _ = self.mpv.command(&["seek", &format!("{:.3}", secs.max(0.0)), "absolute"]);
    }

    pub fn seek_by(&self, secs: f64) {
        let _ = self.mpv.command(&["seek", &format!("{secs:.3}"), "relative", "exact"]);
    }

    /// Fast seek to the nearest keyframe, for dragging on the seek bar.
    pub fn scrub_to(&self, secs: f64) {
        let _ = self.mpv.command(&["seek", &format!("{:.3}", secs.max(0.0)), "absolute", "keyframes"]);
    }

    pub fn set_volume(&self, v: f64) {
        let _ = self.mpv.set_f64("volume", v.clamp(0.0, VOLUME_MAX));
    }

    pub fn set_mute(&self, on: bool) {
        let _ = self.mpv.set_flag("mute", on);
    }

    pub fn set_speed(&self, v: f64) {
        let _ = self.mpv.set_f64("speed", v.clamp(0.25, 4.0));
    }

    pub fn frame_step(&self, forward: bool) {
        let _ = self.mpv.command(&[if forward { "frame-step" } else { "frame-back-step" }]);
    }

    pub fn ab_loop(&self) {
        let _ = self.mpv.command(&["ab-loop"]);
    }

    pub fn set_loop_file(&self, on: bool) {
        let _ = self.mpv.set_str("loop-file", if on { "inf" } else { "no" });
    }

    pub fn set_track(&self, kind: Kind, id: Option<i64>) {
        let prop = match kind {
            Kind::Video => "vid",
            Kind::Audio => "aid",
            Kind::Sub => "sid",
        };
        let v = id.map(|i| i.to_string()).unwrap_or_else(|| "no".into());
        let _ = self.mpv.set_str(prop, &v);
    }

    pub fn cycle(&self, kind: Kind) {
        let _ = self.mpv.command(&["cycle", if kind == Kind::Sub { "sub" } else { "audio" }]);
    }

    pub fn add_sub(&self, path: &str) -> Result<(), String> {
        self.mpv.command(&["sub-add", path, "select"])
    }

    pub fn set_sub_delay(&self, v: f64) {
        let _ = self.mpv.set_f64("sub-delay", v);
    }

    pub fn set_audio_delay(&self, v: f64) {
        let _ = self.mpv.set_f64("audio-delay", v);
    }

    pub fn set_sub_scale(&self, v: f64) {
        let _ = self.mpv.set_f64("sub-scale", v.clamp(0.3, 3.0));
    }

    pub fn set_sub_visible(&self, on: bool) {
        let _ = self.mpv.set_flag("sub-visibility", on);
    }

    /// Saves the frame as shown, with subtitles, to `path`.
    pub fn screenshot(&self, path: &str) -> Result<(), String> {
        self.mpv.command(&["screenshot-to-file", path, "subtitles"])
    }

    /// Facts for the info panel, as label and value.
    pub fn info(&self) -> Vec<(&'static str, String)> {
        let m = &self.mpv;
        let mut v = Vec::new();
        let mut add = |k: &'static str, val: Option<String>| {
            if let Some(val) = val.filter(|s| !s.is_empty()) {
                v.push((k, val));
            }
        };
        add("Format", m.str("file-format"));
        if let (Some(w), Some(h)) = (m.i64("video-params/w"), m.i64("video-params/h")) {
            let fps = m.f64("container-fps").map(|f| format!(" · {f:.3} fps").replace(".000", "")).unwrap_or_default();
            add("Video", Some(format!("{w} × {h}{fps}")));
        }
        add("Video codec", m.str("video-format").map(|f| f.to_uppercase()));
        let hdr = match m.str("video-params/gamma").as_deref() {
            Some("pq") => Some("HDR10 (PQ), tone mapped".to_string()),
            Some("hlg") => Some("HLG, tone mapped".to_string()),
            _ => None,
        };
        add("HDR", hdr);
        let hw = m.str("hwdec-current").filter(|s| s != "no");
        add("Decoding", Some(hw.map(|h| format!("GPU ({h})")).unwrap_or_else(|| "CPU".into())));
        add("Audio codec", m.str("audio-codec-name"));
        if let Some(rate) = m.i64("audio-params/samplerate") {
            let ch = m.i64("audio-params/channel-count").map(|c| format!(" · {}", channels(c))).unwrap_or_default();
            add("Audio", Some(format!("{:.1} kHz{ch}", rate as f64 / 1000.0).replace(".0 kHz", " kHz")));
        }
        add("Size", m.i64("file-size").map(crate::fmt::bytes));
        add("Dropped frames", m.i64("frame-drop-count").filter(|n| *n > 0).map(|n| n.to_string()));
        v
    }
}

/// Tells whether mpv can find yt-dlp, which web pages like YouTube need.
pub fn has_ytdl() -> bool {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).any(|d| d.join("yt-dlp").is_file() || d.join("youtube-dl").is_file())
}

/// The command that installs yt-dlp on this system.
pub fn ytdl_install() -> &'static str {
    if cfg!(target_os = "macos") {
        "brew install yt-dlp"
    } else if std::path::Path::new("/usr/bin/pacman").exists() {
        "sudo pacman -S yt-dlp"
    } else if std::path::Path::new("/usr/bin/apt").exists() {
        "sudo apt install yt-dlp"
    } else {
        "install yt-dlp"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(title: &str, lang: &str) -> Track {
        Track {
            id: 2,
            kind: Kind::Audio,
            title: title.into(),
            lang: lang.into(),
            codec: "ac3".into(),
            selected: false,
            external: false,
            channels: 6,
        }
    }

    #[test]
    fn track_labels() {
        assert_eq!(track("", "eng").label(), "English");
        assert_eq!(track("Commentary", "eng").label(), "Commentary · English");
        assert_eq!(track("English", "en").label(), "English");
        assert_eq!(track("", "").label(), "Track 2");
        assert_eq!(track("", "xx").label(), "xx");
        assert_eq!(track("", "eng").detail(), "AC3 5.1");
    }
}
