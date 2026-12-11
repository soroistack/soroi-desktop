use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, ColorImage, Ui, ViewportCommand};

use crate::awake::Awake;
use crate::history::History;
use crate::mpv::{Display, EndReason, Event};
use crate::pick::{self, Picked};
use crate::player::{Kind, Player, VOLUME_MAX};
use crate::playlist::{self, Playlist};
use crate::settings::Settings;
use crate::theme::{self, Choice, Palette, Theme};
use crate::thumbs::Thumbs;
use crate::video::Video;
use crate::{fmt, views};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Tracks,
    Playlist,
    Info,
}

impl Panel {
    pub fn from_key(s: &str) -> Option<Panel> {
        match s {
            "tracks" => Some(Panel::Tracks),
            "playlist" => Some(Panel::Playlist),
            "info" => Some(Panel::Info),
            _ => None,
        }
    }
}

#[derive(Default)]
pub struct Options {
    pub sources: Vec<String>,
    pub theme: Option<Choice>,
    pub start: Option<f64>,
    pub fullscreen: bool,
    pub screenshot: Option<PathBuf>,
    /// Screenshots only: opens this panel.
    pub panel: Option<Panel>,
    /// Screenshots only: pauses here, in seconds.
    pub at: Option<f64>,
    /// Screenshots only: points at this fraction of the seek bar.
    pub hover: Option<f32>,
    /// Screenshots only: reads the recent list from this file instead of the real history.
    pub history: Option<PathBuf>,
}

impl Options {
    pub fn parse(args: &[String]) -> Result<Options, String> {
        let mut o = Options::default();
        let mut it = args.iter();
        while let Some(a) = it.next() {
            let mut value = || it.next().cloned().ok_or(format!("{a} needs a value"));
            let num = |v: String| v.parse::<f64>().map_err(|_| format!("{a} needs a number"));
            match a.as_str() {
                "--theme" => o.theme = Some(Choice::from_key(&value()?).ok_or("unknown theme")?),
                "--start" => o.start = Some(num(value()?)?),
                "--fullscreen" | "-f" => o.fullscreen = true,
                "--screenshot" => o.screenshot = Some(PathBuf::from(value()?)),
                "--panel" => {
                    o.panel = Some(Panel::from_key(&value()?).ok_or("--panel takes tracks, playlist or info")?)
                }
                "--at" => o.at = Some(num(value()?)?),
                "--hover" => o.hover = Some(num(value()?)? as f32),
                "--history" => o.history = Some(PathBuf::from(value()?)),
                "--" => o.sources.extend(it.by_ref().cloned()),
                s if s.starts_with("--") => return Err(format!("unknown argument {a}")),
                _ => o.sources.push(a.clone()),
            }
        }
        Ok(o)
    }
}

pub struct Shot {
    pub path: PathBuf,
    pub frames: usize,
    pub requested: bool,
    pub image: Arc<Mutex<Option<Arc<ColorImage>>>>,
    pub started: Instant,
    pub at: Option<f64>,
    pub hover: Option<f32>,
    /// When the file was loaded and paused at `at`.
    pub settled: Option<Instant>,
}

pub struct Toast {
    pub text: String,
    pub error: bool,
    pub at: Instant,
}

