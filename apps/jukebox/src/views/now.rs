use eframe::egui::ecolor::Hsva;
use eframe::egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, Id, Layout, Mesh, Rect, ScrollArea, Sense, Ui, Vec2, pos2, vec2,
};

use super::{ROW_H, at, connect_hint, cover, hint, menu, segmented, track_row};
use crate::app::{App, PickKind};
use crate::model::{Cmd, Repeat, Source, Track, time};
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, motion};

const QUEUE_W: f32 = 300.0;
const GAP: f32 = 28.0;
/// The title, the seek line, the controls and the volume under the cover.
const UNDER: f32 = 236.0;

/// True when the queue goes beside the cover. A tall window has it below, so that no part stays empty.
pub fn beside(page: Vec2) -> bool {
    page.x > 700.0 && page.x - QUEUE_W - GAP + UNDER > page.y * 0.85
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(track) = app.now.track.clone() else {
        if app.connected {
            hint(ui, t, "Nothing plays", "/ searches, P opens a playlist, D picks a device, ? shows all keys");
        } else {
            connect_hint(ui, t, app, "Connect Spotify to search and to play your playlists");
        }
        return;
    };
    let rect = ui.available_rect_before_wrap();
    if beside(rect.size()) {
        let left = rect.width() - QUEUE_W - GAP;
        let side = left.min(rect.height() - UNDER).max(120.0);
        let w = left.min(side.max(380.0));
        let x = rect.min.x + (left - w) / 2.0;
        let c = Rect::from_min_size(pos2(x + (w - side) / 2.0, rect.min.y), vec2(side, side));
        song_cover(ui, t, app, &track, c);
        let under = Rect::from_min_size(pos2(x, c.max.y + 20.0), vec2(w, UNDER - 20.0));
        controls(ui, t, app, &track, under);
        queue(ui, t, app, Rect::from_min_max(pos2(rect.max.x - QUEUE_W, rect.min.y), rect.max));
    } else if rect.width() > 700.0 {
        let c = Rect::from_min_size(rect.min, vec2(UNDER - 20.0, UNDER - 20.0));
        song_cover(ui, t, app, &track, c);
        controls(ui, t, app, &track, Rect::from_min_max(pos2(c.max.x + GAP, c.min.y), pos2(rect.max.x, c.max.y)));
        queue(ui, t, app, Rect::from_min_max(pos2(rect.min.x, c.max.y + 24.0), rect.max));
    } else {
        let c = Rect::from_min_size(rect.min, vec2(104.0, 104.0));
        song_cover(ui, t, app, &track, c);
        let title = Rect::from_min_max(pos2(c.max.x + 18.0, c.min.y + 14.0), pos2(rect.max.x, c.max.y));
        names(ui, t, app, &track, title);
        let under = Rect::from_min_max(pos2(rect.min.x, c.max.y + 14.0), pos2(rect.max.x, c.max.y + 146.0));
        player(ui, t, app, &track, under);
        queue(ui, t, app, Rect::from_min_max(pos2(rect.min.x, under.max.y + 14.0), rect.max));
    }
}

