//! The theme page. Moving the selection previews a theme, Enter keeps it, Esc goes back to the old one.

use eframe::egui::{Align2, CornerRadius, CursorIcon, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::theme::parts::{self, Icon};
use crate::theme::{Choice, Palette, Theme, W};

pub struct ThemeOption {
    pub choice: Choice,
    pub label: String,
    pub note: String,
    pub swatch: Theme,
}

/// Every choice whose name contains `filter`. System comes first; its swatch is what it resolves to now.
pub fn options(filter: &str, system: Palette, detected: bool) -> Vec<ThemeOption> {
    let note = if detected {
        format!("{}, from GTK", system.label())
    } else {
        format!("{} for {} mode", system.label(), if system.theme().dark { "dark" } else { "light" })
    };
    let mut v = vec![ThemeOption { choice: Choice::System, label: "System".into(), note, swatch: system.theme() }];
    v.extend(Palette::ALL.map(|p| ThemeOption {
        choice: Choice::Fixed(p),
        label: p.label().into(),
        note: if p.theme().dark { "Dark" } else { "Light" }.into(),
        swatch: p.theme(),
    }));
    let f = filter.trim().to_lowercase();
    v.retain(|o| f.is_empty() || o.label.to_lowercase().contains(&f) || o.note.to_lowercase().contains(&f));
    v
}

pub const ROW_H: f32 = 44.0;

pub fn row(ui: &mut Ui, t: &Theme, o: &ThemeOption, selected: bool, current: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let inner = rect.shrink2(vec2(8.0, 2.0));
    if selected {
        p.rect_filled(inner, CornerRadius::same(8), Theme::tint(t.iris, 0.13));
    } else if resp.hovered() {
        p.rect_filled(inner, CornerRadius::same(8), t.hl_low);
    }
    let chip = Rect::from_min_size(pos2(inner.min.x + 12.0, inner.center().y - 12.0), vec2(44.0, 24.0));
    p.rect(chip, CornerRadius::same(6), o.swatch.base, Stroke::new(1.0, t.hl_med), StrokeKind::Inside);
    for (i, c) in [o.swatch.iris, o.swatch.foam, o.swatch.love].into_iter().enumerate() {
        p.circle_filled(pos2(chip.min.x + 11.0 + i as f32 * 11.0, chip.center().y), 3.75, c);
    }
    let r = parts::text(
        p,
        pos2(chip.max.x + 14.0, inner.center().y),
        Align2::LEFT_CENTER,
        &o.label,
        W::Medium,
        13.5,
        t.text,
    );
    parts::text(
        p,
        pos2(r.max.x + 10.0, inner.center().y + 0.5),
        Align2::LEFT_CENTER,
        &o.note,
        W::Regular,
        12.5,
        t.muted,
    );
    if current {
        parts::icon(p, pos2(inner.max.x - 18.0, inner.center().y), Icon::Check, 14.0, t.iris);
    }
    resp
}
