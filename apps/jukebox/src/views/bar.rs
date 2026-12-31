use eframe::egui::{Align2, CornerRadius, CursorIcon, Id, Rect, Sense, Ui, pos2, vec2};

use super::{cover, now};
use crate::app::{App, Page};
use crate::model::time;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W};

/// The strip under the lists: the progress on its top edge, the controls, the song, the device and the volume.
pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let rect = ui.max_rect();
    let Some(track) = app.now.track.clone() else { return };
    ui.painter().rect_filled(rect, CornerRadius::ZERO, t.surface);
    let line = Rect::from_min_max(rect.min - vec2(0.0, 6.0), pos2(rect.max.x, rect.min.y + 6.0));
    let at = now::seek_line(ui, t, app, line, "bar-seek");
    let cy = rect.center().y + 1.0;
    let wide = rect.width() > 860.0;
    ui.spacing_mut().item_spacing.x = 4.0;
    ui.add_space(14.0);
    now::transport(ui, t, app, 36.0);
    ui.add_space(12.0);

    let side = if wide { 430.0 } else { 110.0 };
    let c = Rect::from_center_size(pos2(ui.cursor().min.x + 22.0, cy), vec2(44.0, 44.0));
    let song = Rect::from_min_max(pos2(c.min.x, rect.min.y + 8.0), pos2(rect.max.x - side, rect.max.y));
    let resp = ui.interact(song, Id::unique("bar-song"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    parts::focus_ring(ui.painter(), t, song, 8, &resp);
    cover(ui, t, app, &track.art.small, c);
    let p = ui.painter().clone();
    let x = c.max.x + 12.0;
    let w = song.max.x - x - 8.0;
    let name = parts::fit(&p, &track.name, W::SemiBold, 13.5, w);
    parts::text(&p, pos2(x, cy - 9.0), Align2::LEFT_CENTER, &name, W::SemiBold, 13.5, t.text);
    let by = parts::fit(&p, &track.artists, W::Medium, 12.0, w);
    parts::text(&p, pos2(x, cy + 9.0), Align2::LEFT_CENTER, &by, W::Medium, 12.0, t.muted);
    if resp.on_hover_text(format!("{}\n{}\nOpen the player  Ctrl 2", track.name, track.artists)).clicked() {
        app.open(Page::Now);
    }

    let tail = Rect::from_min_max(pos2(rect.max.x - side, rect.min.y), rect.max - vec2(14.0, 0.0));
    if wide {
        let s = format!("{} / {}", time(at), time(track.ms));
        parts::text(&p, pos2(tail.min.x + 92.0, cy), Align2::RIGHT_CENTER, &s, W::MonoMedium, 11.5, t.muted);
        now::volume(ui, t, app, Rect::from_center_size(pos2(tail.max.x - 60.0, cy), vec2(120.0, 30.0)), "bar-volume");
        let r = Rect::from_min_max(pos2(tail.min.x + 104.0, cy - 15.0), pos2(tail.max.x - 132.0, cy + 15.0));
        now::device_button(ui, t, app, r);
    } else {
        let muted = app.now.volume == Some(0);
        let r = Rect::from_center_size(pos2(tail.max.x - 15.0, cy), vec2(30.0, 30.0));
        let layout = eframe::egui::Layout::left_to_right(eframe::egui::Align::Center);
        let ic = if muted { Icon::Muted } else { Icon::Volume };
        if super::at(ui, r, "mute", layout, |ui| parts::icon_button(ui, t, ic, None)).on_hover_text("Mute  M").clicked()
        {
            app.toggle_mute();
        }
        now::device_button(ui, t, app, r.translate(vec2(-36.0, 0.0)));
    }
}
