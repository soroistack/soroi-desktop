use eframe::egui::{
    Align, Color32, CornerRadius, CursorIcon, Id, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, pos2, vec2,
};

use crate::app::App;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, motion};

const CELL: f32 = 68.0;
const GAP: f32 = 6.0;

/// One row of square thumbnails. Only the visible ones load.
pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    ui.painter()
        .hline(rect.x_range(), rect.min.y + 0.5, Stroke::new(1.0, t.hl_low));
    let inner = rect.shrink2(vec2(16.0, 0.0));
    let n = app.folder.images.len();
    let total = n as f32 * (CELL + GAP) - GAP;
    let mut child = ui.new_child(UiBuilder::new().max_rect(inner));
    let follow = std::mem::take(&mut app.strip_follow);
    ScrollArea::horizontal()
        .id_salt("strip")
        .scroll_bar_visibility(eframe::egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show_viewport(&mut child, |ui, viewport| {
            // Centers the row when it is shorter than the window.
            let pad = ((inner.width() - total) * 0.5).max(0.0);
            let (row, _) =
                ui.allocate_exact_size(vec2(total + pad, inner.height()), Sense::hover());
            let y = row.center().y;
            let cell = |i: usize| {
                Rect::from_center_size(
                    pos2(row.min.x + pad + i as f32 * (CELL + GAP) + CELL * 0.5, y),
                    vec2(CELL, CELL),
                )
            };
            if follow && n > 0 {
                ui.scroll_to_rect(cell(app.index), Some(Align::Center));
            }
            let first = ((viewport.min.x - pad) / (CELL + GAP)).floor().max(0.0) as usize;
            let last = (((viewport.max.x - pad) / (CELL + GAP)).ceil() as usize + 1).min(n);
            for i in first..last {
                let r = cell(i);
                let resp = ui
                    .interact(r, Id::unique(("cell", i)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                if resp.clicked() {
                    app.go(i);
                }
                let on = i == app.index;
                let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
                paint(ui, t, app, i, r, on, hover);
            }
        });
}

fn paint(ui: &Ui, t: &Theme, app: &mut App, i: usize, r: Rect, on: bool, hover: f32) {
    let p = ui.painter();
    let path = app.folder.images[i].clone();
    let radius = CornerRadius::same(8);
    p.rect_filled(r, radius, t.surface);
    if let Some(tex) = app.thumbs.get(&path) {
        // Crops to a square around the center, like a photo grid.
        let s = tex.size_vec2();
        let side = s.x.min(s.y);
        let uv_size = vec2(side / s.x, side / s.y);
        let uv = Rect::from_center_size(pos2(0.5, 0.5), uv_size);
        let dim = if on { 1.0 } else { 0.62 + 0.38 * hover };
        let tint = Color32::from_gray((255.0 * dim) as u8);
        let img = eframe::egui::Image::new((tex.id(), r.size()))
            .uv(uv)
            .corner_radius(radius)
            .tint(tint);
        img.paint_at(ui, r);
    } else if app.thumbs.failed(&path) {
        parts::icon(p, r.center(), Icon::Image, 18.0, t.muted);
    }
    if on {
        p.rect_stroke(
            r.expand(2.0),
            CornerRadius::same(10),
            Stroke::new(2.0, t.iris),
            StrokeKind::Outside,
        );
    }
}
