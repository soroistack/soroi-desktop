pub mod agenda;
pub mod calendars;
pub mod event;
pub mod full;
pub mod month;
pub mod segments;
pub mod task;

use eframe::egui::{Align2, Sense, Ui, pos2, vec2};

use crate::app::App;
use crate::theme::parts;
use crate::theme::{Theme, W};

/// Brand tile, a Bold 20 title and a muted subtitle on the same baseline.
pub fn title(ui: &mut Ui, t: &Theme, name: &str, sub: &str) {
    let p = ui.painter().clone();
    let ns = parts::text_size(&p, name, W::Bold, 20.0);
    let ss = parts::text_size(&p, sub, W::Medium, 13.0);
    let (r, _) = ui.allocate_exact_size(vec2(34.0 + ns.x + 8.0 + ss.x, 30.0), Sense::hover());
    let tile =
        eframe::egui::Rect::from_center_size(pos2(r.min.x + 12.0, r.center().y), vec2(24.0, 24.0));
    parts::brand(&p, t, tile);
    let n = parts::text(
        &p,
        pos2(r.min.x + 34.0, r.center().y),
        Align2::LEFT_CENTER,
        name,
        W::Bold,
        20.0,
        t.text,
    );
    parts::text(
        &p,
        pos2(n.max.x + 8.0, n.bottom() - 2.0),
        Align2::LEFT_BOTTOM,
        sub,
        W::Medium,
        13.0,
        t.muted,
    );
}

/// Sync state on the left and key hints on the right.
pub fn footer(ui: &mut Ui, t: &Theme, app: &App, hints: &[(&str, &str)]) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    let p = ui.painter();
    let (status, bad) = app.status();
    let mut x = r.min.x;
    let dot = if bad { t.love } else { t.foam };
    p.circle_filled(pos2(x + 3.0, r.center().y), 3.0, dot);
    x += 12.0;
    parts::text(
        p,
        pos2(x, r.center().y),
        Align2::LEFT_CENTER,
        &status,
        W::Medium,
        11.0,
        if bad { t.love } else { t.muted },
    );
    let mut right = r.max.x;
    for (key, label) in hints.iter().rev() {
        let lw = parts::text_size(p, label, W::Medium, 11.0).x;
        parts::text(
            p,
            pos2(right, r.center().y),
            Align2::RIGHT_CENTER,
            label,
            W::Medium,
            11.0,
            t.muted,
        );
        right -= lw + 5.0;
        let kw = parts::kbd_size(p, key).x;
        parts::kbd(p, t, pos2(right - kw, r.center().y), key);
        right -= kw + 12.0;
    }
}
