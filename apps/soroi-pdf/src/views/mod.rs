pub mod list;
pub mod settings;
pub mod viewer;

use eframe::egui::{
    self, Align2, CornerRadius, CursorIcon, Frame, Id, Key, Margin, Modifiers, Order, Rect, Sense, TextEdit, Ui, UiBuilder,
    Vec2, pos2, vec2,
};

use crate::app::{App, Ask, Origin, SyncStatus, Then, Tool};
use crate::files::Purpose;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font, layout};

pub const TOP_H: f32 = 52.0;
pub const SHOW: &str = if cfg!(target_os = "macos") { "Show in Finder" } else { "Show in Files" };
pub const SAVE_AND_SHOW: &str = if cfg!(target_os = "macos") { "Save in Downloads and show in Finder" } else { "Save in Downloads and show in Files" };

/// One line about sync, for the top bar and Settings.
pub fn sync_line(app: &App) -> String {
    match &app.sync_status {
        SyncStatus::Off => "Saved on this computer".into(),
        SyncStatus::Syncing => "Syncing…".into(),
        SyncStatus::Done(at) => {
            let s = at.elapsed().as_secs();
            if s < 60 { "Synced just now".into() } else { format!("Synced {} min ago", s / 60) }
        }
        SyncStatus::Failed(e) => format!("Not synced: {e}"),
    }
}

pub fn shell(ui: &mut Ui, t: &Theme, app: &mut App) {
    let full = ui.max_rect();
    ui.painter().rect_filled(full, 0.0, t.base);
    let top = Rect::from_min_size(full.min, vec2(full.width(), TOP_H));
    let body = Rect::from_min_max(pos2(full.min.x, top.max.y), full.max);
    ui.painter().rect_filled(top, 0.0, t.surface);
    ui.scope_builder(UiBuilder::new().max_rect(top), |ui| top_bar(ui, t, app));
    ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
        if let Err(e) = &app.engine {
            let e = e.clone();
            message(ui, t, Icon::X, "PDF cannot start", &e);
        } else if app.doc.is_some() {
            viewer::show(ui, t, app);
        } else {
            list::show(ui, t, app);
        }
    });
}

/// A centered icon, title and line, for empty and failed states.
pub fn message(ui: &mut Ui, t: &Theme, ic: Icon, title: &str, line: &str) {
    let c = ui.max_rect().center();
    let p = ui.painter();
    parts::icon(p, c - vec2(0.0, 34.0), ic, 26.0, t.muted);
    parts::text(p, c, Align2::CENTER_CENTER, title, W::SemiBold, 15.0, t.text);
    let width = 460.0f32.min(ui.max_rect().width() - 48.0);
    let galley = ui.fonts_mut(|f| f.layout(line.to_string(), font(W::Regular, 13.0), t.subtle, width));
    let at = pos2(c.x - galley.size().x / 2.0, c.y + 16.0);
    ui.painter().galley(at, galley, t.subtle);
}

