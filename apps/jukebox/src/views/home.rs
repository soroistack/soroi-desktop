use eframe::egui::{
    Align, Align2, CornerRadius, CursorIcon, Layout, Painter, Rect, Response, ScrollArea, Sense, Ui, pos2, vec2,
};

use super::{at, connect_hint, cover, hint, menu, mixes};
use crate::app::{App, PLAY_MAX, Spot};
use crate::fresh;
use crate::mixes::number;
use crate::model::{Collection, LIKED, Track};
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, motion};

/// The smallest tile. The tiles of a row grow to fill it.
pub(super) const TILE: f32 = 150.0;
const SONG_W: f32 = 290.0;
const SONG_H: f32 = 56.0;
/// The space a tile's background takes around its cover.
pub(super) const PAD: f32 = 8.0;

/// What played lately, the person's top songs and artists, and new records.
pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    if !app.connected {
        return connect_hint(ui, t, app, "Connect Spotify to see your music");
    }
    let (recent, h) = (app.recent(), &app.home);
    let (top, artists) = (h.songs.clone(), h.artists.clone());
    let (latest, new, spotify, error) = (h.latest.clone(), h.new.clone(), h.spotify.clone(), h.error.clone());
    let nothing = [&recent, &artists, &latest, &new].iter().all(|s| s.as_ref().is_none_or(|s| s.is_empty()))
        && top.as_ref().is_none_or(|s| s.is_empty());
    if let Some(e) = error.as_ref().filter(|_| nothing) {
        return hint(ui, t, "Cannot load the home page", &format!("{e}. Ctrl R tries again"));
    }
    if nothing && latest.is_some() {
        return hint(ui, t, "Nothing here yet", "Play some music, and it shows up here");
    }
    // After a failure the parts that did not come would wait for good, so they go away.
    let wait = error.is_none();
    app.home.grid.clear();
    ScrollArea::vertical().id_salt("home").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        tiles(ui, t, app, "Recently played", recent, wait, 1);
        let mut mixes = mixes::tiles(app);
        mixes.retain(|c| number(&c.uri).and_then(|i| app.mixes.list.get(i)).is_none_or(|m| !m.loose));
        if !mixes.is_empty() {
            tiles(ui, t, app, "Your mixes", Some(mixes), false, 1);
        }
        songs(ui, t, app, "Your top songs this month", top, wait);
        tiles(ui, t, app, "Latest from your artists", latest, wait, 1);
        tiles(ui, t, app, "Your top artists", artists, wait, 1);
        tiles(ui, t, app, "Playlists by Spotify", spotify, wait, 1);
        tiles(ui, t, app, "New on Spotify", new, wait, 1);
        if let Some(e) = error {
            hint(ui, t, "Some of this page did not load", &format!("{e}. Ctrl R tries again"));
        }
    });
    app.reveal = false;
}

fn heading(ui: &mut Ui, t: &Theme, name: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let at = pos2(r.min.x + PAD, r.min.y + 11.0);
    parts::text(ui.painter(), at, Align2::LEFT_CENTER, name, W::Bold, 16.0, t.text);
}

/// The columns that fit in the width, and the width of one.
pub(super) fn columns(ui: &Ui, min: f32) -> (usize, f32) {
    let w = ui.available_width() - 4.0;
    let n = ((w / min) as usize).max(1);
    (n, w / n as f32)
}

