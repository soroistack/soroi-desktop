pub mod detail;
pub mod page;
pub mod sets;

use eframe::egui::{Align2, Color32, CornerRadius, Rect, Sense, Ui, pos2, vec2};

use crate::theme::parts;
use crate::theme::{Theme, W};
use crate::thumbs::{Size, Thumbs};

/// Page name in Bold 20 with a muted subtitle on the same baseline.
pub fn title(ui: &mut Ui, t: &Theme, name: &str, sub: &str) {
    let p = ui.painter().clone();
    let ns = parts::text_size(&p, name, W::Bold, 20.0);
    let ss = parts::text_size(&p, sub, W::Medium, 12.0);
    let (r, _) = ui.allocate_exact_size(vec2(ns.x + 10.0 + ss.x, ns.y.max(30.0)), Sense::hover());
    let n = parts::text(
        &p,
        r.left_center(),
        Align2::LEFT_CENTER,
        name,
        W::Bold,
        20.0,
        t.text,
    );
    parts::text(
        &p,
        pos2(n.max.x + 10.0, n.bottom() - 1.0),
        Align2::LEFT_BOTTOM,
        sub,
        W::Medium,
        12.0,
        t.muted,
    );
}

/// Section heading with a muted count.
pub fn heading(ui: &mut Ui, t: &Theme, label: &str, note: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    let p = ui.painter();
    let l = parts::text(
        p,
        r.left_center(),
        Align2::LEFT_CENTER,
        label,
        W::SemiBold,
        13.0,
        t.text,
    );
    parts::text(
        p,
        pos2(l.max.x + 8.0, r.center().y + 0.5),
        Align2::LEFT_CENTER,
        note,
        W::Medium,
        12.0,
        t.muted,
    );
}

/// Paints the image to fill `rect`, cropped to its shape. Shows a placeholder while it loads.
pub fn picture(
    ui: &Ui,
    t: &Theme,
    thumbs: &mut Thumbs,
    path: &std::path::Path,
    rect: Rect,
    big: bool,
    radius: u8,
) {
    let tex = if big {
        // Keeps the small copy on screen until the large one is ready.
        thumbs
            .get(path, Size::Large)
            .or_else(|| thumbs.get(path, Size::Small))
    } else {
        thumbs.get(path, Size::Small)
    };
    let r = CornerRadius::same(radius);
    let Some(tex) = tex else {
        ui.painter().rect_filled(rect, r, t.surface);
        let ic = if thumbs.failed(path, Size::Small) {
            "Cannot read"
        } else {
            ""
        };
        parts::text(
            ui.painter(),
            rect.center(),
            Align2::CENTER_CENTER,
            ic,
            W::Medium,
            11.0,
            t.muted,
        );
        return;
    };
    let [w, h] = tex.size().map(|v| v as f32);
    let (img, frame) = (w / h, rect.width() / rect.height());
    let uv = if img > frame {
        let k = frame / img;
        Rect::from_min_max(pos2((1.0 - k) / 2.0, 0.0), pos2((1.0 + k) / 2.0, 1.0))
    } else {
        let k = img / frame;
        Rect::from_min_max(pos2(0.0, (1.0 - k) / 2.0), pos2(1.0, (1.0 + k) / 2.0))
    };
    eframe::egui::Image::new(&tex)
        .uv(uv)
        .corner_radius(r)
        .tint(Color32::WHITE)
        .paint_at(ui, rect);
}
