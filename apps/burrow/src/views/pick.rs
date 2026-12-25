//! The bottom bar of the picker: what is picked or the name to save as, the app's filters and choices, and the buttons.

use eframe::egui::{
    self, Align, Align2, CornerRadius, Id, Layout, Popup, Rect, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, pos2,
    text::{CCursor, CCursorRange, LayoutJob, TextWrapping},
    vec2,
};

use crate::app::App;
use crate::pick::NAME_ID;
use crate::pick::request::Mode;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font};

/// The height of the bar. A narrow one has the text on top and the buttons under it.
pub fn height(width: f32) -> f32 {
    if width < 620.0 { 92.0 } else { 52.0 }
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    ui.painter().rect_filled(rect, CornerRadius::same(10), t.surface);
    let inner = rect.shrink2(vec2(12.0, 0.0));
    let narrow = rect.height() > 52.0;
    let (top, bottom) = if narrow { inner.shrink2(vec2(0.0, 5.0)).split_top_bottom_at_fraction(0.5) } else { (inner, inner) };
    if narrow {
        let mut row = ui.new_child(UiBuilder::new().max_rect(top).layout(Layout::right_to_left(Align::Center)));
        choices(&mut row, t, app);
        name_or_summary(&mut row, t, app);
    }
    let mut child = ui.new_child(UiBuilder::new().max_rect(bottom).layout(Layout::right_to_left(Align::Center)));
    let ui = &mut child;
    ui.spacing_mut().item_spacing.x = 8.0;
    let ctx = ui.ctx().clone();
    let Some(p) = &app.pick else { return };
    let (accept, mode) = (p.accept_label().to_string(), p.req.mode);
    let hint = if mode.picks_folder() { "Ctrl Enter" } else { "Enter" };
    if parts::button(ui, t, &accept, Btn::Primary, Some(Icon::Check), Some(&parts::key_hint(hint))).clicked() {
        app.pick_accept(&ctx);
    }
    if parts::button(ui, t, "Cancel", Btn::Ghost, None, Some("Esc")).clicked() {
        app.pick_cancel(&ctx);
    }
    filters(ui, t, app, if narrow { 20 } else { 34 });
    if !narrow {
        choices(ui, t, app);
        name_or_summary(ui, t, app);
    }
}

/// The name to save as, or what is picked, in the room that is left.
fn name_or_summary(ui: &mut Ui, t: &Theme, app: &mut App) {
    let left = ui.available_rect_before_wrap();
    let left = Rect::from_min_max(left.min, pos2(left.max.x - 8.0, left.max.y));
    if app.pick.as_ref().is_some_and(|p| p.req.mode == Mode::Save) {
        name_field(ui, t, app, left);
    } else {
        line(ui, t, left, &app.pick_summary());
    }
}

/// One line of text, cut at the end when it is too long.
fn line(ui: &Ui, t: &Theme, r: Rect, s: &str) {
    let mut job = LayoutJob::single_section(s.to_string(), egui::TextFormat { font_id: font(W::SemiBold, 13.0), color: t.text, ..Default::default() });
    job.wrap = TextWrapping::truncate_at_width((r.width() - 6.0).max(0.0));
    let g = ui.painter().layout_job(job);
    ui.painter().galley(pos2(r.min.x + 6.0, r.center().y - g.size().y / 2.0), g, t.text);
}

/// A button that shows the current option and opens the list of all. Returns the option that was picked.
fn dropdown(ui: &mut Ui, t: &Theme, label: &str, options: &[String], on: usize, max: usize) -> Option<usize> {
    let short: String = if label.chars().count() > max { label.chars().take(max - 2).chain("...".chars()).collect() } else { label.into() };
    // Two spaces keep room for the arrow. Geist has no arrow glyph, so the arrow is drawn.
    let resp = parts::button(ui, t, &short, Btn::Secondary, None, Some("  "));
    parts::icon(ui.painter(), pos2(resp.rect.max.x - 18.0, resp.rect.center().y), Icon::Down, 12.0, t.text.gamma_multiply(0.7));
    let mut picked = None;
    Popup::menu(&resp).frame(parts::float_frame(t).inner_margin(6)).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (i, o) in options.iter().enumerate() {
            let w = (parts::text_size(ui.painter(), o, W::Medium, 13.0).x + 60.0).clamp(220.0, 420.0);
            let ic = if i == on { Icon::Check } else { Icon::File };
            if parts::menu_item(ui, t, ic, o, None, false, w).clicked() {
                picked = Some(i);
                ui.close();
            }
        }
    });
    picked
}

