use eframe::egui::{Align2, CornerRadius, CursorIcon, Response, Sense, Ui, pos2, vec2};

use crate::app::{App, Page};
use crate::model::Track;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, motion};
use crate::{drops, fresh};

/// What a right click on a song offers. The keys work without the menu too.
pub fn song(resp: &Response, t: &Theme, app: &mut App, x: &Track) {
    if x.uri.is_empty() {
        return;
    }
    resp.context_menu(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        if item(ui, t, Icon::Alike, "Radio of this song", "F") {
            app.play_radio(x);
        }
        if item(ui, t, Icon::AddQueue, "Add to the queue", "Q") {
            app.enqueue(x.clone());
        }
        let saved = app.saved.contains(&x.uri);
        let (ic, label) = if saved { (Icon::Saved, "Remove from liked songs") } else { (Icon::Save, "Save") };
        if item(ui, t, ic, label, "L") {
            app.toggle_saved(&x.uri);
        }
        if !x.artist_uri.is_empty() && item(ui, t, Icon::Note, "Go to the artist", "G") {
            app.open_artist(x);
        }
        if !x.album_uri.is_empty() && item(ui, t, Icon::Open, "Go to the album", "H") {
            app.open_album(x);
        }
        if app.page == Page::List(fresh::KEY.into()) && item(ui, t, Icon::X, "Not for me", "X") {
            app.not_for_me(x);
        }
        if let Page::List(key) = app.page.clone()
            && let Some(list) = drops::list(&key)
            && item(ui, t, Icon::Back, "Put it back", "X")
        {
            app.put_back(list, x);
        }
        if item(ui, t, Icon::Copy, "Copy the Spotify link", "") {
            let path = x.uri.trim_start_matches("spotify:").replace(':', "/");
            ui.ctx().copy_text(format!("https://open.spotify.com/{path}"));
            app.toast(true, "Link copied", &x.name);
        }
    });
}

fn item(ui: &mut Ui, t: &Theme, ic: Icon, label: &str, key: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(230.0, 32.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered() || resp.has_focus());
    let p = ui.painter();
    p.rect_filled(r, CornerRadius::same(7), t.hl_med.gamma_multiply(hover));
    let y = r.center().y;
    parts::icon(p, pos2(r.min.x + 17.0, y), ic, 14.0, t.subtle);
    parts::text(p, pos2(r.min.x + 34.0, y), Align2::LEFT_CENTER, label, W::Medium, 12.5, t.text);
    parts::text(p, pos2(r.max.x - 10.0, y), Align2::RIGHT_CENTER, key, W::MonoMedium, 11.0, t.muted);
    if resp.clicked() {
        ui.close();
    }
    resp.clicked()
}
