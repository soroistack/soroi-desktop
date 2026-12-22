use eframe::egui::{Align2, CornerRadius, CursorIcon, Sense, Ui, pos2, vec2};

use super::wrapped;
use crate::app::{App, Page};
use crate::state::Snapshot;
use crate::sys::{light, xkb};
use crate::theme::parts;
use crate::theme::{Theme, W, layout, motion};

/// The current value under each page name, so the list doubles as an overview.
fn summary(page: Page, s: &Snapshot) -> String {
    match page {
        Page::Appearance => format!("{} · {}", s.gtk.theme, s.gtk.icons),
        Page::Fonts => format!("{} · {}", s.gtk.font, s.gtk.mono),
        Page::Cursor => format!("{} · {}", s.gtk.cursor, s.gtk.cursor_size),
        Page::Keyboard => {
            let codes: Vec<String> = xkb::split(&s.input.kb_layout, &s.input.kb_variant).iter().map(|l| l.layout.to_uppercase()).collect();
            codes.join(", ")
        }
        Page::Shortcuts => match s.shortcuts.len() {
            0 => "Open apps with a key".into(),
            1 => "1 app key".into(),
            n => format!("{n} app keys"),
        },
        Page::Pointer => {
            let mut v = vec![if s.touchpad { "Touchpad and mouse" } else { "Mouse" }.to_string()];
            if s.touchpad && s.input.tap_to_click {
                v.push("tap to click".into());
            }
            v.join(" · ")
        }
        Page::Display => {
            let night = match s.night.mode {
                light::Mode::Off => "night light off".to_string(),
                _ => format!("night light {}K", s.night.temperature),
            };
            match s.screens.iter().find_map(|x| x.percent()) {
                Some(p) => format!("{p}% · {night}"),
                None => night,
            }
        }
        Page::Apps => {
            let set = s.apps.iter().filter(|c| c.current.is_some()).count();
            format!("{set} of {} set", s.apps.len())
        }
        Page::Network => match &s.network {
            Err(_) => "No NetworkManager".into(),
            Ok(n) => match n.connections.first() {
                None => "Not connected".into(),
                Some(c) => {
                    let ip = c.ip4.first().or(c.ip6.first()).map_or("no address", String::as_str);
                    format!("{ip} · {}", if c.own_dns.is_empty() { "automatic DNS" } else { "own DNS" })
                }
            },
        },
    }
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    ui.spacing_mut().item_spacing.y = 2.0;
    let pages = app.pages();
    // At the smallest window size the rows shrink, so the last page stays in view.
    let h = ((ui.available_height() + 2.0) / pages.len() as f32 - 2.0).min(54.0);
    for (n, page) in pages.into_iter().enumerate() {
        let on = app.page == page;
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(format!("Ctrl+{}", n + 1));
        let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
        let p = ui.painter().clone();
        if on {
            p.rect_filled(rect, CornerRadius::same(8), t.overlay);
        } else if hover > 0.0 {
            p.rect_filled(rect, CornerRadius::same(8), t.overlay.gamma_multiply(0.6 * hover));
        }
        let tile = eframe::egui::Rect::from_center_size(pos2(rect.min.x + 26.0, rect.center().y), vec2(30.0, 30.0));
        let (fill, ink) = if on { (Theme::tint(t.iris, 0.18), t.iris) } else { (t.overlay, t.subtle) };
        p.rect_filled(tile, CornerRadius::same(8), fill);
        parts::icon(&p, tile.center(), page.icon(), 16.0, ink);
        let x = tile.max.x + 12.0;
        let w = rect.max.x - x - 8.0;
        parts::text(&p, pos2(x, rect.center().y - 9.0), Align2::LEFT_CENTER, page.label(), W::SemiBold, 13.0, if on { t.text } else { t.subtle });
        if let Some(s) = &app.snap {
            let mut g = wrapped(ui, &summary(page, s), W::Medium, 11.0, t.muted, f32::INFINITY);
            if g.size().x > w {
                let mut job = eframe::egui::text::LayoutJob::single_section(summary(page, s), eframe::egui::TextFormat {
                    font_id: crate::theme::font(W::Medium, 11.0),
                    color: t.muted,
                    ..Default::default()
                });
                job.wrap = eframe::egui::text::TextWrapping::truncate_at_width(w);
                g = p.layout_job(job);
            }
            p.galley(pos2(x, rect.center().y + 2.0), g, t.muted);
        }
        if resp.clicked() {
            app.page = page;
            app.popup = None;
        }
    }
}

const TAB_COLS: usize = 3;
const TAB_H: f32 = 32.0;

pub fn tabs_height(app: &App) -> f32 {
    let rows = app.pages().len().div_ceil(TAB_COLS) as f32;
    rows * (TAB_H + 2.0) - 2.0
}

/// The pages in three columns, for a narrow window. They leave out the current values.
pub fn tabs(ui: &mut Ui, t: &Theme, app: &mut App) {
    let area = ui.available_rect_before_wrap();
    let w = (area.width() - 2.0 * (TAB_COLS - 1) as f32) / TAB_COLS as f32;
    for (n, page) in app.pages().into_iter().enumerate() {
        let at = vec2((n % TAB_COLS) as f32 * (w + 2.0), (n / TAB_COLS) as f32 * (TAB_H + 2.0));
        let rect = eframe::egui::Rect::from_min_size(area.min + at, vec2(w, TAB_H));
        let on = app.page == page;
        let resp = ui.interact(rect, ui.scope_id().with(page.key()), Sense::click());
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(format!("Ctrl+{}", n + 1));
        let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(8), t.overlay.gamma_multiply(if on { 1.0 } else { 0.6 * hover }));
        parts::icon(p, pos2(rect.min.x + 18.0, rect.center().y), page.icon(), 15.0, if on { t.iris } else { t.subtle });
        let c = if on { t.text } else { t.subtle };
        // "Mouse and touchpad" is "Mouse" here.
        let label = page.label().split(" and ").next().unwrap_or_default();
        let g = layout::cut(p, label, W::SemiBold, 12.5, c, w - 40.0);
        p.galley(Align2::LEFT_CENTER.anchor_size(pos2(rect.min.x + 34.0, rect.center().y), g.size()).min, g, c);
        if resp.clicked() {
            app.page = page;
            app.popup = None;
        }
    }
}
