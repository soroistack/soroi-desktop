use eframe::egui::{
    self, Align, Align2, CornerRadius, CursorIcon, Layout, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2,
};
use soroi_desktop_keys as keys;

use super::apps::app_icon;
use super::{NARROW_ROW, page_head, para, section, wrapped};
use crate::app::{App, Popup};
use crate::draft::{Draft, MODS};
use crate::state::Snapshot;
use crate::sys::shortcuts::{self, Bind, Shortcut};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font};
use crate::worker::Change;

/// What a click on the page asks for.
enum Act {
    Edit(usize),
    Remove(usize),
    Save,
    Cancel,
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    page_head(ui, t, "Shortcuts", "Keys that open your apps. Saved in ~/.config/hypr/tailor.lua.");
    let Some(s) = app.snap.clone() else { return };
    let mut act = None;

    section(ui, t, "Your shortcuts", None);
    if s.shortcuts.is_empty() && app.draft.is_none() {
        para(ui, t, "No shortcuts yet. Add one, pick an app, then press the key that opens it.");
    }
    for (i, sc) in s.shortcuts.iter().enumerate() {
        if app.draft.as_ref().is_some_and(|d| d.index == Some(i)) {
            editor(ui, t, app, &s, &mut act);
        } else {
            own_row(ui, t, app, &s, i, sc, &mut act);
        }
        ui.add_space(6.0);
    }
    if app.draft.as_ref().is_some_and(|d| d.index.is_none()) {
        editor(ui, t, app, &s, &mut act);
        ui.add_space(6.0);
    }
    if app.draft.is_none() {
        ui.add_space(2.0);
        let kind = Popup::Launch(None);
        let open = app.popup.as_ref().is_some_and(|(p, _)| *p == kind);
        let add = parts::button(ui, t, "Add a shortcut", if open { Btn::Primary } else { Btn::Secondary }, Some(Icon::Plus));
        if add.clicked() {
            app.open_popup(kind, add.rect);
        }
    }

    let rest: Vec<&Bind> = s.binds.iter().filter(|b| b.runs_command && !s.shortcuts.iter().any(|x| x.norm() == b.keys)).collect();
    if !rest.is_empty() {
        section(ui, t, "From your Hyprland config", Some("Replace gives the key to another app"));
        for b in rest {
            config_row(ui, t, app, &s, b);
            ui.add_space(4.0);
        }
    }

    match act {
        Some(Act::Edit(i)) => {
            let sc = &s.shortcuts[i];
            app.popup = None;
            app.draft = Some(Draft::edit(i, sc));
        }
        Some(Act::Remove(i)) => {
            app.draft = None;
            app.change(
                |x| {
                    x.shortcuts.remove(i);
                },
                Change::Shortcuts,
            );
        }
        Some(Act::Save) => save(app),
        Some(Act::Cancel) => app.draft = None,
        None => {}
    }
}

/// Saves the draft. Another Tailor shortcut on the same key goes away.
pub fn save(app: &mut App) {
    let Some(s) = &app.snap else { return };
    let Some(d) = app.draft.take() else { return };
    let Some(next) = d.shortcut(&s.binds) else { return };
    let mut list = s.shortcuts.clone();
    match d.index {
        Some(i) if i < list.len() => list[i] = next.clone(),
        _ => list.push(next.clone()),
    }
    let norm = next.norm();
    list.retain(|x| x.norm() != norm || *x == next);
    app.change(|x| x.shortcuts = list, Change::Shortcuts);
}

