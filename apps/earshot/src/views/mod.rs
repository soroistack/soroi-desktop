pub mod control;
pub mod page;
pub mod widgets;

use eframe::egui::{Align2, Sense, Ui, pos2, vec2};

use crate::theme::parts;
use crate::theme::{Theme, W};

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