pub struct App {
    pub settings: Settings,
    pub history: History,
    pub player: Option<Player>,
    /// Why nothing can play: libmpv is missing or cannot draw.
    pub error: Option<String>,
    pub video: Video,
    pub playlist: Playlist,
    /// The source mpv has loaded.
    pub loaded: Option<String>,
    track_no: u64,
    pub panel: Option<Panel>,
    /// The selected row of the open panel, for the keyboard.
    pub panel_sel: usize,
    /// The panel that slides out after it closed.
    last_panel: Option<Panel>,
    /// The keyboard moved in the panel, so it scrolls to the row once.
    pub panel_scroll: bool,
    /// The selected row of the recent list.
    pub recent_sel: usize,
    pub fullscreen: bool,
    pub moved_at: Instant,
    /// The pointer is over the controls, so they stay.
    pub over_controls: bool,
    /// mpv's `sub-pos` now, in percent of the height.
    pub sub_pos: f64,
    /// Where the seek bar is held, in seconds.
    pub dragging: Option<f64>,
    pub toast: Option<Toast>,
    pub thumbs: Thumbs,
    picking: Option<Receiver<Picked>>,
    pub bug: soroi_desktop_report::BugDialog,
    pub shot: Option<Shot>,
    #[cfg(not(target_os = "macos"))]
    mpris: Option<crate::mpris::Mpris>,
    awake: Awake,
    saved_at: Instant,
    settings_dirty: bool,
    /// The end of the file was handled, so the next file starts once.
    ended: bool,
    /// Files from the command line. They open once mpv's renderer exists.
    pending: Vec<String>,
    /// Plays from this position instead of the saved one: `--start`.
    start: Option<f64>,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    pub title: String,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        theme::install(&cc.egui_ctx);
        let ctx = cc.egui_ctx.clone();
        let mut settings = Settings::load();
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        let history = match &opts.history {
            Some(p) => History::from_file(p),
            None => History::load(),
        };
        let shots = screenshot_dir();
        let (player, error) = match Player::new(&shots.display().to_string()) {
            Ok(mut p) => {
                let c = ctx.clone();
                p.on_wakeup(move || c.request_repaint());
                p.set_volume(settings.volume);
                p.set_mute(settings.muted);
                p.set_sub_scale(settings.sub_scale);
                (Some(p), None)
            }
            Err(e) => (None, Some(e)),
        };
        let display = display(cc);
        let shot = opts.screenshot.map(|path| Shot {
            path,
            frames: 0,
            requested: false,
            image: Arc::new(Mutex::new(None)),
            started: Instant::now(),
            at: opts.at,
            hover: opts.hover,
            settled: None,
        });
        #[cfg(not(target_os = "macos"))]
        let mpris = if shot.is_none() { crate::mpris::Mpris::start(&ctx) } else { None };
        let mut app = App {
            settings,
            history,
            player,
            error,
            video: Video::new(cc.get_proc_address.clone(), display),
            playlist: Playlist::default(),
            loaded: None,
            track_no: 0,
            panel: opts.panel,
            panel_sel: 0,
            last_panel: opts.panel,
            panel_scroll: false,
            recent_sel: 0,
            fullscreen: false,
            moved_at: Instant::now(),
            over_controls: false,
            dragging: None,
            sub_pos: 100.0,
            toast: None,
            thumbs: Thumbs::new(&ctx),
            picking: None,
            bug: Default::default(),
            shot,
            #[cfg(not(target_os = "macos"))]
            mpris,
            awake: Awake::new(),
            saved_at: Instant::now(),
            settings_dirty: false,
            ended: false,
            start: opts.start,
            pending: opts.sources,
            system_palette: theme::detect_system(),
            applied: None,
            title: String::new(),
        };
        if opts.fullscreen {
            app.toggle_fullscreen(&ctx);
        }
        app
    }

    /// Opens files, a folder or links. One file plays with its folder as the playlist.
    pub fn open(&mut self, sources: &[String]) {
        if sources.is_empty() {
            return;
        }
        if self.player.is_none() {
            let e = self.error.clone().unwrap_or_default();
            self.say(&e, true);
            return;
        }
        let history = &self.history;
        let pl = Playlist::build(sources, |items| {
            // A folder starts at the first file not watched to the end.
            items.iter().position(|s| !history.get(s).is_some_and(|e| e.finished())).unwrap_or(0)
        });
        if pl.items.is_empty() {
            self.say("No video or audio files there", true);
            return;
        }
        let i = pl.index;
        self.playlist = pl;
        self.play(i);
    }

    /// Plays item `i` of the playlist, from where it stopped last time.
    pub fn play(&mut self, i: usize) {
        self.save_position();
        let Some(src) = self.playlist.items.get(i).cloned() else { return };
        self.playlist.index = i;
        let Some(player) = &self.player else { return };
        let resume = self.start.take().or_else(|| self.history.get(&src).and_then(|e| e.resume()));
        let resume = if self.shot.as_ref().is_some_and(|s| s.at.is_some()) { None } else { resume };
        match player.load(&src, resume) {
            Ok(()) => {
                player.set_pause(false);
                self.loaded = Some(src.clone());
                self.track_no += 1;
                self.ended = false;
                self.dragging = None;
                self.moved_at = Instant::now();
                if let Some(at) = resume {
                    self.say(&format!("Resumed at {} · Home starts over", fmt::time(at)), false);
                } else {
                    self.toast = None;
                }
                if self.shot.is_none() {
                    // Shows the file at once in the recent list, even before a position is saved.
                    let old = self.history.get(&src).map(|e| (e.pos, e.dur)).unwrap_or((0.0, 0.0));
                    self.history.set(&src, "", old.0, old.1);
                    self.history.save();
                }
            }
            Err(e) => self.say(&format!("Cannot play {}: {e}", fmt::name(&src)), true),
        }
    }

    pub fn next(&mut self) {
        if self.playlist.has_next() {
            self.play(self.playlist.index + 1);
        }
    }

    /// The previous file, or the start of this one when it played for a while.
    pub fn prev(&mut self) {
        let pos = self.player.as_ref().map(|p| p.status.pos).unwrap_or(0.0);
        if pos > 5.0 || !self.playlist.has_prev() {
            if let Some(p) = &self.player {
                p.seek_to(0.0);
            }
        } else {
            self.play(self.playlist.index - 1);
        }
    }

    /// Stops and goes back to the start screen with the recent list.
    pub fn close_file(&mut self, ctx: &egui::Context) {
        self.save_position();
        if let Some(p) = &self.player {
            p.stop();
        }
        self.loaded = None;
        self.playlist = Playlist::default();
        self.panel = None;
        self.recent_sel = 0;
        if self.fullscreen {
            self.toggle_fullscreen(ctx);
        }
    }

    pub fn save_position(&mut self) {
        let (Some(src), Some(p)) = (&self.loaded, &self.player) else { return };
        let s = &p.status;
        if self.shot.is_some() || (s.pos <= 0.0 && s.dur <= 0.0) {
            return;
        }
        let pos = if s.eof { s.dur } else { s.pos };
        let title = if fmt::is_url(src) { s.title.as_str() } else { "" };
        self.history.set(src, title, pos, s.dur);
        self.history.save();
        self.saved_at = Instant::now();
    }

    pub fn playing(&self) -> bool {
        self.loaded.is_some()
            && self.player.as_ref().is_some_and(|p| !p.status.paused && !p.status.idle && !p.status.eof)
    }

    pub fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        self.fullscreen = !self.fullscreen;
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(self.fullscreen));
    }

    pub fn toggle_panel(&mut self, p: Panel) {
        self.panel = if self.panel == Some(p) { None } else { Some(p) };
        self.panel_sel = 0;
        if self.panel.is_some() {
            self.last_panel = self.panel;
        }
    }

    pub fn last_panel(&self) -> Option<Panel> {
        self.last_panel
    }

    /// True once after the keyboard moved in the panel.
    pub fn panel_moved(&mut self) -> bool {
        std::mem::take(&mut self.panel_scroll)
    }

    pub fn pick_media(&mut self, ctx: &egui::Context) {
        self.pick(false, ctx);
    }

    pub fn pick_subtitle(&mut self, ctx: &egui::Context) {
        self.pick(true, ctx);
    }

    fn pick(&mut self, subtitle: bool, ctx: &egui::Context) {
        if self.picking.is_some() {
            return;
        }
        let (tx, rx) = channel();
        pick::open(subtitle, tx, ctx.clone());
        self.picking = Some(rx);
    }

    pub fn add_subtitle(&mut self, path: &str) {
        let Some(p) = &self.player else { return };
        match p.add_sub(path) {
            Ok(()) => self.say(&format!("Subtitles: {}", fmt::name(path)), false),
            Err(e) => self.say(&format!("Cannot load {}: {e}", fmt::name(path)), true),
        }
    }

    pub fn change_volume(&mut self, by: f64) {
        let Some(p) = &self.player else { return };
        let v = (p.status.volume + by).clamp(0.0, VOLUME_MAX).round();
        p.set_volume(v);
        if p.status.muted {
            p.set_mute(false);
            self.settings.muted = false;
        }
        self.settings.volume = v;
        self.settings_dirty = true;
        self.say(&format!("Volume {v:.0} %"), false);
    }

    pub fn set_volume(&mut self, v: f64) {
        let Some(p) = &self.player else { return };
        p.set_volume(v);
        if p.status.muted && v > 0.0 {
            p.set_mute(false);
            self.settings.muted = false;
        }
        self.settings.volume = v.clamp(0.0, VOLUME_MAX);
        self.settings_dirty = true;
    }

    pub fn toggle_mute(&mut self) {
        let Some(p) = &self.player else { return };
        let on = !p.status.muted;
        p.set_mute(on);
        self.settings.muted = on;
        self.settings_dirty = true;
        self.say(if on { "Muted" } else { "Sound on" }, false);
    }

    pub fn set_speed(&mut self, v: f64) {
        let Some(p) = &self.player else { return };
        let v = ((v * 100.0).round() / 100.0).clamp(0.25, 4.0);
        p.set_speed(v);
        self.say(&format!("Speed {}", fmt::speed(v)), false);
    }

    pub fn nudge_sub_delay(&mut self, by: f64) {
        let Some(p) = &self.player else { return };
        let v = ((p.status.sub_delay + by) * 10.0).round() / 10.0;
        p.set_sub_delay(v);
        self.say(&format!("Subtitle delay {}", fmt::offset(v)), false);
    }

    pub fn nudge_audio_delay(&mut self, by: f64) {
        let Some(p) = &self.player else { return };
        let v = ((p.status.audio_delay + by) * 10.0).round() / 10.0;
        p.set_audio_delay(v);
        self.say(&format!("Audio delay {}", fmt::offset(v)), false);
    }

    pub fn nudge_sub_scale(&mut self, by: f64) {
        let Some(p) = &self.player else { return };
        let v = ((p.status.sub_scale + by) * 10.0).round() / 10.0;
        p.set_sub_scale(v);
        self.settings.sub_scale = v.clamp(0.3, 3.0);
        self.settings_dirty = true;
        self.say(&format!("Subtitle size {:.0} %", self.settings.sub_scale * 100.0), false);
    }

    pub fn toggle_subs(&mut self) {
        let Some(p) = &self.player else { return };
        let on = !p.status.sub_visible;
        p.set_sub_visible(on);
        self.say(if on { "Subtitles on" } else { "Subtitles off" }, false);
    }

    pub fn cycle_track(&mut self, kind: Kind) {
        let Some(p) = &mut self.player else { return };
        p.cycle(kind);
        p.read_tracks();
        let name = p.tracks(kind).find(|t| t.selected).map(|t| t.label());
        let what = if kind == Kind::Sub { "Subtitles" } else { "Audio" };
        let msg = format!("{what}: {}", name.unwrap_or_else(|| "off".into()));
        self.say(&msg, false);
    }

    pub fn ab_loop(&mut self) {
        let Some(p) = &mut self.player else { return };
        p.ab_loop();
        let (a, b) = (p.mpv.f64("ab-loop-a"), p.mpv.f64("ab-loop-b"));
        let msg = match (a, b) {
            (Some(a), None) => format!("Loop from {}. Press L again for the end", fmt::time(a)),
            (Some(a), Some(b)) => format!("Looping {} to {}", fmt::time(a), fmt::time(b)),
            _ => "Loop off".to_string(),
        };
        self.say(&msg, false);
    }

    pub fn toggle_loop_file(&mut self) {
        let Some(p) = &self.player else { return };
        let on = !p.status.loop_file;
        p.set_loop_file(on);
        self.say(if on { "Repeats this file" } else { "Repeat off" }, false);
    }

    /// Saves the frame with its subtitles where Viewfinder saves screenshots.
    pub fn screenshot(&mut self) {
        let Some(p) = &self.player else { return };
        if p.status.video.is_none() {
            return;
        }
        let stem = self.loaded.as_deref().map(fmt::name).unwrap_or_default();
        let stem = Path::new(&stem).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or(stem);
        let file = screenshot_dir().join(format!(
            "{}-{}-{}.png",
            timestamp(),
            stem,
            fmt::time(p.status.pos).replace(':', ".")
        ));
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match p.screenshot(&file.display().to_string()) {
            Ok(()) => self.say(&format!("Saved the frame to {}", fmt::place(&file.display().to_string())), false),
            Err(e) => self.say(&format!("Cannot save the frame: {e}"), true),
        }
    }

    pub fn copy_link(&mut self, ctx: &egui::Context) {
        if let Some(src) = &self.loaded {
            ctx.copy_text(src.clone());
            self.say("Copied the path", false);
        }
    }

    pub fn cycle_theme(&mut self) {
        let all: Vec<Choice> =
            std::iter::once(Choice::System).chain(Palette::ALL.into_iter().map(Choice::Fixed)).collect();
        let i = all.iter().position(|c| *c == self.settings.theme).unwrap_or(0);
        self.settings.theme = all[(i + 1) % all.len()];
        self.settings_dirty = true;
    }

    pub fn toggle_autoplay(&mut self) {
        self.settings.autoplay = !self.settings.autoplay;
        self.settings_dirty = true;
    }

    pub fn say(&mut self, text: &str, error: bool) {
        self.toast = Some(Toast { text: text.to_string(), error, at: Instant::now() });
    }

    pub fn palette(&self, ctx: &egui::Context) -> Palette {
        match self.settings.theme {
            Choice::Fixed(p) => p,
            Choice::System => self.system_palette.unwrap_or(match ctx.system_theme() {
                Some(egui::Theme::Light) => Palette::RosePineDawn,
                _ => Palette::RosePine,
            }),
        }
    }

    pub fn theme_label(&self) -> &'static str {
        match self.settings.theme {
            Choice::System => "Like the system",
            Choice::Fixed(p) => p.label(),
        }
    }

    /// Reads mpv's events and status, and acts on the end of a file.
    fn tick(&mut self, ctx: &egui::Context) {
        let Some(p) = &mut self.player else { return };
        let mut loaded = false;
        let mut seeked = false;
        let mut failed = None;
        for e in p.events() {
            match e {
                Event::FileLoaded => loaded = true,
                Event::PlaybackRestart => seeked = true,
                Event::EndFile { reason: EndReason::Error, error } => failed = Some(error),
                _ => {}
            }
        }
        p.poll(loaded);
        if loaded && let Some(at) = self.shot.as_ref().and_then(|s| s.at) {
            p.seek_to(at);
            p.set_pause(true);
        }
        if let Some(err) = failed {
            let src = self.loaded.clone().unwrap_or_default();
            let page =
                fmt::is_url(&src) && !crate::playlist::is_media(Path::new(src.split(['?', '#']).next().unwrap_or("")));
            let text = if page && !crate::player::has_ytdl() {
                format!("Web videos need yt-dlp. Install it with: {}", crate::player::ytdl_install())
            } else {
                format!("Cannot play {}: {err}", fmt::name(&src))
            };
            // A source that never played stays out of the recent list.
            if self.shot.is_none() && self.history.get(&src).is_some_and(|e| e.dur <= 0.0) {
                self.history.remove(&src);
                self.history.save();
            }
            if self.playlist.has_next() {
                self.next();
            } else {
                self.close_file(ctx);
            }
            self.say(&text, true);
        }
        #[cfg(not(target_os = "macos"))]
        if seeked && let (Some(m), Some(p)) = (&self.mpris, &self.player) {
            m.seeked(p.status.pos);
        }
        let _ = seeked;
        let Some(p) = &self.player else { return };
        let eof = self.loaded.is_some() && p.status.eof && !p.status.loop_file;
        if eof && !self.ended {
            self.ended = true;
            self.save_position();
            if self.settings.autoplay && self.playlist.has_next() && self.shot.is_none() {
                self.next();
            }
        } else if !eof {
            self.ended = false;
        }
        if self.playing() {
            if self.saved_at.elapsed() > Duration::from_secs(10) {
                self.save_position();
                if self.settings_dirty {
                    self.settings.save();
                    self.settings_dirty = false;
                }
            }
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        let has_video = self.player.as_ref().is_some_and(|p| p.status.video.is_some());
        self.awake.set(self.playing() && has_video && self.shot.is_none());
    }

    #[cfg(not(target_os = "macos"))]
    fn mpris(&mut self, ctx: &egui::Context) {
        let Some(m) = &mut self.mpris else { return };
        let cmds = m.commands();
        let now = match (&self.player, &self.loaded) {
            (Some(p), Some(src)) => crate::mpris::Now {
                playing: !p.status.paused && !p.status.eof,
                stopped: false,
                title: if p.status.title.is_empty() { fmt::name(src) } else { p.status.title.clone() },
                url: if fmt::is_url(src) { src.clone() } else { fmt::file_url(src) },
                length: p.status.dur,
                volume: p.status.volume / 100.0,
                rate: p.status.speed,
                can_next: self.playlist.has_next(),
                can_prev: true,
                track: self.track_no,
            },
            _ => crate::mpris::Now {
                stopped: true,
                volume: self.settings.volume / 100.0,
                rate: 1.0,
                ..Default::default()
            },
        };
        let pos = self.player.as_ref().map(|p| p.status.pos).unwrap_or(0.0);
        m.update(now, pos);
        use crate::mpris::Cmd;
        for c in cmds {
            let p = self.player.as_ref();
            match c {
                Cmd::PlayPause => {
                    if let Some(p) = p {
                        p.toggle_pause()
                    }
                }
                Cmd::Play => {
                    if let Some(p) = p {
                        p.set_pause(false)
                    }
                }
                Cmd::Pause | Cmd::Stop => {
                    if let Some(p) = p {
                        p.set_pause(true)
                    }
                }
                Cmd::Next => self.next(),
                Cmd::Prev => self.prev(),
                Cmd::SeekBy(s) => {
                    if let Some(p) = p {
                        p.seek_by(s)
                    }
                }
                Cmd::SeekTo(s) => {
                    if let Some(p) = p {
                        p.seek_to(s)
                    }
                }
                Cmd::Open(src) => self.open(&[src]),
                Cmd::Volume(v) => self.set_volume(v * 100.0),
                Cmd::Rate(r) => self.set_speed(r),
                Cmd::Raise => ctx.send_viewport_cmd(ViewportCommand::Focus),
                Cmd::Quit => ctx.send_viewport_cmd(ViewportCommand::Close),
            }
        }
    }

    fn picked(&mut self) {
        let Some(rx) = &self.picking else { return };
        let msg = match rx.try_recv() {
            Ok(m) => m,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(_) => {
                self.picking = None;
                return;
            }
        };
        self.picking = None;
        match msg {
            Picked::Media(v) => self.open(&v),
            Picked::Subtitle(s) => self.add_subtitle(&s),
            Picked::Failed(e) => self.say(&e, true),
        }
    }

    /// Dropped subtitle files load into the playing video. Anything else opens.
    fn drops(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if dropped.is_empty() {
            return;
        }
        let (subs, media): (Vec<PathBuf>, Vec<PathBuf>) = dropped.into_iter().partition(|p| playlist::is_sub(p));
        if self.loaded.is_some() {
            for s in &subs {
                self.add_subtitle(&s.display().to_string());
            }
        }
        if !media.is_empty() {
            let v: Vec<String> = media.iter().map(|p| p.display().to_string()).collect();
            self.open(&v);
        }
    }

    /// Ctrl+V plays a copied link or path.
    fn pasted(&mut self, ctx: &egui::Context) {
        let text = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Paste(s) => Some(s.trim().to_string()),
                _ => None,
            })
        });
        let Some(text) = text.filter(|t| !t.is_empty()) else { return };
        let src = text.strip_prefix("file://").unwrap_or(&text).to_string();
        if fmt::is_url(&src) || Path::new(&src).exists() {
            if playlist::is_sub(Path::new(&src)) && self.loaded.is_some() {
                self.add_subtitle(&src);
            } else {
                self.open(&[src]);
            }
        } else {
            self.say("The clipboard has no link or file path", true);
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let title = match (&self.loaded, &self.player) {
            (Some(src), Some(p)) if !p.status.title.is_empty() => format!("{} · Matinee", p.status.title),
            (Some(src), _) => format!("{} · Matinee", fmt::name(src)),
            _ => "Matinee".to_string(),
        };
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    pub fn controls_shown(&self) -> bool {
        let Some(p) = &self.player else { return true };
        if self.shot.as_ref().is_some_and(|s| s.hover.is_some()) {
            return true;
        }
        p.status.paused
            || p.status.eof
            || self.over_controls
            || self.dragging.is_some()
            || self.panel.is_some()
            || self.moved_at.elapsed() < Duration::from_secs(2)
    }
}

