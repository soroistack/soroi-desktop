//! The playing file: the video, and the controls that show while the pointer moves.

use std::time::Duration;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, Id, Mesh, Pos2, Rect, Sense, Shape, Stroke, Ui, pos2, vec2,
};

use crate::app::{App, Panel};
use crate::fmt;
use crate::player::{Kind, VOLUME_MAX};
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, motion};

const BOTTOM: f32 = 150.0;
const TOP: f32 = 84.0;
const VOL_W: f32 = 84.0;

/// The seek bar's hit area: 14 px tall, above the button row.
pub fn seek_rect(area: Rect) -> Rect {
    Rect::from_min_max(pos2(area.left() + 20.0, area.bottom() - 69.0), pos2(area.right() - 20.0, area.bottom() - 55.0))
}

/// A vertical fade from `top` to `bottom` color over `rect`.
fn fade(p: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut m = Mesh::default();
    m.colored_vertex(rect.left_top(), top);
    m.colored_vertex(rect.right_top(), top);
    m.colored_vertex(rect.left_bottom(), bottom);
    m.colored_vertex(rect.right_bottom(), bottom);
    m.add_triangle(0, 1, 2);
    m.add_triangle(1, 3, 2);
    p.add(Shape::mesh(m));
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, area: Rect, controls: Rect) {
    let ctx = ui.ctx().clone();
    let Some(p) = &app.player else { return };
    // mpv sets up its video output only once the renderer exists, so it is always attached.
    let mpv = p.mpv.clone();
    // An open panel takes its room from the video, so subtitles stay in sight.
    app.video.paint(ui, controls, &mpv);
    let has_video = p.status.video.is_some() || p.tracks(Kind::Video).any(|t| t.selected);
    if !has_video && !p.tracks.is_empty() {
        ui.painter().rect_filled(area, CornerRadius::ZERO, t.base);
        audio_card(ui, t, app, controls);
    }

    let resp = ui.interact(area, Id::unique("video"), Sense::click());
    if resp.clicked()
        && !app.over_controls
        && let Some(p) = &app.player
    {
        p.toggle_pause();
    }
    if resp.double_clicked() && !app.over_controls {
        app.toggle_fullscreen(&ctx);
    }
    if resp.hovered() {
        let dy = ctx.input(|i| i.smooth_scroll_delta.y);
        if dy != 0.0 {
            app.change_volume(if dy > 0.0 { 5.0 } else { -5.0 });
        }
    }

    let shown = app.controls_shown();
    let k = motion::toggle(&ctx, Id::unique("controls"), shown);
    if let Some(p) = &app.player {
        // Lifts the subtitles above the seek bar while the controls show.
        let pos = if shown { 100.0 - 11000.0 / controls.height().max(1.0) } else { 100.0 };
        let pos = pos.clamp(60.0, 100.0).round() as f64;
        if app.sub_pos != pos {
            app.sub_pos = pos;
            let _ = p.mpv.set_f64("sub-pos", pos);
        }
    }
    if !shown {
        // Wakes up again when the controls should fade out.
        ctx.request_repaint_after(Duration::from_millis(200));
        if k == 0.0 && resp.hovered() {
            ctx.set_cursor_icon(CursorIcon::None);
        }
    }
    buffering(ui, app, area);
    app.over_controls = false;
    if k > 0.0 {
        bar(ui, t, app, controls, k);
    }
}

fn buffering(ui: &Ui, app: &App, area: Rect) {
    let Some(p) = &app.player else { return };
    if !p.status.buffering || p.status.paused {
        return;
    }
    let time = ui.input(|i| i.time) as f32;
    let a = time * 5.0;
    let pts: Vec<Pos2> = (0..=24)
        .map(|i| {
            let x = a + i as f32 / 24.0 * 4.2;
            area.center() + vec2(x.cos(), x.sin()) * 22.0
        })
        .collect();
    ui.painter().add(Shape::line(pts, Stroke::new(3.0, Color32::from_white_alpha(200))));
    ui.ctx().request_repaint();
}

/// The title and the big note for files with sound only.
fn audio_card(ui: &Ui, t: &Theme, app: &App, area: Rect) {
    let Some(p) = &app.player else { return };
    let pt = ui.painter();
    let c = area.center() - vec2(0.0, 40.0);
    pt.circle_filled(c, 64.0, t.surface);
    parts::icon(pt, c, Icon::Music, 52.0, t.iris);
    let title = if p.status.title.is_empty() {
        app.loaded.as_deref().map(fmt::name).unwrap_or_default()
    } else {
        p.status.title.clone()
    };
    let title = parts::fit(pt, &title, W::SemiBold, 20.0, area.width() - 80.0);
    parts::text(pt, c + vec2(0.0, 98.0), Align2::CENTER_CENTER, &title, W::SemiBold, 20.0, t.text);
    let artist =
        p.mpv.str("metadata/by-key/artist").or_else(|| p.mpv.str("metadata/by-key/album_artist")).unwrap_or_default();
    if !artist.is_empty() {
        parts::text(pt, c + vec2(0.0, 126.0), Align2::CENTER_CENTER, &artist, W::Medium, 14.0, t.subtle);
    }
}

