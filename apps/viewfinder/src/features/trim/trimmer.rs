use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, ColorImage, CornerRadius, CursorIcon, Key, Pos2, Rect, Sense, Stroke,
    StrokeKind, TextureHandle, TextureOptions, Ui, UiBuilder, ViewportCommand, pos2, vec2,
};

use super::export::{self, Crop, Job};
use super::media::{self, Cmd, Info, Player};
use crate::cli::Options;
use crate::platform::{clipboard, notify, paths};
use crate::shell::{Look, Shot};
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, layout};

const BAR_H: f32 = 56.0;
const TIMELINE_H: f32 = 112.0;
const FOOT_H: f32 = 30.0;
const THUMBS: u32 = 14;
/// The shortest clip the handles allow, in seconds.
const MIN_LEN: f64 = 0.2;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    In,
    Out,
    Head,
    Crop(Pos2),
}

struct Exporting {
    progress: Arc<Mutex<f32>>,
    result: Arc<Mutex<Option<Result<PathBuf, String>>>>,
}

pub struct Trimmer {
    look: Look,
    shot: Option<Shot>,
    path: PathBuf,
    fresh: bool,
    info: Info,
    player: Player,
    frame: Option<TextureHandle>,
    frame_t: f64,
    thumbs: Arc<Mutex<Vec<ColorImage>>>,
    thumb_tex: Vec<TextureHandle>,
    head: f64,
    from: f64,
    to: f64,
    crop: Option<Rect>,
    cropping: bool,
    drag: Option<Drag>,
    exporting: Option<Exporting>,
    error: Option<(String, Instant)>,
}

pub fn fmt_time(t: f64) -> String {
    let t = t.max(0.0);
    let tenths = (t * 10.0).round() as u64;
    format!("{}:{:02}.{}", tenths / 600, (tenths / 10) % 60, tenths % 10)
}