fn top_bar(ui: &mut Ui, t: &Theme, app: &mut App) {
    let r = ui.max_rect();
    let p = ui.painter().clone();
    let mark = Rect::from_center_size(pos2(r.min.x + 32.0, r.center().y), vec2(24.0, 24.0));
    parts::brand(&p, mark);
    let name = parts::text(&p, pos2(mark.max.x + 10.0, r.center().y), Align2::LEFT_CENTER, "PDF", W::SemiBold, 15.0, t.text);
    let home = Rect::from_min_max(pos2(mark.min.x - 4.0, r.min.y + 8.0), pos2(name.max.x + 4.0, r.max.y - 8.0));
    let resp = ui.interact(home, Id::unique("home"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let narrow = r.width() < 700.0;
    let mut right_edge = r.max.x - 32.0;
    let gear = Rect::from_center_size(pos2(right_edge, r.center().y), vec2(29.0, 29.0));
    let open = ui.scope_builder(UiBuilder::new().max_rect(gear), |ui| parts::icon_button(ui, t, Icon::Gear, app.settings_open)).inner;
    if open.on_hover_text("Settings").clicked() {
        app.settings_open = true;
    }
    right_edge = gear.min.x - 8.0;
    if let Some(url) = app.viewer_url() {
        let area = Rect::from_min_max(pos2(right_edge - 200.0, r.min.y + 10.0), pos2(right_edge, r.max.y - 10.0));
        let b = ui
            .scope_builder(UiBuilder::new().max_rect(area).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
                if narrow {
                    return parts::icon_button(ui, t, Icon::Open, false);
                }
                parts::button(ui, t, "Open in browser", Btn::Ghost, Some(Icon::Open), None)
            })
            .inner;
        if b.on_hover_text("Opens this PDF in Soroi PDF on the web").clicked() {
            crate::signin::open_url(&url);
        }
        right_edge -= if narrow { 41.0 } else { parts::text_size(&p, "Open in browser", W::SemiBold, 12.0).x + 56.0 + 12.0 };
    }
    let failed = matches!(app.sync_status, SyncStatus::Failed(_));
    let line = sync_line(app);
    let color = if failed { t.readable(t.love, t.surface) } else { t.muted };
    // A narrow window keeps the row for the name of the PDF. Settings has the sync line too.
    let room = match narrow && app.doc.is_some() {
        true if failed => 130.0,
        true => 0.0,
        false => right_edge - name.max.x - 28.0,
    };
    let mut status = Rect::from_min_size(pos2(right_edge, r.center().y), Vec2::ZERO);
    if room > 0.0 {
        let g = layout::cut(&p, &line, W::Medium, 12.0, color, room);
        status = Align2::RIGHT_CENTER.anchor_size(status.min, g.size());
        p.galley(status.min, g, color);
    }
    let Some(doc) = &app.doc else { return };
    resp.clone().on_hover_text("All PDFs");
    let dirty = doc.dirty();
    let library = match &doc.origin {
        Origin::Library(id) => Some(id.clone()),
        Origin::File(_) => None,
    };
    let path = match &doc.origin {
        Origin::File(p) => Some(p.display().to_string()),
        Origin::Library(_) => None,
    };
    if resp.clicked() {
        app.guard(Then::Close);
        return;
    }
    parts::text(&p, pos2(name.max.x + 14.0, r.center().y), Align2::LEFT_CENTER, "/", W::Regular, 15.0, t.muted);
    let left = name.max.x + 28.0;
    let tag_w = if dirty { 84.0 } else { 0.0 };
    let room = (status.min.x - 24.0 - left - tag_w).max(80.0);
    let width = room.min(420.0);
    let title_rect = Rect::from_min_size(pos2(left, r.center().y - 15.0), vec2(width, 30.0));
    let mut title_end = left;
    if let Some(id) = library {
        let editing = app.renaming.as_ref().is_some_and(|(i, _)| *i == id);
        if !editing {
            let current = app.lib.get(&id).map_or(String::new(), |e| e.name.clone());
            app.renaming = Some((id.clone(), current));
        }
        let mut done = None;
        if let Some((_, text)) = &mut app.renaming {
            let out = ui.put(
                title_rect,
                TextEdit::singleline(text)
                    .id(Id::unique("pdf-title"))
                    .frame(Frame::NONE)
                    .font(font(W::Medium, 15.0))
                    .text_color(t.text)
                    .align(Align2::LEFT_CENTER)
                    .char_limit(200)
                    .desired_width(title_rect.width()),
            );
            let w = parts::text_size(&p, text, W::Medium, 15.0).x;
            title_end = left + w.min(width);
            if out.lost_focus() {
                done = Some(text.clone());
            }
            out.on_hover_text("Rename");
        }
        if let Some(name) = done {
            app.rename_entry(&id, &name);
            app.renaming = None;
        }
    } else {
        let shown = app.doc.as_ref().map_or(String::new(), |d| d.name.clone());
        let shown = layout::cut(&p, &shown, W::Medium, 15.0, t.text, room);
        let r2 = Align2::LEFT_CENTER.anchor_size(title_rect.left_center(), shown.size());
        p.galley(r2.min, shown, t.text);
        title_end = r2.max.x;
        if let Some(path) = path {
            ui.interact(r2, Id::unique("pdf-path"), Sense::hover()).on_hover_text(path);
        }
    }
    if dirty {
        parts::tag(&p, t, pos2(title_end + 12.0, r.center().y), "Not saved", t.gold, false);
    }
}

/// A thin vertical gap between toolbar groups.
pub fn separator(ui: &mut Ui, t: &Theme) {
    let (r, _) = ui.allocate_exact_size(vec2(9.0, 20.0), Sense::hover());
    ui.painter().line_segment([r.center_top(), r.center_bottom()], egui::Stroke::new(1.0, t.hl_med));
}

pub fn toast(ctx: &egui::Context, t: &Theme, ok: bool, text: &str, alpha: f32) {
    egui::Area::new(Id::unique("toast"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -40.0))
        .interactable(false)
        .show(ctx, |ui| {
            ui.set_opacity(alpha);
            ui.set_max_width(ctx.content_rect().width() - 24.0);
            Frame::NONE.fill(t.overlay).corner_radius(10).shadow(t.shadow_sm()).inner_margin(Margin { left: 14, right: 16, top: 10, bottom: 10 }).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                    let (ic, c) = if ok { (Icon::Check, t.foam) } else { (Icon::X, t.love) };
                    parts::icon(ui.painter(), r.center(), ic, 15.0, c);
                    ui.add(egui::Label::new(egui::RichText::new(text).font(font(W::Medium, 13.0)).color(t.text)).wrap());
                });
            });
        });
}