/// Where frames are saved: the Pictures folder, like Viewfinder's screenshots.
fn screenshot_dir() -> PathBuf {
    dirs::picture_dir().or_else(|| dirs::home_dir().map(|h| h.join("Pictures"))).unwrap_or_else(|| PathBuf::from("."))
}

/// Local time as `2026-11-30T14:05:09`, the names Viewfinder gives screenshots.
fn timestamp() -> String {
    // SAFETY: localtime_r only writes into `tm`.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
            tm.tm_year + 1900,
            tm.tm_mon + 1,
            tm.tm_mday,
            tm.tm_hour,
            tm.tm_min,
            tm.tm_sec
        )
    }
}

fn display(cc: &eframe::CreationContext<'_>) -> Display {
    use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
    match cc.display_handle().map(|h| h.as_raw()) {
        Ok(RawDisplayHandle::Wayland(h)) => Display::Wayland(h.display.as_ptr() as usize),
        Ok(RawDisplayHandle::Xlib(h)) => h.display.map(|d| Display::X11(d.as_ptr() as usize)).unwrap_or(Display::Other),
        _ => Display::Other,
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let t = self.palette(&ctx).theme();
        if self.applied != Some(t) {
            let v = t.visuals();
            ctx.set_visuals_of(egui::Theme::Dark, v.clone());
            ctx.set_visuals_of(egui::Theme::Light, v);
            self.applied = Some(t);
        }
        if !self.fullscreen {
            let title = self.title.clone();
            theme::window::title_bar(ui, &t, &title);
        }
        self.tick(&ctx);
        #[cfg(not(target_os = "macos"))]
        self.mpris(&ctx);
        self.picked();
        self.drops(&ctx);
        self.pasted(&ctx);
        crate::keys::handle(self, &ctx);
        self.update_title(&ctx);
        if ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
            self.moved_at = Instant::now();
        }
        if self.error.is_none()
            && let Some(e) = self.video.failed()
        {
            self.error = Some(e);
        }
        if !self.pending.is_empty() && (self.video.ready() || self.error.is_some()) {
            let sources = std::mem::take(&mut self.pending);
            self.open(&sources);
        }
        views::show(ui, &t, self);
        self.bug.show(&ctx, &t);
        views::overlay::toast(self, &ctx, &t);
        views::overlay::screenshot(self, &ctx);
    }

    /// Screenshots only: holds the pointer over the seek bar.
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let Some(f) = self.shot.as_ref().and_then(|s| s.hover) else { return };
        let r = ctx.content_rect();
        let bar = views::screen::seek_rect(r);
        let pos = egui::pos2(bar.left() + bar.width() * f, bar.center().y);
        raw.events.push(egui::Event::PointerMoved(pos));
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        if self.loaded.is_some() {
            return [0.0, 0.0, 0.0, 1.0];
        }
        self.applied.unwrap_or(Theme::MAIN).base.to_normalized_gamma_f32()
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        self.save_position();
        if self.shot.is_none() {
            self.settings.save();
        }
        self.awake.set(false);
        self.video.destroy(gl);
    }
}