fn own_row(ui: &mut Ui, t: &Theme, app: &mut App, s: &Snapshot, i: usize, sc: &Shortcut, act: &mut Option<Act>) {
    // In a narrow window the key and the buttons go under the name.
    let narrow = ui.available_width() < NARROW_ROW;
    let (full, _) = ui.allocate_exact_size(vec2(ui.available_width(), if narrow { 94.0 } else { 56.0 }), Sense::hover());
    let r = Rect::from_min_size(full.min, vec2(full.width(), 56.0));
    let p = ui.painter().clone();
    p.rect_filled(full, CornerRadius::same(8), t.overlay);
    let found = s.installed.iter().find(|a| a.id == sc.app);
    let name = found.map_or_else(|| sc.app.trim_end_matches(".desktop").to_string(), |a| a.name.clone());
    let icon_r = Rect::from_center_size(pos2(r.min.x + 30.0, r.center().y), vec2(30.0, 30.0));
    app_icon(ui, t, app, icon_r, Some((found.map_or("", |a| a.icon.as_str()), &name)));

    let norm = sc.norm();
    let other = s.binds.iter().find(|b| b.keys == norm);
    let (note, color) = match other {
        _ if found.is_none() => ("This app is not installed".to_string(), t.love),
        Some(b) if sc.replaces => (format!("Replaces {}", what(s, b)), t.muted),
        Some(b) => (format!("The same key also runs {}", what(s, b)), t.gold),
        None => (sc.command.clone(), t.muted),
    };
    let color = t.readable(color, t.overlay);
    let tools = Rect::from_min_max(pos2(r.max.x - 136.0, full.max.y - if narrow { 48.0 } else { 56.0 }), full.max);
    let mut left = caps(ui, t, pos2(tools.min.x - 10.0, tools.center().y), &keys::parts(&sc.keys), true);
    if narrow {
        left = r.max.x;
    }
    let x = r.min.x + 56.0;
    line(&p, pos2(x, r.center().y - 9.0), &name, W::SemiBold, 13.0, t.text, left - x - 12.0);
    line(&p, pos2(x, r.center().y + 9.0), &note, W::Medium, 11.0, color, left - x - 12.0);
    ui.scope_builder(UiBuilder::new().max_rect(tools).layout(Layout::right_to_left(Align::Center)), |ui| {
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.x = 4.0;
        if parts::small_icon_button(ui, t, Icon::X, false, 28.0).on_hover_text("Remove").clicked() {
            *act = Some(Act::Remove(i));
        }
        if parts::button(ui, t, "Change key", Btn::Secondary, None).clicked() {
            *act = Some(Act::Edit(i));
        }
    });
}

fn config_row(ui: &mut Ui, t: &Theme, app: &mut App, s: &Snapshot, b: &Bind) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(r, CornerRadius::same(8), t.overlay.gamma_multiply(0.55));
    let found = shortcuts::app_of(&s.installed, &b.action);
    let icon_r = Rect::from_center_size(pos2(r.min.x + 30.0, r.center().y), vec2(24.0, 24.0));
    match found {
        Some(a) => app_icon(ui, t, app, icon_r, Some((&a.icon, &a.name))),
        None => parts::icon(&p, icon_r.center(), Icon::Prompt, 18.0, t.muted),
    }
    let tools = Rect::from_min_max(pos2(r.max.x - 96.0, r.min.y), r.max);
    let left = caps(ui, t, pos2(tools.min.x - 6.0, r.center().y), &keys::parts(&b.keys), false);
    let x = r.min.x + 56.0;
    let action = b.action.replace('\n', " ");
    match found {
        Some(a) => {
            line(&p, pos2(x, r.center().y - 8.0), &a.name, W::SemiBold, 12.5, t.subtle, left - x - 12.0);
            line(&p, pos2(x, r.center().y + 8.0), &action, W::Mono, 10.5, t.muted, left - x - 12.0);
        }
        None => line(&p, pos2(x, r.center().y), &action, W::Mono, 11.0, t.subtle, left - x - 12.0),
    }
    ui.scope_builder(UiBuilder::new().max_rect(tools).layout(Layout::right_to_left(Align::Center)), |ui| {
        ui.add_space(10.0);
        let kind = Popup::Launch(Some(b.keys.clone()));
        let open = app.popup.as_ref().is_some_and(|(p, _)| *p == kind);
        let resp = parts::button(ui, t, "Replace", if open { Btn::Primary } else { Btn::Secondary }, None);
        if resp.clicked() {
            app.draft = None;
            app.open_popup(kind, resp.rect);
        }
    });
}

