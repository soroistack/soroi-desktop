use eframe::egui::{
    Color32, CornerRadius, CursorIcon, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder,
    pos2, vec2,
};

use crate::app::App;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, motion};

const CELL: f32 = 68.0;
const GAP: f32 = 6.0;
const STEP: f32 = CELL + GAP;

/// One row of square thumbnails. Only the visible ones load. A row longer than the window has no
/// ends: the first image follows the last one.
pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    ui.painter()
        .hline(rect.x_range(), rect.min.y + 0.5, Stroke::new(1.0, t.hl_low));
    let inner = rect.shrink2(vec2(16.0, 0.0));
    let n = app.folder.images.len();
    let y = inner.center().y;
    let total = n as f32 * STEP - GAP;
    if total <= inner.width() {
        let left = inner.center().x - total * 0.5;
        for i in 0..n {
            let x = left + i as f32 * STEP + CELL * 0.5;
            cell(ui, t, app, i as i64, pos2(x, y));
        }
        return;
    }

    // A folder refresh can change the index without go(). The slot keeps its lap.
    let n = n as i64;
    app.strip_slot += app.index as i64 - app.strip_slot.rem_euclid(n);
    let resp = ui.interact(inner, Id::unique("strip-row"), Sense::drag());
    let target = app.strip_slot as f32 * STEP;
    let mut x = app.strip_x.unwrap_or(target);
    let (scroll, dt) = ui.input(|i| (i.smooth_scroll_delta, i.stable_dt));
    let moved = if resp.hovered() { scroll.x + scroll.y } else { 0.0 } + resp.drag_delta().x;
    if moved != 0.0 {
        x -= moved;
        app.strip_free = true;
    }
    if !app.strip_free {
        x += (target - x) * (1.0 - (-dt * 14.0).exp());
        if (target - x).abs() < 0.5 {
            x = target;
        } else {
            ui.ctx().request_repaint();
        }
    }
    app.strip_x = Some(x);

    let mut child = ui.new_child(UiBuilder::new().max_rect(inner));
    child.set_clip_rect(inner);
    let half = inner.width() * 0.5;
    let first = ((x - half) / STEP).floor() as i64 - 1;
    let last = ((x + half) / STEP).ceil() as i64 + 1;
    for slot in first..=last {
        let center = pos2(inner.center().x + slot as f32 * STEP - x, y);
        cell(&mut child, t, app, slot, center);
    }
}

/// One thumbnail. `slot` is its place on the endless row, so one image can show twice.
fn cell(ui: &mut Ui, t: &Theme, app: &mut App, slot: i64, center: Pos2) {
    let i = slot.rem_euclid(app.folder.images.len() as i64) as usize;
    let r = Rect::from_center_size(center, vec2(CELL, CELL));
    let resp = ui
        .interact(r, Id::unique(("cell", slot)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if resp.clicked() {
        app.go(i);
        app.strip_slot = slot;
    }
    let on = i == app.index;
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    paint(ui, t, app, i, r, on, hover);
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
