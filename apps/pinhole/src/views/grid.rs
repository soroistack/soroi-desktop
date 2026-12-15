use eframe::egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, Id, Rect, ScrollArea, Sense, Stroke,
    StrokeKind, Ui, UiBuilder, pos2, vec2,
};

use crate::app::App;
use crate::folder;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, motion};

const SIDE: f32 = 168.0;
const GAP: f32 = 12.0;
const LABEL: f32 = 26.0;

/// Every image of the folder as a grid. A click opens one. Only the visible rows load.
pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    let inner = rect.shrink2(vec2(20.0, 0.0));
    let n = app.folder.images.len();
    let cols = (((inner.width() + GAP) / (SIDE + GAP)).round() as usize).max(1);
    app.grid_cols = cols;
    let side = (inner.width() - GAP * (cols - 1) as f32) / cols as f32;
    let row_h = side + LABEL + GAP;
    let rows = n.div_ceil(cols);
    let mut child = ui.new_child(UiBuilder::new().max_rect(inner));
    let follow = std::mem::take(&mut app.strip_follow);
    ScrollArea::vertical()
        .id_salt("grid")
        .show_viewport(&mut child, |ui, viewport| {
            let (area, _) = ui.allocate_exact_size(
                vec2(inner.width(), rows as f32 * row_h + 2.0 * GAP),
                Sense::hover(),
            );
            let cell = |i: usize| {
                let (row, col) = ((i / cols) as f32, (i % cols) as f32);
                Rect::from_min_size(
                    area.min + vec2(col * (side + GAP), GAP + row * row_h),
                    vec2(side, side),
                )
            };
            if follow && n > 0 {
                let r = cell(app.index);
                let seen = viewport.translate(area.min.to_vec2());
                // Small moves scroll just enough. A far jump puts the image in the middle.
                let align = (!seen.intersects(r)).then_some(Align::Center);
                ui.scroll_to_rect(r.expand2(vec2(0.0, GAP)), align);
            }
            let first = ((viewport.min.y - GAP) / row_h).floor().max(0.0) as usize * cols;
            let last = ((((viewport.max.y - GAP) / row_h).ceil() as usize + 1) * cols).min(n);
            for i in first..last {
                let r = cell(i);
                let hit = Rect::from_min_size(r.min, vec2(side, side + LABEL));
                let resp = ui
                    .interact(hit, Id::unique(("grid", i)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                if resp.clicked() {
                    app.go(i);
                    app.grid = false;
                }
                let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
                paint(ui, t, app, i, r, hover);
            }
        });
}

fn paint(ui: &Ui, t: &Theme, app: &mut App, i: usize, r: Rect, hover: f32) {
    let p = ui.painter();
    let path = app.folder.images[i].clone();
    let on = i == app.index;
    let radius = CornerRadius::same(10);
    p.rect_filled(r, radius, t.surface);
    if hover > 0.0 {
        p.rect_filled(r, radius, t.hl_low.gamma_multiply(hover));
    }
    if let Some(tex) = app.thumbs.get(&path) {
        // The whole image fits in the cell, so nothing is cut off while you look for it.
        let s = tex.size_vec2();
        let box_ = r.shrink(8.0);
        let k = (box_.width() / s.x).min(box_.height() / s.y);
        let img = Rect::from_center_size(box_.center(), s * k);
        eframe::egui::Image::new((tex.id(), img.size()))
            .corner_radius(CornerRadius::same(4))
            .tint(Color32::WHITE)
            .paint_at(ui, img);
    } else if app.thumbs.failed(&path) {
        parts::icon(p, r.center(), Icon::Image, 22.0, t.muted);
    }
    if on {
        p.rect_stroke(r, radius, Stroke::new(2.0, t.iris), StrokeKind::Outside);
    }
    let name = parts::fit(p, &folder::name(&path), W::Medium, 12.0, r.width());
    parts::text(
        p,
        pos2(r.center().x, r.max.y + LABEL * 0.5),
        Align2::CENTER_CENTER,
        &name,
        W::Medium,
        12.0,
        if on { t.text } else { t.subtle },
    );
}