/// The cover of the song that plays. Spotify asks for a link back to it from each player.
fn song_cover(ui: &mut Ui, t: &Theme, app: &mut App, track: &Track, r: Rect) {
    cover(ui, t, app, &track.art.large, r);
    let link =
        ui.interact(r, ui.scope_id().with("song-cover"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    if link.on_hover_text("Open Spotify").clicked() {
        app.open_song(track);
    }
}

/// The color of the cover behind the page. It fades out to the bottom.
pub fn backdrop(ui: &Ui, t: &Theme, app: &App, r: Rect) {
    let Some(c) = app.now.track.as_ref().and_then(|x| app.covers.color(&x.art.large)) else { return };
    let v = if t.dark { 0.45 } else { 0.85 };
    let c = t.base.lerp_to_gamma(Hsva::new(c.h, c.s.min(0.6), v, 1.0).into(), 0.5);
    let [red, green, blue, _] = c.to_array();
    let ease = |id: &str, v: u8| ui.ctx().animate_value_with_time(Id::unique(("backdrop", id)), v as f32, 0.5) as u8;
    let top = Color32::from_rgb(ease("r", red), ease("g", green), ease("b", blue));
    let mut m = Mesh::default();
    for (at, c) in [(r.left_top(), top), (r.right_top(), top), (r.left_bottom(), t.base), (r.right_bottom(), t.base)] {
        m.colored_vertex(at, c);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(1, 2, 3);
    ui.painter().add(m);
}

fn controls(ui: &mut Ui, t: &Theme, app: &mut App, track: &Track, r: Rect) {
    names(ui, t, app, track, Rect::from_min_size(r.min, vec2(r.width(), 76.0)));
    player(ui, t, app, track, Rect::from_min_max(r.min + vec2(0.0, 88.0), r.max));
}

/// The title, the artists and the album, with the save button on the right.
fn names(ui: &mut Ui, t: &Theme, app: &mut App, track: &Track, r: Rect) {
    let p = ui.painter().clone();
    let w = r.width() - 42.0;
    let name = parts::fit(&p, &track.name, W::Bold, 22.0, w);
    parts::text(&p, r.min, Align2::LEFT_TOP, &name, W::Bold, 22.0, t.text);
    let by = parts::fit(&p, &track.artists, W::SemiBold, 14.0, w);
    let album = parts::fit(&p, &track.album, W::Medium, 12.5, w);
    let cut = name != track.name || by != track.artists || album != track.album;
    let full = format!("{}\n{}\n{}", track.name, track.artists, track.album);
    let all = ui.interact(Rect::from_min_size(r.min, vec2(w, 72.0)), Id::unique("now-names"), Sense::click());
    menu::song(&all, t, app, track);
    if cut {
        all.on_hover_text(&full);
    }
    // A click on the artist or the album opens it.
    let link = |y: f32, h: f32, text: &str, (weight, size, color), tip: &str, there: bool| {
        let area = Rect::from_min_size(r.min + vec2(0.0, y), vec2(parts::text_size(&p, text, weight, size).x, h));
        let resp =
            ui.interact(area, Id::unique(("now-link", tip)), if there { Sense::click() } else { Sense::hover() });
        let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), there && resp.hovered());
        if hover > 0.0 {
            let c = t.text.gamma_multiply(hover);
            parts::text(&p, area.min, Align2::LEFT_TOP, text, weight, size, c);
        } else {
            parts::text(&p, area.min, Align2::LEFT_TOP, text, weight, size, color);
        }
        let resp = if there { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp };
        resp.on_hover_text(if cut { format!("{full}\n\n{tip}") } else { tip.to_string() }).clicked()
    };
    let artist =
        link(32.0, 20.0, &by, (W::SemiBold, 14.0, t.subtle), "Go to the artist  G", !track.artist_uri.is_empty());
    let record =
        link(54.0, 18.0, &album, (W::Medium, 12.5, t.muted), "Go to the album  H", !track.album_uri.is_empty());
    if artist {
        return app.open_artist(track);
    }
    if record {
        return app.open_album(track);
    }
    let b = Rect::from_min_size(pos2(r.max.x - 23.0, r.min.y), vec2(30.0, 30.0));
    at(ui, b, "now-actions", Layout::right_to_left(Align::Center), |ui| {
        let saved = app.saved.contains(&track.uri);
        let (ic, tip) = if saved { (Icon::Saved, "Remove from liked songs  L") } else { (Icon::Save, "Save  L") };
        if parts::icon_button(ui, t, ic, saved.then_some(t.foam)).on_hover_text(tip).clicked() {
            app.toggle_saved(&track.uri);
        }
        let on = app.radio.is_some().then_some(t.foam);
        if parts::icon_button(ui, t, Icon::Alike, on).on_hover_text("Radio: songs like this one  F").clicked() {
            app.play_radio(track);
        }
    });
}

/// The seek line, the transport buttons, the device and the volume.
fn player(ui: &mut Ui, t: &Theme, app: &mut App, track: &Track, r: Rect) {
    let line = Rect::from_min_size(r.min, vec2(r.width(), 14.0));
    let pos = seek_line(ui, t, app, line, "now-seek");
    let p = ui.painter().clone();
    let y = line.max.y + 9.0;
    parts::text(&p, pos2(r.min.x, y), Align2::LEFT_CENTER, &time(pos), W::MonoMedium, 11.5, t.muted);
    parts::text(&p, pos2(r.max.x, y), Align2::RIGHT_CENTER, &time(track.ms), W::MonoMedium, 11.5, t.muted);
    parts::text(&p, pos2(r.center().x, y), Align2::CENTER_CENTER, &app.now.quality, W::Medium, 11.5, t.muted);

    let row = Rect::from_min_size(pos2(r.min.x, y + 14.0), vec2(r.width(), 48.0));
    // The play button sits in the middle: two buttons of 30 on each side with gaps of 8.
    let mid = Rect::from_center_size(row.center(), vec2(48.0 + 4.0 * 38.0, 48.0));
    at(ui, mid, "transport", Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        shuffle_button(ui, t, app);
        transport(ui, t, app, 48.0);
        repeat_button(ui, t, app);
    });

    // The icons line up with the edges of the cover.
    let last = Rect::from_min_max(pos2(r.min.x - 7.0, row.max.y + 8.0), pos2(r.max.x + 6.0, row.max.y + 38.0));
    volume(ui, t, app, Rect::from_min_max(pos2(last.max.x - 150.0, last.min.y), last.max), "now-volume");
    device_button(ui, t, app, Rect::from_min_max(last.min, pos2(last.max.x - 162.0, last.max.y)));
}