fn filters(ui: &mut Ui, t: &Theme, app: &mut App, max: usize) {
    let Some(p) = &app.pick else { return };
    // A folder pick shows no files, so a file filter has nothing to do.
    if p.req.filters.is_empty() || p.req.mode.picks_folder() {
        return;
    }
    let names: Vec<String> = p.req.filters.iter().map(|f| f.name.clone()).collect();
    let on = p.req.filter;
    if let [one] = names.as_slice() {
        let (r, _) = ui.allocate_exact_size(vec2(parts::text_size(ui.painter(), one, W::Medium, 12.0).x.min(220.0), 20.0), Sense::hover());
        parts::text(&ui.painter().with_clip_rect(r), r.left_center(), Align2::LEFT_CENTER, one, W::Medium, 12.0, t.muted);
    } else if let Some(i) = dropdown(ui, t, &names[on], &names, on, max) {
        app.set_pick_filter(i);
    }
}

fn choices(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(p) = &mut app.pick else { return };
    for c in p.req.choices.iter_mut().rev() {
        if c.options.is_empty() {
            let on = c.value == "true";
            let mut now = on;
            let label = egui::RichText::new(&c.label).font(font(W::Medium, 12.0)).color(t.subtle);
            ui.checkbox(&mut now, label);
            if now != on {
                c.value = now.to_string();
            }
            continue;
        }
        let names: Vec<String> = c.options.iter().map(|(_, l)| l.clone()).collect();
        let on = c.options.iter().position(|(id, _)| *id == c.value).unwrap_or(0);
        let resp = ui.push_id(&c.id, |ui| dropdown(ui, t, &format!("{}: {}", c.label, names[on]), &names, on, 34)).inner;
        if let Some(i) = resp {
            c.value = c.options[i].0.clone();
        }
    }
}

fn name_field(ui: &mut Ui, t: &Theme, app: &mut App, left: Rect) {
    let id = Id::unique(NAME_ID);
    let rect = Rect::from_center_size(left.center(), vec2(left.width(), 32.0));
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    let painter = ui.painter().clone();
    let stroke = if focused { Stroke::new(1.5, t.iris) } else { Stroke::new(1.0, t.hl_med) };
    painter.rect(rect, CornerRadius::same(8), t.base, stroke, StrokeKind::Inside);
    let l = parts::text(&painter, pos2(rect.min.x + 12.0, rect.center().y), Align2::LEFT_CENTER, "Name", W::SemiBold, 12.0, t.muted);
    let inner = Rect::from_min_max(pos2(l.max.x + 10.0, rect.min.y + 1.0), pos2(rect.max.x - 10.0, rect.max.y - 1.0));
    let Some(p) = &mut app.pick else { return };
    let edit = TextEdit::singleline(&mut p.name)
        .id(id)
        .frame(egui::Frame::NONE)
        .font(font(W::SemiBold, 13.0))
        .text_color(t.text)
        .align(Align2::LEFT_CENTER)
        .desired_width(inner.width());
    let resp = ui.put(inner, edit);
    if std::mem::take(&mut p.focus_name) {
        resp.request_focus();
        // Typing replaces the name and keeps the extension.
        let stem = match p.name.rfind('.') {
            Some(i) if i > 0 => p.name[..i].chars().count(),
            _ => p.name.chars().count(),
        };
        let mut s = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
        s.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(stem))));
        s.store(ui.ctx(), id);
    }
}
