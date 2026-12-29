use eframe::egui::{Align, Align2, Layout, Rect, ScrollArea, Sense, Ui, pos2, vec2};

use super::list::{back_button, heading};
use super::{at, connect_hint, cover, hint, home};
use crate::app::App;
use crate::model::{Cmd, Track};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W};

/// An artist: the songs of them that the person has, and their records.
pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, uri: &str) {
    app.home.grid.clear();
    if !app.connected {
        return connect_hint(ui, t, app, "Connect Spotify to see artists");
    }
    let Some(a) = app.artists.get(uri) else { return };
    let (who, albums, singles, error) = (a.who.clone(), a.albums.clone(), a.singles.clone(), a.error.clone());
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 104.0), Sense::hover());
    let art = Rect::from_min_size(r.min, vec2(104.0, 104.0));
    cover(ui, t, app, &who.art.mid, art);
    let x = art.max.x + 20.0;
    heading(ui, t, &who.name, pos2(x, r.min.y + 4.0), r.max.x - x);
    let note = pos2(x, r.min.y + 36.0);
    parts::text(ui.painter(), note, Align2::LEFT_TOP, "Artist", W::Medium, 12.5, t.muted);
    let wide = r.max.x - x > 380.0;
    let b = Rect::from_min_max(pos2(x, r.max.y - 34.0), pos2(r.max.x, r.max.y - 2.0));
    at(ui, b, "head", Layout::left_to_right(Align::Center), |ui| {
        let play = parts::button(ui, t, "Play", Btn::Primary, Some(Icon::Play), None);
        if play.on_hover_text("Plays the songs of this artist that people hear the most").clicked() {
            app.play_all(uri);
        }
        if parts::button(ui, t, "Shuffle", Btn::Secondary, Some(Icon::Shuffle), None).clicked() {
            app.send(Cmd::Shuffle(true));
            app.play_all(uri);
        }
        back_button(ui, t, app, wide);
    });
    ui.add_space(18.0);
    if let Some(e) = error {
        return hint(ui, t, "Cannot load the records", &format!("{e}. Ctrl R tries again"));
    }
    let songs = app.mixes.list.iter().flat_map(|m| &m.songs).map(|s| &s.track);
    let mine: Vec<Track> = songs.filter(|s| s.artist == who.name).cloned().collect();
    ScrollArea::vertical().id_salt(("artist", uri)).auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        home::songs(ui, t, app, "In your mixes", Some(mine), false);
        home::tiles(ui, t, app, "Albums", albums, true, usize::MAX);
        home::tiles(ui, t, app, "Singles and EPs", singles, true, usize::MAX);
    });
    app.reveal = false;
}