fn bar(ui: &mut Ui, t: &Theme, app: &mut App, area: Rect, k: f32) {
    let ctx = ui.ctx().clone();
    let pt = ui.painter().clone();
    let shade = |a: f32| Color32::from_black_alpha((a * 255.0 * k) as u8);
    let bottom = Rect::from_min_max(pos2(area.left(), area.bottom() - BOTTOM), area.right_bottom());
    let top = Rect::from_min_max(area.left_top(), pos2(area.right(), area.top() + TOP));
    fade(&pt, bottom, Color32::TRANSPARENT, shade(0.72));
    fade(&pt, top, shade(0.55), Color32::TRANSPARENT);
    let white = Color32::WHITE.gamma_multiply(k);
    let soft = Color32::from_white_alpha(190).gamma_multiply(k);

    if let Some(ptr) = ctx.pointer_hover_pos() {
        let live = Rect::from_min_max(pos2(area.left(), area.bottom() - 96.0), area.right_bottom());
        app.over_controls = live.contains(ptr) || top.contains(ptr);
    }

    let Some(p) = &app.player else { return };
    let s = p.status.clone();
    let title =
        if s.title.is_empty() { app.loaded.as_deref().map(fmt::name).unwrap_or_default() } else { s.title.clone() };
    let title = parts::fit(&pt, &title, W::SemiBold, 15.0, area.width() - 84.0);
    let back = Rect::from_center_size(pos2(area.left() + 32.0, area.top() + 26.0), vec2(32.0, 32.0));
    if parts::round_button(ui, t, Id::unique("back"), back, Icon::Back, false, k).on_hover_text("Back (Esc)").clicked()
    {
        app.close_file(&ctx);
        return;
    }
    parts::text(
        &pt,
        pos2(area.left() + 58.0, area.top() + 26.0),
        Align2::LEFT_CENTER,
        &title,
        W::SemiBold,
        15.0,
        white,
    );
    if app.playlist.items.len() > 1 {
        let n = format!("{} of {}", app.playlist.index + 1, app.playlist.items.len());
        parts::text(&pt, pos2(area.left() + 58.0, area.top() + 46.0), Align2::LEFT_CENTER, &n, W::Medium, 12.0, soft);
    }

    seek(ui, t, app, area, k);

    let Some(p) = &app.player else { return };
    let y = area.bottom() - 28.0;
    let mut x = area.left() + 38.0;
    let play_icon = if s.paused || s.eof { Icon::Play } else { Icon::Pause };
    if parts::round_button(
        ui,
        t,
        Id::unique("play"),
        Rect::from_center_size(pos2(x, y), vec2(40.0, 40.0)),
        play_icon,
        false,
        k,
    )
    .clicked()
    {
        p.toggle_pause();
    }
    x += 34.0;
    let many = app.playlist.items.len() > 1;
    let mut go: Option<bool> = None;
    if many {
        if parts::round_button(
            ui,
            t,
            Id::unique("prev"),
            Rect::from_center_size(pos2(x, y), vec2(32.0, 32.0)),
            Icon::SkipPrev,
            false,
            k,
        )
        .clicked()
        {
            go = Some(false);
        }
        x += 32.0;
        if parts::round_button(
            ui,
            t,
            Id::unique("next"),
            Rect::from_center_size(pos2(x, y), vec2(32.0, 32.0)),
            Icon::SkipNext,
            false,
            k,
        )
        .clicked()
        {
            go = Some(true);
        }
        x += 34.0;
    }
    let level = if s.muted || s.volume <= 0.0 {
        Icon::Muted
    } else if s.volume < 50.0 {
        Icon::Volume(1)
    } else {
        Icon::Volume(2)
    };
    let mute = parts::round_button(
        ui,
        t,
        Id::unique("mute"),
        Rect::from_center_size(pos2(x, y), vec2(32.0, 32.0)),
        level,
        false,
        k,
    )
    .clicked();
    x += 22.0;
    let vol = Rect::from_min_size(pos2(x, y - 8.0), vec2(VOL_W, 16.0));
    let new_volume = volume(ui, t, vol, if s.muted { 0.0 } else { s.volume }, k);
    x += VOL_W + 18.0;
    let time = if s.dur > 0.0 {
        format!("{} / {}", fmt::time(s.pos), fmt::time(s.dur))
    } else if app.loaded.as_deref().is_some_and(fmt::is_url) {
        format!("{} · live", fmt::time(s.pos))
    } else {
        fmt::time(s.pos)
    };
    parts::text(&pt, pos2(x, y), Align2::LEFT_CENTER, &time, W::Medium, 13.0, white);

    let mut rx = area.right() - 36.0;
    let mut right = |ui: &mut Ui, id: &str, ic: Icon, on: bool| {
        let r = parts::round_button(
            ui,
            t,
            Id::unique(id),
            Rect::from_center_size(pos2(rx, y), vec2(34.0, 34.0)),
            ic,
            on,
            k,
        )
        .clicked();
        rx -= 38.0;
        r
    };
    let full = right(ui, "full", if app.fullscreen { Icon::Shrink } else { Icon::Expand }, false);
    let info = right(ui, "info", Icon::Info, app.panel == Some(Panel::Info));
    let list = many && right(ui, "list", Icon::List, app.panel == Some(Panel::Playlist));
    let subs_on = s.sub_visible && p.tracks(Kind::Sub).any(|t| t.selected);
    let tracks = right(ui, "tracks", Icon::Subtitles, app.panel == Some(Panel::Tracks) || subs_on);
    let mut tag_x = rx + 14.0;
    let mut tag = |text: &str, c: Color32| {
        let w = parts::text_size(&pt, text, W::SemiBold, 11.0).x + 14.0;
        let r = Rect::from_min_size(pos2(tag_x - w, y - 10.0), vec2(w, 20.0));
        pt.rect_filled(r, CornerRadius::same(6), Color32::from_white_alpha(36).gamma_multiply(k));
        parts::text(&pt, r.center(), Align2::CENTER_CENTER, text, W::SemiBold, 11.0, c.gamma_multiply(k));
        tag_x -= w + 6.0;
    };
    if (s.speed - 1.0).abs() > 0.001 {
        tag(&fmt::speed(s.speed), Color32::WHITE);
    }
    match s.ab {
        (Some(_), Some(_)) => tag("A-B loop", t.gold),
        (Some(_), None) => tag("A-", t.gold),
        _ => {}
    }
    if s.loop_file {
        tag("Repeat", t.gold);
    }

    if mute {
        app.toggle_mute();
    }
    if let Some(v) = new_volume {
        app.set_volume(v);
    }
    match go {
        Some(true) => app.next(),
        Some(false) => app.prev(),
        None => {}
    }
    if full {
        app.toggle_fullscreen(&ctx);
    }
    if info {
        app.toggle_panel(Panel::Info);
    }
    if list {
        app.toggle_panel(Panel::Playlist);
    }
    if tracks {
        app.toggle_panel(Panel::Tracks);
    }
}