/// Previous, play or pause, next.
pub fn transport(ui: &mut Ui, t: &Theme, app: &mut App, size: f32) {
    if parts::icon_button(ui, t, Icon::Prev, None).on_hover_text("Previous  B").clicked() {
        app.send(Cmd::Prev);
    }
    if parts::play_button(ui, t, app.now.playing, size).on_hover_text("Play or pause  Space").clicked() {
        app.toggle_play();
    }
    if parts::icon_button(ui, t, Icon::Next, None).on_hover_text("Next  N").clicked() {
        app.send(Cmd::Next);
    }
}

fn shuffle_button(ui: &mut Ui, t: &Theme, app: &mut App) {
    let on = app.now.shuffle;
    let tip = if on { "Shuffle is on  S" } else { "Shuffle is off  S" };
    if parts::icon_button(ui, t, Icon::Shuffle, on.then_some(t.foam)).on_hover_text(tip).clicked() {
        app.send(Cmd::Shuffle(!on));
    }
}

fn repeat_button(ui: &mut Ui, t: &Theme, app: &mut App) {
    let r = app.now.repeat;
    let ic = if r == Repeat::One { Icon::RepeatOne } else { Icon::Repeat };
    let c = (r != Repeat::Off).then_some(t.foam);
    if parts::icon_button(ui, t, ic, c).on_hover_text(format!("{}  R", r.label())).clicked() {
        app.send(Cmd::Repeat(r.next()));
    }
}

/// The seek line. Returns the position it shows, also in the middle of a drag.
pub fn seek_line(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect, id: &str) -> u64 {
    let len = app.now.track.as_ref().map_or(0, |x| x.ms);
    let value = if len > 0 { app.now.position() as f32 / len as f32 } else { 0.0 };
    let (shown, set) = parts::slider(ui, t, rect, Id::unique(id), value, len > 0);
    if let Some(v) = set {
        app.send(Cmd::Seek((v as f64 * len as f64) as u64));
    }
    (shown as f64 * len as f64) as u64
}

/// The mute button and the volume slider.
pub fn volume(ui: &mut Ui, t: &Theme, app: &mut App, r: Rect, id: &str) {
    let v = app.now.volume;
    let ic = if v == Some(0) { Icon::Muted } else { Icon::Volume };
    let b = Rect::from_min_size(r.min, vec2(30.0, 30.0));
    let tip = v.map_or("This device sets its own volume".to_string(), |v| format!("Volume {v} %. Mute  M"));
    let mute = at(ui, b, (id, "mute"), Layout::left_to_right(Align::Center), |ui| parts::icon_button(ui, t, ic, None));
    if mute.on_hover_text(tip).clicked() {
        app.toggle_mute();
    }
    let line = Rect::from_min_max(pos2(b.max.x + 6.0, r.center().y - 8.0), pos2(r.max.x - 6.0, r.center().y + 8.0));
    let (_, set) = parts::slider(ui, t, line, Id::unique(id), v.unwrap_or(0) as f32 / 100.0, v.is_some());
    if let Some(v) = set {
        app.set_volume((v * 100.0).round() as u8);
    }
}

pub fn device_icon(kind: &str) -> Icon {
    match kind {
        "Smartphone" | "Tablet" => Icon::Phone,
        "TV" | "STB" | "CastVideo" | "GameConsole" => Icon::Tv,
        "Computer" => Icon::Computer,
        _ => Icon::Speaker,
    }
}