/// The card that records a key for the draft's app.
fn editor(ui: &mut Ui, t: &Theme, app: &mut App, s: &Snapshot, act: &mut Option<Act>) {
    let Some(mut d) = app.draft.clone() else { return };
    let found = s.installed.iter().find(|a| a.id == d.app).cloned();
    let name = found.as_ref().map_or_else(|| d.app.trim_end_matches(".desktop").to_string(), |a| a.name.clone());
    let problem = d.problem();
    let taken = d.norm().and_then(|n| taken_by(s, &n, d.index));
    let (note, color) = match (&problem, &taken) {
        (Some(p), _) => (p.to_string(), if d.key.is_some() { t.gold } else { t.muted }),
        (None, Some(what)) => (format!("This key runs {what} now. Replace gives it to {name}."), t.gold),
        (None, None) => (format!("Free. It opens {name}."), t.foam),
    };
    let color = t.readable(color, t.overlay);
    let width = ui.available_width();
    // In a narrow window the keys go under the name, and the buttons under the note.
    let narrow = width < NARROW_ROW;
    let (keys_y, foot_h) = if narrow { (44.0, 40.0) } else { (0.0, 0.0) };
    let note_g = wrapped(ui, &note, W::Medium, 12.0, color, width - if narrow { 40.0 } else { 260.0 });
    let h = 110.0 + keys_y + foot_h + (note_g.size().y - 16.0).max(0.0);
    let (r, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    let p = ui.painter().clone();
    p.rect(r, CornerRadius::same(8), t.overlay, Stroke::new(1.5, t.iris), StrokeKind::Inside);
    if std::mem::take(&mut d.fresh) {
        ui.scroll_to_rect(r.expand(12.0), None);
    }
    let icon_r = Rect::from_center_size(pos2(r.min.x + 30.0, r.min.y + 32.0), vec2(30.0, 30.0));
    app_icon(ui, t, app, icon_r, Some((found.as_ref().map_or("", |a| a.icon.as_str()), &name)));
    let pick_x = if narrow { r.min.x + 16.0 } else { (r.min.x + 200.0).min(r.max.x - 364.0) };
    let pick = Rect::from_min_max(pos2(pick_x, r.min.y + 12.0 + keys_y), pos2(r.max.x - 12.0, r.min.y + 52.0 + keys_y));
    let name_end = if narrow { r.max.x } else { pick_x };
    line(&p, pos2(r.min.x + 56.0, r.min.y + 32.0), &name, W::SemiBold, 13.0, t.text, name_end - r.min.x - 66.0);
    ui.scope_builder(UiBuilder::new().max_rect(pick).layout(Layout::left_to_right(Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for (i, (_, label)) in MODS.iter().enumerate() {
            if parts::chip(ui, t, label, d.mods[i]).clicked() {
                d.mods[i] = !d.mods[i];
            }
        }
        ui.add_space(4.0);
        if key_box(ui, t, &d).clicked() {
            d.listening = !d.listening;
        }
    });
    p.galley(pos2(r.min.x + 20.0, r.min.y + 76.0 + keys_y), note_g, color);
    let foot = Rect::from_min_max(pos2(r.max.x - 230.0, r.max.y - 48.0), pos2(r.max.x - 12.0, r.max.y - 8.0));
    ui.scope_builder(UiBuilder::new().max_rect(foot).layout(Layout::right_to_left(Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let label = if taken.is_some() && problem.is_none() { "Replace" } else { "Save" };
        ui.add_enabled_ui(problem.is_none(), |ui| {
            if parts::button(ui, t, label, Btn::Primary, None).clicked() {
                *act = Some(Act::Save);
            }
        });
        if parts::button(ui, t, "Cancel", Btn::Secondary, None).clicked() {
            *act = Some(Act::Cancel);
        }
    });
    app.draft = Some(d);
}

fn key_box(ui: &mut Ui, t: &Theme, d: &Draft) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(132.0, 32.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let stroke = if d.listening { Stroke::new(1.5, t.iris) } else { Stroke::new(1.0, t.hl_med) };
    p.rect(r, CornerRadius::same(8), t.base, stroke, StrokeKind::Inside);
    let (label, face, c) = match (&d.key, d.listening) {
        (_, true) => ("Press a key".to_string(), W::SemiBold, t.iris),
        (Some(k), _) => (cap_label(k), W::MonoMedium, t.text),
        (None, _) => ("Click to record".to_string(), W::Medium, t.muted),
    };
    parts::text(p, r.center(), Align2::CENTER_CENTER, &label, face, 12.5, c);
    resp.on_hover_text("Click, then press a key")
}

/// What has this key now, other than the shortcut being edited.
fn taken_by(s: &Snapshot, norm: &str, editing: Option<usize>) -> Option<String> {
    if let Some((_, o)) = s.shortcuts.iter().enumerate().find(|(i, o)| Some(*i) != editing && o.norm() == norm) {
        return Some(s.installed.iter().find(|a| a.id == o.app).map_or_else(|| o.command.clone(), |a| a.name.clone()));
    }
    // The edited shortcut already replaces this bind.
    if editing.and_then(|i| s.shortcuts.get(i)).is_some_and(|o| o.replaces && o.norm() == norm) {
        return None;
    }
    s.binds.iter().find(|b| b.keys == norm).map(|b| what(s, b))
}

fn what(s: &Snapshot, b: &Bind) -> String {
    if b.action.is_empty() {
        return "another action".into();
    }
    if let Some(a) = shortcuts::app_of(&s.installed, &b.action).filter(|_| b.runs_command) {
        return a.name.clone();
    }
    let short: String = b.action.chars().take(48).collect();
    if short.len() < b.action.len() { format!("{}…", short.trim_end()) } else { short }
}

/// "SUPER" as "Super", "e" as "E", "bracketleft" as "[".
fn cap_label(key: &str) -> String {
    match crate::draft::symbol(key) {
        Some(c) => c.to_string(),
        None => {
            let low = key.to_lowercase();
            let mut it = low.chars();
            it.next().map(|f| f.to_uppercase().collect::<String>() + it.as_str()).unwrap_or_default()
        }
    }
}

/// Key caps that end at `right`. Returns where they start.
fn caps(ui: &Ui, t: &Theme, right: egui::Pos2, parts_of: &[String], strong: bool) -> f32 {
    let p = ui.painter();
    let mut x = right.x;
    for k in parts_of.iter().rev() {
        let label = cap_label(k);
        let w = (parts::text_size(p, &label, W::MonoMedium, 11.5).x + 16.0).max(26.0);
        let r = Rect::from_min_size(pos2(x - w, right.y - 13.0), vec2(w, 26.0));
        p.rect(r, CornerRadius::same(6), if strong { t.hl_low } else { t.surface }, Stroke::new(1.0, t.hl_med), StrokeKind::Inside);
        parts::text(p, r.center(), Align2::CENTER_CENTER, &label, W::MonoMedium, 11.5, if strong { t.text } else { t.subtle });
        x -= w + 4.0;
    }
    x
}

/// One line of text, cut at `width`.
fn line(p: &egui::Painter, left_center: egui::Pos2, s: &str, w: W, size: f32, c: egui::Color32, width: f32) {
    let mut job = egui::text::LayoutJob::single_section(s.to_string(), egui::TextFormat { font_id: font(w, size), color: c, ..Default::default() });
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(20.0));
    let g = p.layout_job(job);
    p.galley(pos2(left_center.x, left_center.y - g.size().y / 2.0), g, c);
}
