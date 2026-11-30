use eframe::egui::{Align2, CursorIcon, Id, Rect, Sense, Stroke, Ui, pos2, vec2};

use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W};

pub const H: f32 = 42.0;

pub struct Toast<'a> {
    pub ok: bool,
    pub title: &'a str,
    pub detail: &'a str,
}

pub struct Footer<'a> {
    pub title: &'a str,
    pub toast: Option<Toast<'a>>,
    pub primary: Option<(&'a str, &'a str)>,
    pub actions: bool,
}

#[derive(Default)]
pub struct Clicks {
    pub primary: bool,
    pub actions: bool,
}

/// Bottom bar: the page name or a toast on the left, the Enter action and the actions menu on the right.
pub fn show(ui: &mut Ui, t: &Theme, f: Footer) -> Clicks {
    let rect = ui.max_rect();
    let p = ui.painter().clone();
    p.rect_filled(rect, 0.0, t.surface);
    p.hline(rect.x_range(), rect.min.y + 0.5, Stroke::new(1.0, t.hl_med.gamma_multiply(0.8)));
    let y = rect.center().y;
    match &f.toast {
        Some(toast) => {
            let (ic, c) = if toast.ok { (Icon::Check, t.foam) } else { (Icon::X, t.love) };
            parts::icon(&p, pos2(rect.min.x + 26.0, y), ic, 14.0, t.readable(c, t.surface));
            let r = parts::text(
                &p,
                pos2(rect.min.x + 42.0, y),
                Align2::LEFT_CENTER,
                toast.title,
                W::SemiBold,
                12.5,
                t.text,
            );
            parts::text(&p, pos2(r.max.x + 8.0, y), Align2::LEFT_CENTER, toast.detail, W::Regular, 12.0, t.subtle);
        }
        None => {
            parts::brand(&p, t, Rect::from_center_size(pos2(rect.min.x + 28.0, y), vec2(18.0, 18.0)));
            parts::text(&p, pos2(rect.min.x + 45.0, y), Align2::LEFT_CENTER, f.title, W::SemiBold, 12.5, t.subtle);
        }
    }
    let mut out = Clicks::default();
    let mut x = rect.max.x - 14.0;
    if f.actions {
        let r = hint(ui, t, "beacon-actions", x, y, "Actions", "Ctrl K");
        out.actions = r.0;
        x = r.1 - 10.0;
        if f.primary.is_some() {
            p.vline(x, (y - 8.0)..=(y + 8.0), Stroke::new(1.0, t.hl_med));
            x -= 10.0;
        }
    }
    if let Some((label, key)) = f.primary {
        out.primary = hint(ui, t, "beacon-primary", x, y, label, key).0;
    }
    out
}

/// A clickable label with its key, right-aligned at `right`. Returns the click and the left edge.
fn hint(ui: &mut Ui, t: &Theme, id: &str, right: f32, y: f32, label: &str, key: &str) -> (bool, f32) {
    let p = ui.painter().clone();
    let ks = parts::kbd_size(&p, key);
    let ls = parts::text_size(&p, label, W::SemiBold, 12.0);
    let w = ls.x + 8.0 + ks.x + 12.0;
    let r = Rect::from_min_max(pos2(right - w, y - 14.0), pos2(right, y + 14.0));
    let resp = ui.interact(r, Id::unique(id), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    if resp.hovered() {
        p.rect_filled(r, 6.0, t.hl_low);
    }
    let lr = parts::text(&p, pos2(r.min.x + 6.0, y), Align2::LEFT_CENTER, label, W::SemiBold, 12.0, t.text);
    parts::kbd(&p, t, pos2(lr.max.x + 8.0, y), key);
    (resp.clicked(), r.min.x)
}
