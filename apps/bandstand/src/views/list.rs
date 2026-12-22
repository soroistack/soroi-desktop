use eframe::egui::{Align, Align2, CornerRadius, Layout, Rect, Sense, Ui, pos2, vec2};

use super::{ROW_H, at, connect_hint, cover, hint, scroll_rows, track_row};
use crate::app::App;
use crate::model::{Cmd, LIKED, songs};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W};

/// The liked songs, a playlist or an album.
pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, key: &str) {
    if !app.connected {
        return connect_hint(ui, t, app, "Connect Spotify to see your songs");
    }
    head(ui, t, app, key);
    ui.add_space(14.0);
    let Some(l) = app.lists.get(key) else { return };
    let (have, loading, error) = (l.tracks.len(), l.loading, l.error.clone());
    if have == 0 {
        return match error {
            Some(e) => hint(ui, t, "Cannot load the songs", &format!("{e}. Ctrl R tries again")),
            None if loading => hint(ui, t, "Loading\u{2026}", ""),
            None => hint(ui, t, "No songs here", ""),
        };
    }
    // The rows after the loaded ones are empty until their page arrives.
    let last = scroll_rows(ui, app, key, ROW_H, have, |ui, app, i| {
        if let Some(x) = app.tracks().get(i).cloned() {
            track_row(ui, t, app, i, &x, false);
        }
    });
    app.load_more(key, last);
}

fn head(ui: &mut Ui, t: &Theme, app: &mut App, key: &str) {
    let total = app.lists.get(key).map_or(0, |l| l.total);
    let c = app.collection(key).cloned().unwrap_or_default();
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 104.0), Sense::hover());
    let art = Rect::from_min_size(r.min, vec2(104.0, 104.0));
    if key == LIKED {
        ui.painter().rect_filled(art, CornerRadius::same(4), Theme::tint(t.foam, 0.16));
        parts::icon(ui.painter(), art.center(), Icon::Saved, 40.0, t.foam);
    } else {
        cover(ui, t, app, &c.art.large, art);
    }
    let x = art.max.x + 20.0;
    let p = ui.painter().clone();
    let w = r.max.x - x;
    let name = if key == LIKED { "Liked songs" } else { &c.name };
    let short = parts::fit(&p, name, W::Bold, 22.0, w);
    let title = parts::text(&p, pos2(x, r.min.y + 4.0), Align2::LEFT_TOP, &short, W::Bold, 22.0, t.text);
    if short != name {
        ui.interact(title, ui.scope_id().with("title"), Sense::hover()).on_hover_text(name);
    }
    let count = if total > 0 { songs(total) } else { songs(c.count) };
    let sub = if c.by.is_empty() { count } else { format!("{} \u{b7} {count}", c.by) };
    let sub = parts::fit(&p, &sub, W::Medium, 12.5, w);
    parts::text(&p, pos2(x, r.min.y + 36.0), Align2::LEFT_TOP, &sub, W::Medium, 12.5, t.muted);
    let b = Rect::from_min_max(pos2(x, r.max.y - 34.0), pos2(r.max.x, r.max.y - 2.0));
    at(ui, b, "head", Layout::left_to_right(Align::Center), |ui| {
        if parts::button(ui, t, "Play", Btn::Primary, Some(Icon::Play), None).clicked() {
            app.play_all(key);
        }
        if parts::button(ui, t, "Shuffle", Btn::Secondary, Some(Icon::Shuffle), None).clicked() {
            app.send(Cmd::Shuffle(true));
            app.play_all(key);
        }
        if key != LIKED && parts::icon_button(ui, t, Icon::Open, None).on_hover_text("Open in Spotify").clicked() {
            app.open_in_spotify(&c.uri, &c.link);
        }
        if app.back.is_some() && parts::button(ui, t, "Back", Btn::Secondary, Some(Icon::Back), Some("Esc")).clicked() {
            let page = app.back.take();
            app.open(page.unwrap_or(crate::app::Page::Now));
        }
    });
}
