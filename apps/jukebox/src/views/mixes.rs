use eframe::egui::{Align, Layout, Rect, ScrollArea, Sense, Ui, pos2, vec2};

use super::home::{PAD, TILE, columns, lines, place};
use super::{at, connect_hint, cover, hint, title};
use crate::app::{App, Spot};
use crate::fresh;
use crate::mixes::key;
use crate::model::{Collection, songs};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font};

const HOW: &str = "Jukebox puts your liked songs and the songs of your own playlists into mixes that fit together. A song \
    you play to the end gets a higher score. A song you skip, or do not hear for months, gets a lower one, and at a low \
    score it leaves the mix. Nothing changes on Spotify.";
const PRIVACY: &str = "Artists fit together when they share a playlist, yours or a public one, or a radio that you played. \
    Jukebox works that out on this computer, and talks only to Spotify.";

/// All mixes. Before the first sort, what they are and the button that makes them.
pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    app.home.grid.clear();
    if !app.connected {
        return connect_hint(ui, t, app, "Connect Spotify to make mixes of your songs");
    }
    let first = app.mixes.list.is_empty();
    let line = match (&app.sorting, &app.sort_error) {
        (Some(text), _) => format!("{text}\u{2026}"),
        (_, Some(e)) => format!("The sort stopped: {e}"),
        _ if !first && app.fresh.picks.is_empty() && app.looking.is_some() => {
            "Looking for new songs for you\u{2026}".into()
        }
        (_, _) if let Some(e) = app.look_error.as_ref().filter(|_| !first) => {
            format!("The look for new songs stopped: {e}")
        }
        _ if first => "Your liked songs and playlists, sorted by what fits together".into(),
        _ => "New songs you like or put in a playlist go to the right mix by themselves".into(),
    };
    title(ui, t, "Mixes", &line);
    if first {
        return start(ui, t, app);
    }
    let r = Rect::from_min_size(ui.min_rect().min, vec2(ui.available_width() - 4.0, 34.0));
    if app.sorting.is_none() {
        let again = at(ui, r, "again", Layout::right_to_left(Align::Center), |ui| {
            parts::button(ui, t, "Sort new songs", Btn::Secondary, None, Some("Ctrl R"))
        });
        if again.on_hover_text("Finds the mix of new songs, and of the ones that fit no mix yet").clicked() {
            app.sort(false);
        }
    }
    ui.add_space(8.0);
    ScrollArea::vertical().id_salt("mixes").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let (cols, w) = columns(ui, TILE * 1.25);
        let side = w - 2.0 * PAD - 4.0;
        for (n, row) in tiles(app).chunks(cols).enumerate() {
            let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), side + 62.0), Sense::hover());
            app.home.grid.push(Vec::new());
            for (i, x) in row.iter().enumerate() {
                let corner = area.min + vec2(i as f32 * w, 0.0);
                tile(ui, t, app, n * cols + i, x, Rect::from_min_size(corner, vec2(w - 4.0, side + 56.0)));
            }
        }
    });
    app.reveal = false;
}

fn tile(ui: &mut Ui, t: &Theme, app: &mut App, i: usize, x: &Collection, rect: Rect) {
    let (resp, live) = place(ui, t, app, rect, Spot::Tile(x.clone()));
    let side = rect.width() - 2.0 * PAD;
    let c = Rect::from_min_size(rect.min + vec2(PAD, PAD), vec2(side, side));
    covers(ui, t, app, &x.uri, c);
    let room = if live { side - 32.0 } else { side };
    let cut = lines(ui.painter(), t, pos2(c.min.x, c.max.y + 21.0), room, &x.name, &x.by, false);
    if live {
        let b = Rect::from_center_size(pos2(c.max.x - 13.0, c.max.y + 21.0), vec2(30.0, 30.0));
        let play = at(ui, b, ("play", i), Layout::left_to_right(Align::Center), |ui| {
            parts::icon_button(ui, t, Icon::Play, Some(t.iris))
        });
        if play.on_hover_text("Play  Shift Enter").clicked() {
            return app.take(Spot::Tile(x.clone()), true);
        }
    }
    let resp = if cut { resp.on_hover_text(format!("{}\n{}", x.name, x.by)) } else { resp };
    if resp.clicked() {
        app.take(Spot::Tile(x.clone()), false);
    }
}

fn start(ui: &mut Ui, t: &Theme, app: &mut App) {
    if app.sorting.is_some() {
        return hint(ui, t, "Sorting your songs", "The first time reads all your playlists");
    }
    ui.add_space(14.0);
    ui.scope(|ui| {
        ui.set_max_width(520.0);
        ui.spacing_mut().item_spacing.y = 12.0;
        for (s, c) in [(HOW, t.text), (PRIVACY, t.muted)] {
            ui.label(eframe::egui::RichText::new(s).font(font(W::Medium, 13.0)).color(c).line_height(Some(20.0)));
        }
        ui.add_space(6.0);
        if parts::button(ui, t, "Sort my songs", Btn::Primary, Some(Icon::Bars), None).clicked() {
            app.sort(true);
        }
    });
}

/// The new songs and the mixes as things to open or play.
pub fn tiles(app: &App) -> Vec<Collection> {
    let one = |(i, m): (usize, &crate::mixes::Mix)| {
        let resting = match m.resting() {
            0 => String::new(),
            n => format!(" \u{b7} {n} resting"),
        };
        let by = format!("{}{resting}", songs(m.songs.len()));
        Collection { uri: key(i), name: m.name.clone(), by, count: m.songs.len(), ..Default::default() }
    };
    let n = app.fresh.picks.len();
    let new = (n > 0).then(|| Collection {
        uri: fresh::KEY.into(),
        name: fresh::NAME.into(),
        by: songs(n),
        count: n,
        ..Default::default()
    });
    new.into_iter().chain(app.mixes.list.iter().enumerate().map(one)).collect()
}

/// The covers of 4 different records of a mix, or one when it has fewer.
pub fn covers(ui: &mut Ui, t: &Theme, app: &mut App, key: &str, r: Rect) {
    let mut art: Vec<crate::model::Art> = Vec::new();
    for s in app.lists.get(key).iter().flat_map(|l| &l.tracks) {
        if art.len() < 4 && !art.contains(&s.art) {
            art.push(s.art.clone());
        }
    }
    if art.len() < 4 {
        return cover(ui, t, app, &art.first().map_or(String::new(), |a| a.mid.clone()), r);
    }
    let side = (r.width() - 4.0) / 2.0;
    for (n, a) in art.iter().enumerate() {
        let corner = r.min + vec2((n % 2) as f32 * (side + 4.0), (n / 2) as f32 * (side + 4.0));
        cover(ui, t, app, &a.mid, Rect::from_min_size(corner, vec2(side, side)));
    }
}