/// Adds a spot to the last row of the grid, paints its background, and says whether it is the selected one.
pub(super) fn place(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect, spot: Spot) -> (Response, bool) {
    let i = app.home.grid.iter().map(Vec::len).sum::<usize>();
    let id = ui.scope_id().with(("spot", i));
    let resp = ui.interact(rect, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let on = app.pick == Some(i);
    if on && app.reveal {
        ui.scroll_to_rect(rect.expand2(vec2(0.0, 40.0)), None);
    }
    let over = ui.rect_contains_pointer(rect);
    let hover = motion::toggle(ui.ctx(), id.with("hover"), over);
    let fill = if on { t.overlay } else { t.surface.gamma_multiply(hover) };
    ui.painter().rect_filled(rect, CornerRadius::same(10), fill);
    parts::focus_ring(ui.painter(), t, rect, 10, &resp);
    if let Some(row) = app.home.grid.last_mut() {
        row.push((rect.center().x, spot));
    }
    (resp, over || on)
}

/// Rows of covers, as many as fit in the width, and at most `rows`.
pub(super) fn tiles(
    ui: &mut Ui,
    t: &Theme,
    app: &mut App,
    name: &str,
    all: Option<Vec<Collection>>,
    wait: bool,
    rows: usize,
) {
    if all.as_ref().map_or(!wait, Vec::is_empty) {
        return;
    }
    heading(ui, t, name);
    let (cols, w) = columns(ui, TILE + 2.0 * PAD);
    let side = w - 2.0 * PAD;
    let row = |ui: &mut Ui| {
        let size = vec2(ui.available_width(), side + 2.0 * PAD + 42.0);
        let area = ui.allocate_exact_size(size, Sense::hover()).0;
        move |i: usize| Rect::from_min_size(area.min + vec2(i as f32 * w, 0.0), vec2(w, area.height()))
    };
    let Some(all) = all else {
        let tile = row(ui);
        for i in 0..cols {
            let c = Rect::from_min_size(tile(i).min + vec2(PAD, PAD), vec2(side, side));
            ui.painter().rect_filled(c, CornerRadius::same(4), t.surface);
        }
        return ui.add_space(18.0);
    };
    for (n, line) in all.chunks(cols).take(rows).enumerate() {
        let tile = row(ui);
        app.home.grid.push(Vec::new());
        for (i, x) in line.iter().enumerate() {
            one(ui, t, app, (name, n, i), x, tile(i));
        }
    }
    ui.add_space(18.0);
}

fn one(ui: &mut Ui, t: &Theme, app: &mut App, salt: (&str, usize, usize), x: &Collection, rect: Rect) {
    let side = rect.width() - 2.0 * PAD;
    let (resp, live) = place(ui, t, app, rect, Spot::Tile(x.clone()));
    let c = Rect::from_min_size(rect.min + vec2(PAD, PAD), vec2(side, side));
    if x.uri == LIKED {
        ui.painter().rect_filled(c, CornerRadius::same(4), Theme::tint(t.foam, 0.16));
        parts::icon(ui.painter(), c.center(), Icon::Saved, side * 0.36, t.foam);
    } else if number(&x.uri).is_some() || x.uri == fresh::KEY {
        mixes::covers(ui, t, app, &x.uri, c);
    } else {
        cover(ui, t, app, &x.art.mid, c);
    }
    let live = live && x.uri != LIKED;
    let room = if live { side - 32.0 } else { side };
    let p = ui.painter().clone();
    let playing = app.now.context == x.uri;
    let cut = lines(&p, t, pos2(c.min.x, c.max.y + 21.0), room, &x.name, &x.by, playing);
    if live {
        let b = Rect::from_center_size(pos2(c.max.x - 13.0, c.max.y + 21.0), vec2(30.0, 30.0));
        let play = at(ui, b, ("play", salt), Layout::left_to_right(Align::Center), |ui| {
            parts::icon_button(ui, t, Icon::Play, Some(t.iris))
        });
        if play.on_hover_text("Play  Shift Enter").clicked() {
            return app.take(Spot::Tile(x.clone()), true);
        }
    }
    let resp = if cut { resp.on_hover_text(format!("{}\n{}", x.name, x.by).trim_end()) } else { resp };
    if resp.clicked() {
        app.take(Spot::Tile(x.clone()), false);
    }
}

/// Songs in columns, at most 3 rows. A click plays from that song on.
pub(super) fn songs(ui: &mut Ui, t: &Theme, app: &mut App, name: &str, all: Option<Vec<Track>>, wait: bool) {
    if all.as_ref().map_or(!wait, Vec::is_empty) {
        return;
    }
    heading(ui, t, name);
    let (cols, w) = columns(ui, SONG_W);
    let rows = if cols == 1 { 5 } else { 3 };
    let count = all.as_ref().map(Vec::len);
    // Full rows only, unless there is just one.
    let have = count.map_or(rows, |n| (n / cols).clamp(1, rows)) * cols;
    let have = count.map_or(have, |n| n.min(have));
    let size = vec2(ui.available_width(), have.div_ceil(cols) as f32 * SONG_H);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.add_space(22.0);
    let all = all.unwrap_or_default();
    for i in 0..have {
        let corner = area.min + vec2((i % cols) as f32 * w, (i / cols) as f32 * SONG_H);
        let rect = Rect::from_min_size(corner, vec2(w - 4.0, SONG_H - 2.0));
        let c = Rect::from_min_size(rect.min + vec2(PAD, 7.0), vec2(40.0, 40.0));
        let Some(x) = all.get(i) else {
            ui.painter().rect_filled(c, CornerRadius::same(4), t.surface);
            continue;
        };
        if i % cols == 0 {
            app.home.grid.push(Vec::new());
        }
        let spot = Spot::Song(x.clone(), all[i..].iter().map(|t| t.uri.clone()).take(PLAY_MAX).collect());
        let (resp, _) = place(ui, t, app, rect, spot.clone());
        cover(ui, t, app, &x.art.small, c);
        let playing = app.now.track.as_ref().is_some_and(|n| n.uri == x.uri);
        let at = pos2(c.max.x + 12.0, rect.center().y);
        let cut = lines(ui.painter(), t, at, rect.max.x - at.x - 12.0, &x.name, &x.artists, playing);
        let resp = if cut { resp.on_hover_text(format!("{}\n{}", x.name, x.artists)) } else { resp };
        menu::song(&resp, t, app, x);
        if resp.clicked() {
            app.take(spot, true);
        }
    }
}

/// A name with a quieter line under it. Returns whether one of them was cut.
pub(super) fn lines(
    p: &Painter,
    t: &Theme,
    at: eframe::egui::Pos2,
    w: f32,
    name: &str,
    by: &str,
    playing: bool,
) -> bool {
    let (n, b) = (parts::fit(p, name, W::SemiBold, 13.0, w), parts::fit(p, by, W::Medium, 12.0, w));
    let c = if playing { t.readable(t.iris, t.overlay) } else { t.text };
    parts::text(p, at - vec2(0.0, 9.0), Align2::LEFT_CENTER, &n, W::SemiBold, 13.0, c);
    parts::text(p, at + vec2(0.0, 9.0), Align2::LEFT_CENTER, &b, W::Medium, 12.0, t.muted);
    n != name || b != by
}
