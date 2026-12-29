use eframe::egui::{Align2, CornerRadius, CursorIcon, Id, Key, Rect, Sense, Ui, pos2, vec2};

use super::{ROW_H, connect_hint, cover, field, hint, scroll_rows, segmented, track_row};
use crate::app::{App, QUERY_ID};
use crate::model::{Collection, kind, songs};
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, motion};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    if !app.connected {
        return connect_hint(ui, t, app, "Connect Spotify to search");
    }
    let id = Id::unique(QUERY_ID);
    if std::mem::take(&mut app.focus_query) {
        ui.memory_mut(|m| m.request_focus(id));
    }
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
    let mut q = std::mem::take(&mut app.search.query);
    let resp = field(ui, t, r, id, &mut q, "Search Spotify, or paste a link", Some(Icon::Search), t.surface, false);
    app.search.query = q;
    if resp.changed() {
        app.query_changed();
    }
    if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
        app.run_search();
    }
    ui.add_space(6.0);
    let s = &app.search;
    if s.ran.is_empty() {
        return hint(
            ui,
            t,
            "Results come in as you type",
            "\u{2193} goes to the results, Enter plays, F starts a radio, A shows albums and more",
        );
    }
    if let Some(i) = segmented(ui, t, &TABS, s.tab, t.surface) {
        (app.search.tab, app.pick) = (i, None);
    }
    ui.add_space(4.0);
    let s = &app.search;
    if let Some(e) = &s.error {
        let e = e.clone();
        return hint(ui, t, "The search failed", &e);
    }
    if s.waiting && s.tracks.is_empty() && s.lists.iter().all(Vec::is_empty) {
        return hint(ui, t, "Searching\u{2026}", "");
    }
    if let Some(n) = s.tab.checked_sub(1) {
        let rows = s.lists[n].clone();
        if rows.is_empty() {
            return hint(ui, t, &format!("No {} found", TABS[n + 1].to_lowercase()), "");
        }
        scroll_rows(ui, app, TABS[n + 1], ROW_H, rows.len(), |ui, app, i| list_row(ui, t, app, i, &rows[i]));
    } else {
        let rows = s.tracks.clone();
        if rows.is_empty() {
            return hint(ui, t, "No songs found", "");
        }
        scroll_rows(ui, app, "found", ROW_H, rows.len(), |ui, app, i| track_row(ui, t, app, i, &rows[i], false));
    }
}

const TABS: [&str; 5] = ["Songs", "Albums", "Artists", "Playlists", "Podcasts"];

/// An album, an artist, a playlist or a podcast.
fn list_row(ui: &mut Ui, t: &Theme, app: &mut App, i: usize, a: &Collection) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width() - 4.0, ROW_H), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let p = ui.painter().clone();
    let fill = if app.pick == Some(i) { t.overlay } else { t.surface.gamma_multiply(hover) };
    p.rect_filled(rect, CornerRadius::same(8), fill);
    parts::focus_ring(&p, t, rect, 8, &resp);
    let cy = rect.center().y;
    let c = Rect::from_center_size(pos2(rect.min.x + 26.0, cy), vec2(36.0, 36.0));
    cover(ui, t, app, &a.art.small, c);
    let x = c.max.x + 12.0;
    let w = rect.max.x - x - 100.0;
    let (name, by) = (parts::fit(&p, &a.name, W::SemiBold, 13.0, w), parts::fit(&p, &a.by, W::Medium, 12.0, w));
    let up = if by.is_empty() { 0.0 } else { 9.0 };
    parts::text(&p, pos2(x, cy - up), Align2::LEFT_CENTER, &name, W::SemiBold, 13.0, t.text);
    parts::text(&p, pos2(x, cy + 9.0), Align2::LEFT_CENTER, &by, W::Medium, 12.0, t.muted);
    let count = match (a.count, kind(&a.uri)) {
        (0, _) | (_, "artist") => String::new(),
        (n, "show") => format!("{n} episodes"),
        (n, _) => songs(n),
    };
    parts::text(&p, pos2(rect.max.x - 12.0, cy), Align2::RIGHT_CENTER, &count, W::Medium, 12.0, t.muted);
    let resp = if name != a.name || by != a.by { resp.on_hover_text(format!("{}\n{}", a.name, a.by)) } else { resp };
    if resp.clicked() {
        app.open_inside(a.clone());
    }
}
