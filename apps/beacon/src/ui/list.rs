//! The root result list: section headers, item rows and the calculator card.

use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

use crate::features::apps::icons::Icons;
use crate::features::calc;
use crate::items::{Item, Visual};
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W};

pub struct Section {
    pub title: String,
    pub items: Vec<Item>,
}

#[derive(Default)]
pub struct Picked {
    pub clicked: Option<usize>,
    pub hovered: Option<usize>,
}

const HEAD_H: f32 = 30.0;
pub const ROW_H: f32 = 46.0;
const CARD_H: f32 = 96.0;
const ICON: f32 = 28.0;

pub fn show(
    ui: &mut Ui,
    t: &Theme,
    sections: &[Section],
    selected: usize,
    scroll_to: bool,
    icons: &mut Icons,
) -> Picked {
    let mut out = Picked::default();
    if sections.iter().all(|s| s.items.is_empty()) {
        let r = ui.max_rect();
        parts::text(ui.painter(), r.center(), Align2::CENTER_CENTER, "No results", W::Medium, 13.0, t.muted);
        return out;
    }
    let moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO);
    ScrollArea::vertical().id_salt("results").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add_space(6.0);
        let mut idx = 0;
        for s in sections {
            if s.items.is_empty() {
                continue;
            }
            let (hr, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEAD_H), Sense::hover());
            parts::text(
                ui.painter(),
                pos2(hr.min.x + 20.0, hr.center().y + 3.0),
                Align2::LEFT_CENTER,
                &s.title,
                W::SemiBold,
                11.5,
                t.muted,
            );
            for item in &s.items {
                let card = item.id == calc::ID;
                let h = if card { CARD_H } else { ROW_H };
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                let on = idx == selected;
                if ui.is_rect_visible(rect) {
                    if card {
                        calc_card(ui, t, rect, item, on);
                    } else {
                        row(ui, t, rect, item, on, resp.hovered(), icons);
                    }
                }
                if on && scroll_to {
                    ui.scroll_to_rect(rect.expand2(vec2(0.0, if idx == 0 { HEAD_H + 6.0 } else { 4.0 })), None);
                }
                if resp.clicked() {
                    out.clicked = Some(idx);
                }
                if resp.hovered() && moved {
                    out.hovered = Some(idx);
                }
                idx += 1;
            }
            ui.add_space(4.0);
        }
        ui.add_space(6.0);
    });
    out
}

/// Fallback tile color for an app without an icon. The same name always gets the same color.
fn name_color(t: &Theme, name: &str) -> Color32 {
    let h = name.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    [t.iris, t.foam, t.pine, t.gold, t.rose][(h % 5) as usize]
}

fn row(ui: &Ui, t: &Theme, rect: Rect, item: &Item, on: bool, hovered: bool, icons: &mut Icons) {
    let p = ui.painter();
    let inner = rect.shrink2(vec2(8.0, 1.0));
    if on {
        p.rect_filled(inner, CornerRadius::same(9), Theme::tint(t.iris, 0.13));
    } else if hovered {
        p.rect_filled(inner, CornerRadius::same(9), t.hl_low);
    }
    let ir = Rect::from_center_size(pos2(inner.min.x + 12.0 + ICON / 2.0, inner.center().y), vec2(ICON, ICON));
    match &item.visual {
        Visual::App(name) => match icons.get(ui.ctx(), name, ICON) {
            Some(tex) => {
                p.image(tex.id(), ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            None => parts::letter_tile(p, t, ir.shrink(1.0), &item.title, name_color(t, &item.title)),
        },
        Visual::Glyph(ic, accent) => parts::glyph_tile(p, t, ir.shrink(1.0), *ic, accent.color(t)),
    }
    let kr = parts::text(
        p,
        pos2(inner.max.x - 14.0, inner.center().y),
        Align2::RIGHT_CENTER,
        item.kind,
        W::Medium,
        11.5,
        t.muted,
    );
    let x = ir.max.x + 14.0;
    let room = kr.min.x - 16.0 - x;
    let title = clip(p, &item.title, W::Medium, 13.5, room);
    let tr = parts::text(p, pos2(x, inner.center().y), Align2::LEFT_CENTER, &title, W::Medium, 13.5, t.text);
    let left = kr.min.x - 16.0 - (tr.max.x + 10.0);
    if !item.subtitle.is_empty() && left > 40.0 {
        let sub = clip(p, &item.subtitle, W::Regular, 12.5, left);
        parts::text(
            p,
            pos2(tr.max.x + 10.0, inner.center().y + 0.5),
            Align2::LEFT_CENTER,
            &sub,
            W::Regular,
            12.5,
            t.muted,
        );
    }
}

/// Shortens `s` with an ellipsis until it fits `width`.
pub fn clip(p: &eframe::egui::Painter, s: &str, w: W, size: f32, width: f32) -> String {
    if parts::text_size(p, s, w, size).x <= width {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let cand: String = chars[..mid].iter().collect::<String>() + "…";
        if parts::text_size(p, &cand, w, size).x <= width { lo = mid } else { hi = mid - 1 }
    }
    chars[..lo].iter().collect::<String>().trim_end().to_string() + "…"
}

/// The calculation on the left, the result on the right, like a receipt.
fn calc_card(ui: &Ui, t: &Theme, rect: Rect, item: &Item, on: bool) {
    let p = ui.painter();
    let inner = rect.shrink2(vec2(8.0, 2.0));
    let (fill, stroke) =
        if on { (Theme::tint(t.iris, 0.10), t.iris.gamma_multiply(0.7)) } else { (t.surface, t.hl_med) };
    p.rect(inner, CornerRadius::same(10), fill, Stroke::new(1.0, stroke), StrokeKind::Inside);
    let mid = inner.center().x;
    let half = inner.width() / 2.0 - 48.0;
    let top = inner.center().y - 8.0;
    let expr = clip(p, &item.subtitle, W::Mono, 18.0, half);
    parts::text(p, pos2(inner.min.x + inner.width() / 4.0, top), Align2::CENTER_CENTER, &expr, W::Mono, 18.0, t.subtle);
    let result = clip(p, &item.title, W::SemiBold, 24.0, half);
    parts::text(
        p,
        pos2(inner.max.x - inner.width() / 4.0, top),
        Align2::CENTER_CENTER,
        &result,
        W::SemiBold,
        24.0,
        t.text,
    );
    let cap = inner.max.y - 18.0;
    parts::text(
        p,
        pos2(inner.min.x + inner.width() / 4.0, cap),
        Align2::CENTER_CENTER,
        "Calculation",
        W::Medium,
        11.0,
        t.muted,
    );
    parts::text(
        p,
        pos2(inner.max.x - inner.width() / 4.0, cap),
        Align2::CENTER_CENTER,
        "Result",
        W::Medium,
        11.0,
        t.muted,
    );
    let ar = Rect::from_center_size(pos2(mid, top), vec2(26.0, 26.0));
    p.circle_filled(ar.center(), 13.0, t.overlay);
    parts::icon(p, ar.center(), Icon::Forward, 13.0, t.subtle);
}