/// A full-width primary button.
pub fn wide_button(ui: &mut Ui, t: &Theme, label: &str, width: f32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(width, 36.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let fill = if resp.hovered() { t.iris.lerp_to_gamma(t.text, 0.12) } else { t.iris };
    ui.painter().rect_filled(r, CornerRadius::same(8), fill);
    parts::text(ui.painter(), r.center(), Align2::CENTER_CENTER, label, W::SemiBold, 13.0, t.on_accent(t.iris));
    resp
}

/// The open question, as a dialog over a shade. Escape cancels it.
pub fn ask(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let Some(q) = app.ask.clone() else { return };
    let screen = ctx.content_rect();
    egui::Area::new(Id::unique("ask-shade")).order(Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        let (r, _) = ui.allocate_exact_size(screen.size(), Sense::click());
        ui.painter().rect_filled(r, 0.0, t.shade(if t.dark { 120 } else { 60 }));
    });
    let (title, line) = match &q {
        Ask::Unsaved(_) => {
            let name = app.doc.as_ref().map_or(String::new(), |d| d.name.clone());
            (format!("Save the changes to {name}?"), "Your marks, form values and page changes are lost if you do not save them.".to_string())
        }
        Ask::Delete(id) => {
            let name = app.lib.get(id).map_or(String::new(), |e| e.name.clone());
            let synced = app.lib.get(id).is_some_and(|e| e.base.is_some());
            let line = if synced { "It goes from this computer and from Soroi." } else { "It goes from this computer. This cannot be undone." };
            (format!("Delete {name}?"), line.to_string())
        }
    };
    let mut answer: Option<u8> = None;
    let w = 420.0_f32.min(screen.width() - 32.0);
    egui::Area::new(Id::unique("ask")).order(Order::Tooltip).fixed_pos(pos2(screen.center().x - w / 2.0, screen.min.y + 140.0)).show(ctx, |ui| {
        Frame::NONE.fill(t.surface).corner_radius(12).shadow(t.shadow()).inner_margin(22).show(ui, |ui| {
            ui.set_width(w - 44.0);
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            ui.label(egui::RichText::new(&title).font(font(W::SemiBold, 16.0)).color(t.text));
            ui.label(egui::RichText::new(&line).font(font(W::Regular, 13.0)).color(t.subtle));
            ui.add_space(8.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| match q {
                Ask::Unsaved(_) => {
                    if parts::button(ui, t, "Save", Btn::Primary, None, None).clicked() {
                        answer = Some(1);
                    }
                    if parts::button(ui, t, "Don't save", Btn::Secondary, None, None).clicked() {
                        answer = Some(2);
                    }
                    if parts::button(ui, t, "Cancel", Btn::Ghost, None, None).clicked() {
                        answer = Some(0);
                    }
                }
                Ask::Delete(_) => {
                    if parts::button(ui, t, "Delete", Btn::Primary, Some(Icon::Trash), None).clicked() {
                        answer = Some(1);
                    }
                    if parts::button(ui, t, "Cancel", Btn::Ghost, None, None).clicked() {
                        answer = Some(0);
                    }
                }
            });
        });
    });
    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        answer = Some(0);
    }
    let Some(a) = answer else { return };
    app.ask = None;
    match (q, a) {
        (Ask::Unsaved(then), 1) => app.save_then(then),
        (Ask::Unsaved(then), 2) => {
            app.forget_changes();
            app.run_then(then);
        }
        (Ask::Delete(id), 1) => app.delete_entry(&id),
        _ => {}
    }
}

