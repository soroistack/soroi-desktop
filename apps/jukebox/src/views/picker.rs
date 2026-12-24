use eframe::egui::{self, Align2, Context, CornerRadius, CursorIcon, Id, Margin, Order, Rect, Sense, pos2, vec2};

use super::{cover, field, now};
use crate::app::{App, FILTER_ID, PickKind};
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W};

const WIDTH: f32 = 400.0;
const ROW: f32 = 44.0;
/// The most rows it shows. The filter finds the others.
const ROWS: usize = 9;

/// The floating list of devices or playlists: arrows move, Enter takes, Esc closes.
pub fn show(ctx: &Context, t: &Theme, app: &mut App) {
    let Some(p) = &app.picker else { return };
    let (kind, at) = (p.kind, p.at);
    let screen = ctx.content_rect();
    egui::Area::new(Id::unique("picker-shade")).order(Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
        let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
        ui.painter().rect_filled(r, CornerRadius::ZERO, t.shade(110));
        if resp.clicked() {
            app.picker = None;
        }
    });
    let lists = if kind == PickKind::Playlists { app.picked_playlists() } else { Vec::new() };
    let rows = if kind == PickKind::Playlists { lists.len() } else { app.devices.len() };
    let from = (at + 1).saturating_sub(ROWS);
    let top = (screen.height() * 0.16).min(120.0);
    let area = egui::Area::new(Id::unique("picker")).order(Order::Foreground);
    let mut chosen = None;
    area.anchor(Align2::CENTER_TOP, vec2(0.0, top)).show(ctx, |ui| {
        parts::float_frame(t).inner_margin(Margin::same(10)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let w = WIDTH.min(screen.width() - 60.0);
            let (head, _) = ui.allocate_exact_size(vec2(w, 40.0), Sense::hover());
            if kind == PickKind::Playlists {
                let id = Id::unique(FILTER_ID);
                ui.memory_mut(|m| m.request_focus(id));
                if let Some(p) = &mut app.picker {
                    let hint = "Go to a playlist";
                    if field(ui, t, head, id, &mut p.filter, hint, Some(Icon::Search), t.base, false).changed() {
                        p.at = 0;
                    }
                }
                ui.add_space(6.0);
            } else {
                let left = head.left_center() + vec2(8.0, 0.0);
                parts::text(ui.painter(), left, Align2::LEFT_CENTER, "Play on", W::Bold, 14.0, t.text);
            }
            if rows == 0 {
                let (r, _) = ui.allocate_exact_size(vec2(w, 56.0), Sense::hover());
                let s = match kind {
                    PickKind::Devices => "No device found. Open Spotify on one, then press D again",
                    PickKind::Playlists => "No playlist with that name",
                };
                let s = parts::fit(ui.painter(), s, W::Medium, 12.5, w - 16.0);
                parts::text(ui.painter(), r.center(), Align2::CENTER_CENTER, &s, W::Medium, 12.5, t.muted);
            }
            for i in from..rows.min(from + ROWS) {
                let (r, resp) = ui.allocate_exact_size(vec2(w, ROW), Sense::click());
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                let p = ui.painter().clone();
                if i == at || resp.hovered() {
                    let c = if i == at { t.hl_med } else { t.hl_med.gamma_multiply(0.5) };
                    p.rect_filled(r, CornerRadius::same(8), c);
                }
                let cy = r.center().y;
                let (name, note, active) = match kind {
                    PickKind::Devices => {
                        let d = &app.devices[i];
                        let c = if d.active { t.readable(t.foam, t.hl_med) } else { t.subtle };
                        parts::icon(&p, pos2(r.min.x + 24.0, cy), now::device_icon(&d.kind), 18.0, c);
                        (d.name.clone(), if d.active { "Active".into() } else { String::new() }, d.active)
                    }
                    PickKind::Playlists => {
                        let Some(l) = lists.get(i) else { continue };
                        cover(
                            ui,
                            t,
                            app,
                            &l.art.small,
                            Rect::from_center_size(pos2(r.min.x + 24.0, cy), vec2(30.0, 30.0)),
                        );
                        (l.name.clone(), l.count.to_string(), false)
                    }
                };
                let name = parts::fit(&p, &name, W::SemiBold, 13.0, w - 130.0);
                parts::text(&p, pos2(r.min.x + 50.0, cy), Align2::LEFT_CENTER, &name, W::SemiBold, 13.0, t.text);
                let nc = if active { t.readable(t.foam, t.hl_med) } else { t.subtle };
                parts::text(&p, pos2(r.max.x - 12.0, cy), Align2::RIGHT_CENTER, &note, W::Medium, 12.0, nc);
                if resp.clicked() {
                    chosen = Some(i);
                }
            }
        });
    });
    if let Some(i) = chosen {
        app.choose(i);
    }
}
