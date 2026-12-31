use eframe::egui::{Align2, CornerRadius, CursorIcon, Id, Rect, Sense, Ui, UiBuilder, pos2, vec2};

use super::{GAP, copies};
use crate::app::App;
use crate::theme::parts::{Icon, cut, icon_button, text, text_size, wrapped};
use crate::theme::{Theme, W, motion};

const HEIGHT: f32 = 56.0;
const STRIP: f32 = 6.0;

/// Returns where the panes start.
pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, all: Rect) -> f32 {
    let row = Rect::from_min_size(all.min, vec2(all.width(), HEIGHT)).shrink2(vec2(GAP + 2.0, 0.0));
    let p = ui.painter().clone();

    let Some(change) = app.change() else { return all.min.y };
    let (title, description, checks) = (change.title.clone(), change.description.clone(), change.checks.clone());

    let mut nav = ui.new_child(
        UiBuilder::new().max_rect(row).layout(eframe::egui::Layout::left_to_right(eframe::egui::Align::Center)),
    );
    nav.spacing_mut().item_spacing.x = 2.0;
    if icon_button(&mut nav, t, Icon::Left, 28.0).clicked() {
        app.step(-1);
    }
    if icon_button(&mut nav, t, Icon::Right, 28.0).clicked() {
        app.step(1);
    }
    if icon_button(&mut nav, t, Icon::List, 28.0).clicked() {
        app.list_open = !app.list_open;
    }
    let (left, right) = (nav.min_rect().max.x + 12.0, row.max.x);
    let count = format!("{} of {}", app.at + 1, app.count());
    let middle = row.center().y;
    let under = if description.is_empty() { checks.join("   ") } else { description.clone() };
    let line = if under.is_empty() { middle } else { middle - 9.0 };
    let n = text(&p, pos2(left, line + 1.0), Align2::LEFT_CENTER, &count, W::Medium, 12.0, t.muted);
    let start = n.max.x + 10.0;
    let width = text_size(&p, &title, W::Bold, 16.0).x.min(right - start).max(0.0);
    let place = Rect::from_min_size(pos2(start, line - 10.0), vec2(width, 20.0));
    copies(ui, t, app, place, Id::unique("title"), "Title", &title).on_hover_text(format!("Copy {title}"));
    cut(&p, pos2(start, line), &title, W::Bold, 16.0, t.text, right - start);
    if !under.is_empty() {
        let short = under.replace('\n', " ");
        let points = checks.iter().map(|c| format!("\u{2022} {c}"));
        let whole =
            Some(description).filter(|d| !d.is_empty()).into_iter().chain(points).collect::<Vec<_>>().join("\n");
        let width = text_size(&p, &short, W::Medium, 12.5).x.min(right - left).max(0.0);
        let place = Rect::from_min_size(pos2(left, middle + 2.0), vec2(width, 18.0));
        let response = copies(ui, t, app, place, Id::unique("description"), "Description", &whole);
        cut(&p, pos2(left, middle + 11.0), &short, W::Medium, 12.5, t.subtle, right - left);
        response.on_hover_ui(|ui| {
            let g = wrapped(ui.painter(), &whole, W::Medium, 13.0, t.text, 460.0, 24);
            let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
            ui.painter().galley(r.min, g, t.text);
        });
    }
    let bottom = row.max.y;
    if app.count() < 2 {
        return bottom;
    }
    strip(ui, t, app, Rect::from_min_max(pos2(all.min.x + GAP, bottom), pos2(all.max.x - GAP, bottom + STRIP + 8.0)));
    bottom + STRIP + 10.0
}

/// One piece for each change.
fn strip(ui: &mut Ui, t: &Theme, app: &mut App, r: Rect) {
    let n = app.count();
    let gap = if r.width() / n as f32 > 12.0 { 4.0 } else { 1.0 };
    let width = (r.width() - gap * (n - 1) as f32) / n as f32;
    let mut go = None;
    for i in 0..n {
        let Some(change) = app.review.as_ref().map(|r| &r.changes[i]) else { return };
        let hit = Rect::from_min_size(pos2(r.min.x + (width + gap) * i as f32, r.min.y), vec2(width, r.height()));
        let response =
            ui.interact(hit, Id::unique(("strip", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let hover = motion::toggle(ui.ctx(), response.id.with("hover"), response.hovered());
        let current = motion::toggle(ui.ctx(), response.id.with("current"), i == app.at);
        let color = t.hl_high.lerp_to_gamma(t.text, (0.75 * current).max(0.35 * hover));
        let bar = Rect::from_center_size(hit.center(), vec2(width, STRIP - 2.0 + 2.0 * hover.max(current)));
        ui.painter().rect_filled(bar, CornerRadius::same(3), color);
        if response.on_hover_text(&change.title).clicked() {
            go = Some(i);
        }
    }
    if let Some(i) = go {
        app.go(i);
    }
}