fn pressed(ctx: &egui::Context, mods: Modifiers, key: Key) -> bool {
    ctx.input_mut(|i| i.consume_key(mods, key))
}

/// App-wide keys. Keys without Ctrl only count when no text field has the focus.
pub fn keys(ctx: &egui::Context, app: &mut App) {
    if app.ask.is_some() || app.settings_open {
        return;
    }
    let cmd = Modifiers::COMMAND;
    let shift_cmd = Modifiers::COMMAND | Modifiers::SHIFT;
    if pressed(ctx, cmd, Key::O) {
        app.pick_file(ctx, Purpose::Open);
    }
    if app.doc.is_none() {
        return;
    }
    let typing = ctx.memory(|m| m.focused().is_some());
    if pressed(ctx, shift_cmd, Key::S) {
        app.save_as_new();
    }
    if pressed(ctx, cmd, Key::S) {
        app.save();
    }
    if pressed(ctx, cmd, Key::P) {
        app.print();
    }
    if pressed(ctx, cmd, Key::F)
        && let Some(d) = &mut app.doc
    {
        d.search.open = true;
        d.search.focus = true;
    }
    if pressed(ctx, shift_cmd, Key::Z) || pressed(ctx, cmd, Key::Y) {
        app.redo();
    }
    if !typing && pressed(ctx, cmd, Key::Z) {
        app.undo();
    }
    if pressed(ctx, cmd, Key::Plus) || pressed(ctx, cmd, Key::Equals) {
        viewer::zoom_by(app, 1.2);
    }
    if pressed(ctx, cmd, Key::Minus) {
        viewer::zoom_by(app, 1.0 / 1.2);
    }
    if pressed(ctx, cmd, Key::Num0)
        && let Some(d) = &mut app.doc
    {
        d.fit = true;
    }
    let copy = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)));
    if copy && !typing {
        app.copy_selection(ctx);
    }
    if typing {
        return;
    }
    let none = Modifiers::NONE;
    if (pressed(ctx, none, Key::Delete) || pressed(ctx, none, Key::Backspace))
        && let Some(id) = app.doc.as_ref().and_then(|d| d.picked)
    {
        app.delete_markup(id);
    }
    if pressed(ctx, none, Key::Escape)
        && let Some(d) = &mut app.doc
    {
        if d.search.open {
            d.search.open = false;
        } else if d.sel.is_some() || d.picked.is_some() || !d.selected.is_empty() {
            d.sel = None;
            d.picked = None;
            d.selected.clear();
        } else {
            d.tool = Tool::Select;
        }
    }
    let step = if pressed(ctx, none, Key::PageDown) {
        1
    } else if pressed(ctx, none, Key::PageUp) {
        -1
    } else {
        0
    };
    if let Some(d) = &mut app.doc
        && step != 0
    {
        let n = d.plan().pages.len();
        let to = (d.current as isize + step).clamp(0, n.saturating_sub(1) as isize) as usize;
        d.current = to;
        d.scroll_to = Some(to);
    }
    if let Some(d) = &mut app.doc {
        for (k, tool) in [(Key::V, Tool::Select), (Key::H, Tool::Highlight), (Key::D, Tool::Draw), (Key::T, Tool::Text), (Key::N, Tool::Note)] {
            if !d.locked && pressed(ctx, none, k) {
                d.tool = tool;
            }
        }
    }
}