/// The device that plays. A click picks another one. It shows only the icon when `r` is small.
pub fn device_button(ui: &mut Ui, t: &Theme, app: &mut App, r: Rect) {
    let d = app.now.device.clone().unwrap_or_default();
    let name = if d.name.is_empty() { "Pick a device" } else { &d.name };
    let p = ui.painter().clone();
    let small = r.width() < 60.0;
    let text = parts::fit(&p, name, W::SemiBold, 12.0, r.width() - 42.0);
    let w = if small { 30.0 } else { parts::text_size(&p, &text, W::SemiBold, 12.0).x + 40.0 };
    // In the bar the button ends next to the volume, on the player it starts under the cover.
    let r = Rect::from_min_size(r.min, vec2(w, 30.0));
    let resp = ui.interact(r, ui.scope_id().with("device"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    p.rect_filled(r, CornerRadius::same(8), t.hl_med.gamma_multiply(hover));
    parts::focus_ring(&p, t, r, 8, &resp);
    let c = t.readable(t.foam, t.surface);
    parts::icon(&p, pos2(r.min.x + 15.0, r.center().y), device_icon(&d.kind), 15.0, c);
    if !small {
        parts::text(&p, pos2(r.min.x + 30.0, r.center().y), Align2::LEFT_CENTER, &text, W::SemiBold, 12.0, t.subtle);
    }
    if resp.on_hover_text(format!("{name}. Pick the device  D")).clicked() {
        app.open_picker(PickKind::Devices);
    }
}

fn queue(ui: &mut Ui, t: &Theme, app: &mut App, r: Rect) {
    ui.painter().rect_filled(r, CornerRadius::same(14), t.surface);
    let head = Rect::from_min_size(r.min + vec2(18.0, 12.0), vec2(r.width() - 36.0, 26.0));
    if app.queue.before.is_empty() {
        app.show_played = false;
        parts::text(ui.painter(), head.left_center(), Align2::LEFT_CENTER, "Up next", W::Bold, 14.0, t.text);
    } else {
        let tabs = head.translate(vec2(-8.0, -1.0));
        let on = app.show_played as usize;
        let layout = Layout::left_to_right(Align::Center);
        let picked = at(ui, tabs, "queue-tabs", layout, |ui| segmented(ui, t, &["Up next", "Played"], on, t.surface));
        if let Some(i) = picked {
            (app.show_played, app.pick) = (i == 1, None);
        }
    }
    let list = Rect::from_min_max(pos2(r.min.x + 10.0, head.max.y + 8.0), r.max - vec2(6.0, 10.0));
    at(ui, list, "queue", Layout::top_down(Align::Min), |ui| {
        if !app.connected {
            return connect_hint(ui, t, app, "Connect Spotify to see the queue");
        }
        let rows = app.tracks().to_vec();
        let from = if app.show_played { Vec::new() } else { app.queue.from.clone() };
        if rows.is_empty() && app.radio.is_none() {
            return hint(ui, t, "The queue is empty", "Q on a song in a list adds it here");
        }
        let reveal = std::mem::take(&mut app.reveal);
        ScrollArea::vertical().id_salt(("queue", app.show_played)).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (i, x) in rows.iter().enumerate() {
                if let Some(f) = from.get(i).filter(|f| i == 0 || **f != from[i - 1]) {
                    heading(ui, t, &why(app, *f));
                }
                if reveal && app.pick == Some(i) {
                    let row = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), ROW_H));
                    ui.scroll_to_rect(row.expand2(vec2(0.0, 30.0)), None);
                }
                track_row(ui, t, app, i, x, true);
            }
            if !app.show_played && !from.contains(&Source::Radio) {
                waiting(ui, t, app);
            }
        });
    });
}

fn heading(ui: &mut Ui, t: &Theme, text: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    let text = parts::fit(ui.painter(), text, W::SemiBold, 11.5, r.width() - 16.0);
    let at = pos2(r.min.x + 8.0, r.center().y);
    parts::text(ui.painter(), at, Align2::LEFT_CENTER, &text, W::SemiBold, 11.5, t.muted);
}

/// Why the next songs are in the queue.
fn why(app: &App, from: Source) -> String {
    let list = app.now.from.as_ref().or_else(|| app.collection(&app.now.context)).map(|c| &c.name);
    match (from, &app.radio, list) {
        (Source::Added, _, _) => "You added".into(),
        (Source::Radio, Some(r), _) => format!("Like {}, picked by Spotify", r.seed.name),
        (Source::Radio, None, _) => "Picked by Spotify".into(),
        (Source::List, _, Some(name)) => format!("From {name}"),
        (Source::List, _, None) => "Next songs".into(),
    }
}

/// How long the songs of a radio may take. After that something is wrong.
const PATIENCE: f32 = 15.0;

fn waiting(ui: &mut Ui, t: &Theme, app: &App) {
    let Some(r) = &app.radio else { return };
    if r.since.elapsed().as_secs_f32() < PATIENCE {
        hint(ui, t, "Spotify picks songs like it\u{2026}", "");
    } else {
        hint(ui, t, "Spotify sent no songs", "Turn on Autoplay in the Spotify app");
    }
}