impl Trimmer {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        path: PathBuf,
        info: Info,
        opts: &Options,
    ) -> Trimmer {
        crate::theme::install(&cc.egui_ctx);
        let ctx = cc.egui_ctx.clone();
        let player = Player::start(
            path.clone(),
            info,
            media::preview_size(&info, 1600),
            ctx.clone(),
        );
        let _ = player.tx.send(Cmd::Seek(0.0));
        let thumbs = media::filmstrip(path.clone(), info, THUMBS, 96, ctx);
        let mut t = Trimmer {
            look: Look::new(opts.theme),
            shot: Shot::new(opts.screenshot.clone()),
            path,
            fresh: opts.fresh,
            info,
            player,
            frame: None,
            frame_t: 0.0,
            thumbs,
            thumb_tex: Vec::new(),
            head: 0.0,
            from: 0.0,
            to: info.duration,
            crop: None,
            cropping: false,
            drag: None,
            exporting: None,
            error: None,
        };
        if opts.sample {
            t.from = info.duration * 0.18;
            t.to = info.duration * 0.8;
            t.head = info.duration * 0.42;
            t.crop = Some(Rect::from_min_max(
                pos2(info.w as f32 * 0.1, info.h as f32 * 0.12),
                pos2(info.w as f32 * 0.78, info.h as f32 * 0.9),
            ));
            let _ = t.player.tx.send(Cmd::Seek(t.head));
        }
        t
    }

    fn playing(&self) -> bool {
        self.player.playing.load(Ordering::SeqCst)
    }

    fn seek(&mut self, t: f64) {
        self.head = t.clamp(0.0, self.info.duration);
        let _ = self.player.tx.send(Cmd::Seek(self.head));
    }

    fn toggle_play(&mut self) {
        if self.playing() {
            let _ = self.player.tx.send(Cmd::Pause);
            return;
        }
        // From the start of the kept part when the play head is outside it or at its end.
        let start = if self.head < self.from || self.head >= self.to - 1.0 / self.info.fps {
            self.from
        } else {
            self.head
        };
        let _ = self.player.tx.send(Cmd::Play {
            from: start,
            until: self.to,
        });
    }

    fn step(&mut self, by: f64) {
        let _ = self.player.tx.send(Cmd::Pause);
        self.seek(self.head + by);
    }

    /// The crop as the export cuts it, see `Crop::playable`.
    fn pixels(&self, r: Rect) -> Crop {
        Crop {
            x: r.left().max(0.0) as u32,
            y: r.top().max(0.0) as u32,
            w: r.width() as u32,
            h: r.height() as u32,
        }
        .playable(self.info.w, self.info.h)
    }

    fn changed(&self) -> bool {
        self.from > 0.05 || self.to < self.info.duration - 0.05 || self.crop.is_some()
    }

    fn save(&mut self) {
        if self.exporting.is_some() {
            return;
        }
        let _ = self.player.tx.send(Cmd::Pause);
        if !self.changed() {
            let _ = clipboard::copy_file(&self.path);
            notify::send("Video copied", &paths::tilde(&self.path));
            self.exporting = Some(Exporting {
                progress: Arc::new(Mutex::new(1.0)),
                result: Arc::new(Mutex::new(Some(Ok(self.path.clone())))),
            });
            return;
        }
        // A new recording is replaced. A file the user opened keeps its original.
        let dst = if self.fresh {
            self.path.clone()
        } else {
            paths::edited_copy(&self.path, "mp4")
        };
        let crop = self.crop.map(|r| self.pixels(r));
        let job = Job {
            src: self.path.clone(),
            dst,
            from: self.from,
            to: self.to,
            crop,
        };
        let progress = Arc::new(Mutex::new(0.0));
        let result: Arc<Mutex<Option<Result<PathBuf, String>>>> = Arc::default();
        let (p, r) = (progress.clone(), result.clone());
        std::thread::spawn(move || {
            let out = export::run(&job, p);
            if let Ok(saved) = &out {
                let _ = clipboard::copy_file(saved);
                notify::send(
                    "Video saved",
                    &format!("{}\nCopied to clipboard.", paths::tilde(saved)),
                );
            }
            if let Ok(mut slot) = r.lock() {
                *slot = Some(out);
            }
        });
        self.exporting = Some(Exporting { progress, result });
    }

    fn poll_export(&mut self, ctx: &egui::Context) {
        let Some(ex) = &self.exporting else { return };
        ctx.request_repaint_after(Duration::from_millis(100));
        let done = ex.result.lock().ok().and_then(|mut r| r.take());
        match done {
            Some(Ok(_)) => ctx.send_viewport_cmd(ViewportCommand::Close),
            Some(Err(e)) => {
                self.error = Some((e, Instant::now()));
                self.exporting = None;
            }
            None => {}
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if self.exporting.is_some() {
            return;
        }
        let shift = ctx.input(|i| i.modifiers.shift);
        let pressed = |k: Key| ctx.input(|i| i.key_pressed(k));
        let frame = 1.0 / self.info.fps;
        if pressed(Key::Space) {
            self.toggle_play();
        } else if pressed(Key::ArrowLeft) {
            self.step(if shift { -1.0 } else { -frame });
        } else if pressed(Key::ArrowRight) {
            self.step(if shift { 1.0 } else { frame });
        } else if pressed(Key::I) {
            self.from = self.head.min(self.to - MIN_LEN).max(0.0);
        } else if pressed(Key::O) {
            self.to = (self.head + frame)
                .max(self.from + MIN_LEN)
                .min(self.info.duration);
        } else if pressed(Key::Home) {
            self.seek(self.from);
        } else if pressed(Key::End) {
            self.seek(self.to - frame);
        } else if pressed(Key::C) {
            self.cropping = !self.cropping;
        } else if self.cropping && (pressed(Key::Backspace) || pressed(Key::Delete)) {
            self.crop = None;
        } else if pressed(Key::Enter) {
            if self.cropping {
                self.cropping = false;
            } else {
                self.save();
            }
        } else if pressed(Key::Escape) {
            if self.cropping {
                self.cropping = false;
            } else {
                let _ = self.player.tx.send(Cmd::Pause);
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    fn take_frame(&mut self, ctx: &egui::Context) {
        let latest = self.player.latest.lock().ok().and_then(|mut l| l.take());
        if let Some((t, img)) = latest {
            self.frame_t = t;
            if self.playing() {
                self.head = t;
            }
            match &mut self.frame {
                Some(tex) => tex.set(img, TextureOptions::LINEAR),
                None => self.frame = Some(ctx.load_texture("frame", img, TextureOptions::LINEAR)),
            }
        }
        if let Ok(v) = self.thumbs.lock() {
            for (i, img) in v.iter().enumerate().skip(self.thumb_tex.len()) {
                self.thumb_tex.push(ctx.load_texture(
                    format!("thumb-{i}"),
                    img.clone(),
                    TextureOptions::LINEAR,
                ));
            }
        }
    }

    /// Where the video sits on screen, and how many screen points one video pixel takes.
    fn frame_rect(&self, area: Rect) -> (Rect, f32) {
        let room = area.shrink(20.0);
        let (w, h) = (self.info.w as f32, self.info.h as f32);
        let k = (room.width() / w).min(room.height() / h);
        (Rect::from_center_size(room.center(), vec2(w * k, h * k)), k)
    }

    fn preview(&mut self, ui: &mut Ui, t: &Theme, area: Rect) {
        let (fr, k) = self.frame_rect(area);
        let to_video = |p: Pos2| {
            pos2(
                ((p.x - fr.left()) / k).clamp(0.0, self.info.w as f32),
                ((p.y - fr.top()) / k).clamp(0.0, self.info.h as f32),
            )
        };
        let to_screen = |r: Rect| {
            Rect::from_min_max(fr.min + r.min.to_vec2() * k, fr.min + r.max.to_vec2() * k)
        };
        let resp = ui.interact(
            area,
            egui::Id::unique("trim-preview"),
            Sense::click_and_drag(),
        );
        if self.cropping {
            if resp.drag_started()
                && let Some(o) = ui.input(|i| i.pointer.press_origin())
            {
                self.drag = Some(Drag::Crop(to_video(o)));
            }
            if let (Some(Drag::Crop(o)), Some(p)) = (self.drag, ui.ctx().pointer_latest_pos())
                && resp.dragged()
            {
                self.crop = Some(Rect::from_two_pos(o, to_video(p)));
            }
            if resp.drag_stopped() {
                self.drag = None;
                if self
                    .crop
                    .is_some_and(|c| c.width() < 16.0 || c.height() < 16.0)
                {
                    self.crop = None;
                }
            }
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            }
        } else if resp.clicked() {
            self.toggle_play();
        }

        let p = ui.painter().with_clip_rect(area);
        p.rect_filled(fr.expand(1.0), CornerRadius::same(3), t.hl_med);
        match &self.frame {
            Some(tex) => {
                p.image(
                    tex.id(),
                    fr,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            None => {
                p.rect_filled(fr, CornerRadius::ZERO, t.surface);
                parts::text(
                    &p,
                    fr.center(),
                    Align2::CENTER_CENTER,
                    "Loading",
                    W::Medium,
                    13.0,
                    t.muted,
                );
            }
        }
        if let Some(c) = self.crop.map(to_screen) {
            let dim = Color32::from_black_alpha(if self.cropping { 150 } else { 110 });
            for r in [
                Rect::from_min_max(fr.min, pos2(fr.right(), c.top())),
                Rect::from_min_max(pos2(fr.left(), c.bottom()), fr.max),
                Rect::from_min_max(pos2(fr.left(), c.top()), pos2(c.left(), c.bottom())),
                Rect::from_min_max(pos2(c.right(), c.top()), pos2(fr.right(), c.bottom())),
            ] {
                if r.is_positive() {
                    p.rect_filled(r, CornerRadius::ZERO, dim);
                }
            }
            let stroke = if self.cropping {
                Color32::WHITE
            } else {
                Color32::from_white_alpha(140)
            };
            p.rect_stroke(
                c,
                CornerRadius::ZERO,
                Stroke::new(1.5, stroke),
                StrokeKind::Inside,
            );
            let px = self.crop.map(|r| self.pixels(r));
            let label = px.map_or(String::new(), |c| format!("{} × {}", c.w, c.h));
            let size = parts::text_size(&p, &label, W::MonoMedium, 11.5) + vec2(14.0, 8.0);
            let chip = Rect::from_min_size(c.min + vec2(8.0, 8.0), size);
            p.rect_filled(chip, CornerRadius::same(6), t.surface.gamma_multiply(0.92));
            parts::text(
                &p,
                chip.center(),
                Align2::CENTER_CENTER,
                &label,
                W::MonoMedium,
                11.5,
                t.text,
            );
        } else if self.cropping {
            p.rect_stroke(
                fr,
                CornerRadius::ZERO,
                Stroke::new(1.5, t.iris),
                StrokeKind::Inside,
            );
        }
        if !self.playing() && !self.cropping && self.frame.is_some() && resp.hovered() {
            let c = fr.center();
            p.circle_filled(c, 30.0, Color32::from_black_alpha(120));
            parts::icon(&p, c + vec2(2.0, 0.0), Icon::Play, 22.0, Color32::WHITE);
        }
    }

    fn timeline(&mut self, ui: &mut Ui, t: &Theme, area: Rect) {
        let track = Rect::from_min_max(
            pos2(area.left() + 24.0, area.top() + 26.0),
            pos2(area.right() - 24.0, area.top() + 82.0),
        );
        let dur = self.info.duration.max(0.001);
        let x_of = |s: f64| track.left() + (s / dur) as f32 * track.width();
        let t_of = |x: f32| (((x - track.left()) / track.width()) as f64 * dur).clamp(0.0, dur);
        let frame = 1.0 / self.info.fps;

        let hit = track.expand2(vec2(14.0, 14.0));
        let resp = ui.interact(hit, egui::Id::unique("trim-track"), Sense::click_and_drag());
        let pointer = ui.ctx().pointer_latest_pos();
        let near = |x: f32, p: Pos2| (p.x - x).abs() <= 10.0;
        let grab = |p: Pos2, from: f64, to: f64| {
            if near(x_of(to), p) {
                Drag::Out
            } else if near(x_of(from), p) {
                Drag::In
            } else {
                Drag::Head
            }
        };
        if (resp.drag_started() || resp.clicked())
            // A click has no press origin any more in the frame of the release.
            && let Some(o) = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos())
        {
            let _ = self.player.tx.send(Cmd::Pause);
            self.drag = Some(grab(o, self.from, self.to));
            if self.drag == Some(Drag::Head) {
                self.seek(t_of(o.x));
            }
        }
        if let (Some(p), true) = (pointer, resp.dragged()) {
            let s = t_of(p.x);
            match self.drag {
                Some(Drag::In) => {
                    self.from = s.min(self.to - MIN_LEN).max(0.0);
                    self.seek(self.from);
                }
                Some(Drag::Out) => {
                    self.to = s.max(self.from + MIN_LEN).min(dur);
                    self.seek(self.to - frame);
                }
                Some(Drag::Head) => self.seek(s),
                _ => {}
            }
        }
        if resp.drag_stopped() || resp.clicked() {
            self.drag = None;
        }
        let cursor = match (self.drag, pointer) {
            (Some(Drag::In | Drag::Out), _) => Some(CursorIcon::ResizeHorizontal),
            (None, Some(p)) if resp.hovered() => {
                Some(if matches!(grab(p, self.from, self.to), Drag::Head) {
                    CursorIcon::PointingHand
                } else {
                    CursorIcon::ResizeHorizontal
                })
            }
            _ => None,
        };
        if let Some(c) = cursor {
            ui.ctx().set_cursor_icon(c);
        }

        let p = ui.painter();
        p.rect_filled(area, CornerRadius::ZERO, t.surface);
        p.hline(area.x_range(), area.top() + 0.5, Stroke::new(1.0, t.hl_med));
        // The filmstrip: thumbnails side by side, cut to the track.
        p.rect_filled(track, CornerRadius::same(8), t.overlay);
        let strip = p.with_clip_rect(track);
        let tw = track.width() / THUMBS as f32;
        for (i, tex) in self.thumb_tex.iter().enumerate() {
            let r = Rect::from_min_size(
                pos2(track.left() + tw * i as f32, track.top()),
                vec2(tw + 0.5, track.height()),
            );
            let size = tex.size_vec2();
            // Fill the cell, cutting the thumbnail's sides like `object-fit: cover`.
            let cover = (r.width() / size.x).max(r.height() / size.y);
            let uv_w = (r.width() / cover / size.x).min(1.0);
            let uv_h = (r.height() / cover / size.y).min(1.0);
            let uv = Rect::from_center_size(pos2(0.5, 0.5), vec2(uv_w, uv_h));
            strip.image(tex.id(), r, uv, Color32::WHITE);
        }
        let (xi, xo) = (x_of(self.from), x_of(self.to));
        let dim = Color32::from_black_alpha(170);
        strip.rect_filled(
            Rect::from_min_max(track.min, pos2(xi, track.bottom())),
            CornerRadius::ZERO,
            dim,
        );
        strip.rect_filled(
            Rect::from_min_max(pos2(xo, track.top()), track.max),
            CornerRadius::ZERO,
            dim,
        );
        let keep = Rect::from_min_max(pos2(xi, track.top()), pos2(xo, track.bottom()));
        p.rect_stroke(
            keep,
            CornerRadius::same(6),
            Stroke::new(2.5, t.gold),
            StrokeKind::Outside,
        );
        for x in [xi, xo] {
            let handle = Rect::from_center_size(
                pos2(x, track.center().y),
                vec2(12.0, track.height() + 10.0),
            );
            p.rect_filled(handle, CornerRadius::same(4), t.gold);
            for dy in [-6.0, 0.0, 6.0] {
                p.hline(
                    handle.x_range().shrink(3.5),
                    handle.center().y + dy,
                    Stroke::new(1.2, t.base.gamma_multiply(0.7)),
                );
            }
        }
        let hx = x_of(self.head);
        // White with a dark edge, so it shows on light themes and on bright frames.
        p.vline(
            hx,
            track.y_range().expand(6.0),
            Stroke::new(4.0, Color32::from_black_alpha(110)),
        );
        p.vline(
            hx,
            track.y_range().expand(6.0),
            Stroke::new(2.0, Color32::WHITE),
        );
        p.circle_filled(
            pos2(hx, track.top() - 8.0),
            6.0,
            Color32::from_black_alpha(110),
        );
        p.circle_filled(pos2(hx, track.top() - 8.0), 5.0, Color32::WHITE);

        let y = track.bottom() + 16.0;
        let small = |s: &str, x: f32, a: Align2, c: Color32| {
            parts::text(p, pos2(x, y), a, s, W::MonoMedium, 11.5, c)
        };
        // Under a short kept part its two times go outside of it. They hide the times of the whole video.
        let (a, b) = if xo - xi < 100.0 {
            let from = small(&fmt_time(self.from), xi, Align2::RIGHT_CENTER, t.gold);
            let to = small(&fmt_time(self.to), xo, Align2::LEFT_CENTER, t.gold);
            (from.left(), to.right())
        } else {
            small(&fmt_time(self.from), xi, Align2::LEFT_CENTER, t.gold);
            small(&fmt_time(self.to), xo, Align2::RIGHT_CENTER, t.gold);
            (xi, xo)
        };
        if a - track.left() > 50.0 {
            small(&fmt_time(0.0), track.left(), Align2::LEFT_CENTER, t.muted);
        }
        if track.right() - b > 50.0 {
            small(&fmt_time(dur), track.right(), Align2::RIGHT_CENTER, t.muted);
        }
        parts::text(
            p,
            pos2(hx, track.top() - 18.0),
            Align2::CENTER_CENTER,
            &fmt_time(self.head),
            W::MonoMedium,
            11.5,
            t.text,
        );
    }

    fn bar(&mut self, ui: &mut Ui, t: &Theme, bar: Rect) {
        ui.painter().rect_filled(bar, CornerRadius::ZERO, t.surface);
        ui.painter().hline(
            bar.x_range(),
            bar.bottom() - 0.5,
            Stroke::new(1.0, t.hl_med),
        );
        let inner = bar.shrink2(vec2(12.0, 11.0));
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(inner)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 0.0);
                let playing = self.playing();
                let ic = if playing { Icon::Pause } else { Icon::Play };
                if parts::tool(
                    ui,
                    t,
                    ic,
                    false,
                    if playing {
                        "Pause (Space)"
                    } else {
                        "Play the kept part (Space)"
                    },
                )
                .clicked()
                {
                    self.toggle_play();
                }
                ui.add_space(6.0);
                let (r, _) = ui.allocate_exact_size(vec2(150.0, 34.0), Sense::hover());
                let time = format!("{} / {}", fmt_time(self.head), fmt_time(self.info.duration));
                parts::text(
                    ui.painter(),
                    r.left_center(),
                    Align2::LEFT_CENTER,
                    &time,
                    W::MonoMedium,
                    13.0,
                    t.text,
                );
                parts::divider(ui, t);
                if parts::tool(ui, t, Icon::Crop, self.cropping, "Crop the picture (C)").clicked() {
                    self.cropping = !self.cropping;
                }
                let left = ui.cursor().left() + 8.0;
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = match &self.exporting {
                        Some(ex) => format!(
                            "Saving {:.0} %",
                            ex.progress.lock().map(|p| *p * 100.0).unwrap_or(0.0)
                        ),
                        None if self.changed() => "Save".into(),
                        None => "Copy".into(),
                    };
                    let key = if self.exporting.is_some() {
                        ""
                    } else {
                        "Enter"
                    };
                    if parts::action(ui, t, Icon::Check, &label, key, true).clicked() {
                        self.save();
                    }
                    // The timeline shows these times too, so a narrow window can leave them out.
                    let len = self.to - self.from;
                    let room = ui.cursor().right() - left;
                    let p = ui.painter();
                    let keeps = [
                        format!("Keeps {len:.1} s of {:.1} s", self.info.duration),
                        format!("Keeps {len:.1} s"),
                    ];
                    if let Some(s) = keeps
                        .iter()
                        .find(|s| parts::text_size(p, s, W::Medium, 13.0).x <= room)
                    {
                        let at = pos2(left, inner.center().y);
                        parts::text(p, at, Align2::LEFT_CENTER, s, W::Medium, 13.0, t.subtle);
                    }
                });
            },
        );
    }

    fn footer(&self, ui: &Ui, t: &Theme, foot: Rect) {
        let p = ui.painter();
        p.rect_filled(foot, CornerRadius::ZERO, t.surface);
        p.hline(foot.x_range(), foot.top() + 0.5, Stroke::new(1.0, t.hl_med));
        let y = foot.center().y;
        let name = self
            .path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let narrow = foot.width() < 860.0;
        let err = self
            .error
            .as_ref()
            .filter(|(_, at)| at.elapsed() < Duration::from_secs(8))
            .map(|(e, _)| e.as_str());
        let (hint, c) = match err {
            Some(e) => (e, t.love),
            None if self.cropping && narrow => {
                ("Drag to crop. Delete clears, Enter finishes.", t.muted)
            }
            None if self.cropping => (
                "Drag on the video to crop it. Delete clears the crop, Enter or C finishes.",
                t.muted,
            ),
            None if narrow => ("Drag the yellow handles to cut.", t.muted),
            None => (
                "Drag the yellow handles to cut. I and O set them at the play head. Arrows step one frame.",
                t.muted,
            ),
        };
        let hint = layout::cut(p, hint, W::Medium, 12.0, c, foot.width() - 32.0);
        let at = Align2::RIGHT_CENTER.anchor_size(pos2(foot.right() - 16.0, y), hint.size());
        p.galley(at.min, hint, c);
        let room = at.left() - foot.left() - 32.0;
        if room > 60.0 {
            let name = layout::cut(p, &name, W::MonoMedium, 11.5, t.subtle, room);
            let left = pos2(foot.left() + 16.0, y);
            p.galley(
                Align2::LEFT_CENTER.anchor_size(left, name.size()).min,
                name,
                t.subtle,
            );
        }
    }
}