/// The volume slider. Above 100 % the bar turns gold. Returns a new volume while it is used.
fn volume(ui: &mut Ui, t: &Theme, rect: Rect, v: f64, k: f32) -> Option<f64> {
    let resp =
        ui.interact(rect, Id::unique("volume"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let y = rect.center().y;
    let frac = |v: f64| (v / VOLUME_MAX) as f32;
    let x_at = |f: f32| rect.left() + rect.width() * f;
    let line = |from: f32, to: f32, c: Color32| {
        let r = Rect::from_min_max(pos2(x_at(from), y - 2.0), pos2(x_at(to), y + 2.0));
        p.rect_filled(r, CornerRadius::same(2), c);
    };
    line(0.0, 1.0, Color32::from_white_alpha(60).gamma_multiply(k));
    let hundred = frac(100.0);
    let f = frac(v).clamp(0.0, 1.0);
    line(0.0, f.min(hundred), Color32::WHITE.gamma_multiply(k));
    if f > hundred {
        line(hundred, f, t.gold.gamma_multiply(k));
    }
    let hover = motion::toggle(ui.ctx(), Id::unique("volume-hover"), resp.hovered() || resp.dragged());
    p.circle_filled(pos2(x_at(f), y), 4.0 + 2.0 * hover, Color32::WHITE.gamma_multiply(k));
    if (resp.dragged() || resp.clicked())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let f = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64;
        // Snaps to 100 % near it, so full volume is easy to hit.
        let v = (f * VOLUME_MAX).round();
        return Some(if (v - 100.0).abs() < 4.0 { 100.0 } else { v });
    }
    if resp.hovered() {
        let tip = format!("{:.0} %", v);
        parts::text(
            p,
            pos2(x_at(f), y - 16.0),
            Align2::CENTER_CENTER,
            &tip,
            W::SemiBold,
            11.0,
            Color32::WHITE.gamma_multiply(k),
        );
    }
    None
}

fn seek(ui: &mut Ui, t: &Theme, app: &mut App, area: Rect, k: f32) {
    let ctx = ui.ctx().clone();
    let Some(p) = &app.player else { return };
    let s = p.status.clone();
    let bar = seek_rect(area);
    let resp = ui.interact(bar, Id::unique("seek"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
    let dur = s.dur;
    let at = |x: f32| (((x - bar.left()) / bar.width()).clamp(0.0, 1.0) as f64) * dur;
    if dur > 0.0 {
        if resp.dragged()
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let to = at(pos.x);
            if app.dragging.is_none_or(|d| (d - to).abs() > 0.2) {
                p.scrub_to(to);
            }
            app.dragging = Some(to);
        }
        if resp.drag_stopped() {
            if let Some(to) = app.dragging.take() {
                p.seek_to(to);
            }
        } else if resp.clicked()
            && let Some(pos) = resp.interact_pointer_pos()
        {
            p.seek_to(at(pos.x));
        }
    }
    let hot = resp.hovered() || resp.dragged();
    let grow = motion::toggle(&ctx, Id::unique("seek-hot"), hot);
    let y = bar.center().y;
    let h = 2.0 + 1.5 * grow;
    let pt = ui.painter();
    let x_of = |secs: f64| bar.left() + bar.width() * if dur > 0.0 { (secs / dur).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let seg = |from: f32, to: f32, c: Color32| {
        if to > from {
            pt.rect_filled(Rect::from_min_max(pos2(from, y - h), pos2(to, y + h)), CornerRadius::same(2), c);
        }
    };
    seg(bar.left(), bar.right(), Color32::from_white_alpha(56).gamma_multiply(k));
    let pos = app.dragging.unwrap_or(s.pos);
    if s.cached > 0.0 {
        seg(x_of(pos), x_of(pos + s.cached), Color32::from_white_alpha(70).gamma_multiply(k));
    }
    seg(bar.left(), x_of(pos), t.iris.gamma_multiply(k));
    for m in [s.ab.0, s.ab.1].into_iter().flatten() {
        let x = x_of(m);
        pt.rect_filled(
            Rect::from_center_size(pos2(x, y), vec2(2.0, 12.0)),
            CornerRadius::ZERO,
            t.gold.gamma_multiply(k),
        );
    }
    if dur > 0.0 {
        pt.circle_filled(pos2(x_of(pos), y), 2.0 + 4.5 * grow, Color32::WHITE.gamma_multiply(k * (0.4 + 0.6 * grow)));
    }
    let Some(hover) = resp.hover_pos().or(resp.interact_pointer_pos().filter(|_| resp.dragged())) else { return };
    if dur <= 0.0 {
        return;
    }
    let secs = at(hover.x);
    let label = fmt::time(secs);
    let thumb = match (&app.loaded, s.video) {
        (Some(src), Some(size)) => app.thumbs.get(&ctx, src, dur, size, secs),
        _ => None,
    };
    let lw = parts::text_size(pt, &label, W::SemiBold, 12.0).x + 16.0;
    let mut label_rect = Rect::from_center_size(pos2(hover.x, bar.top() - 18.0), vec2(lw, 22.0));
    if let Some(tex) = thumb {
        let size = tex.size_vec2();
        let w = 192.0;
        let h = w * size.y / size.x.max(1.0);
        let cx = hover.x.clamp(area.left() + 12.0 + w / 2.0, area.right() - 12.0 - w / 2.0);
        let img = Rect::from_min_size(pos2(cx - w / 2.0, bar.top() - 14.0 - h - 26.0), vec2(w, h));
        egui::Image::new(&tex)
            .corner_radius(CornerRadius::same(6))
            .tint(Color32::WHITE.gamma_multiply(k))
            .paint_at(ui, img);
        label_rect = Rect::from_center_size(pos2(cx, img.bottom() + 16.0), vec2(lw, 22.0));
    } else {
        let cx = hover.x.clamp(area.left() + 12.0 + lw / 2.0, area.right() - 12.0 - lw / 2.0);
        label_rect = Rect::from_center_size(pos2(cx, label_rect.center().y), label_rect.size());
    }
    let pt = ui.painter();
    pt.rect_filled(label_rect, CornerRadius::same(6), Color32::from_black_alpha(190).gamma_multiply(k));
    parts::text(
        pt,
        label_rect.center(),
        Align2::CENTER_CENTER,
        &label,
        W::SemiBold,
        12.0,
        Color32::WHITE.gamma_multiply(k),
    );
}