impl eframe::App for Trimmer {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let t = self.look.apply(&ctx);
        crate::theme::window::title_bar(ui, &t, "Viewfinder");
        self.take_frame(&ctx);
        self.poll_export(&ctx);
        self.keys(&ctx);

        let all = ui.available_rect_before_wrap();
        ui.painter().rect_filled(all, CornerRadius::ZERO, t.base);
        let bar = Rect::from_min_max(all.min, pos2(all.right(), all.top() + BAR_H));
        let foot = Rect::from_min_max(pos2(all.left(), all.bottom() - FOOT_H), all.max);
        let timeline = Rect::from_min_max(
            pos2(all.left(), foot.top() - TIMELINE_H),
            pos2(all.right(), foot.top()),
        );
        let preview = Rect::from_min_max(
            pos2(all.left(), bar.bottom()),
            pos2(all.right(), timeline.top()),
        );
        self.preview(ui, &t, preview);
        self.timeline(ui, &t, timeline);
        self.bar(ui, &t, bar);
        self.footer(ui, &t, foot);
        if let Some(shot) = &mut self.shot {
            let ready = self.frame.is_some()
                && self.thumb_tex.len() as u32 >= THUMBS
                && (self.frame_t - self.head).abs() < 0.1;
            shot.tick(&ctx, ready);
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.look.clear()
    }
}

#[cfg(test)]
mod tests {
    use super::fmt_time;

    #[test]
    fn times_read_as_minutes_seconds_tenths() {
        assert_eq!(fmt_time(0.0), "0:00.0");
        assert_eq!(fmt_time(9.96), "0:10.0");
        assert_eq!(fmt_time(83.24), "1:23.2");
    }
}
