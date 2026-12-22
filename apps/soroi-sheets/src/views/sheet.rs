use eframe::egui::{
    self, Align, Align2, CornerRadius, CursorIcon, Frame, Id, Layout, Popup, Rect, Response, Sense, Stroke, TextEdit,
    Ui, UiBuilder, pos2, vec2,
};

use crate::app::{App, BAR_EDIT, Mode, Source};
use crate::formats::Format;
use crate::formula::format::{self, Fill, NumberFormat};
use crate::formula::refs::Axis;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font};
use crate::views::{grid, separator};

const TOOL_H: f32 = 46.0;
/// The height of the second toolbar row in a window narrower than `WRAP`.
const ROW_H: f32 = 34.0;
const WRAP: f32 = 740.0;
const BAR_H: f32 = 36.0;
const TABS_H: f32 = 38.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let r = ui.max_rect();
    let wrap = r.width() < WRAP;
    let tool = Rect::from_min_size(r.min, vec2(r.width(), if wrap { TOOL_H + ROW_H } else { TOOL_H }));
    let bar = Rect::from_min_size(pos2(r.min.x, tool.max.y), vec2(r.width(), BAR_H));
    let tabs = Rect::from_min_max(pos2(r.min.x, r.max.y - TABS_H), r.max);
    let body = Rect::from_min_max(pos2(r.min.x, bar.max.y), pos2(r.max.x, tabs.min.y));
    let p = ui.painter().clone();
    p.rect_filled(tool.union(bar), 0.0, t.base);
    p.line_segment([bar.left_top(), bar.right_top()], Stroke::new(1.0, t.hl_low));
    p.line_segment([bar.left_bottom(), bar.right_bottom()], Stroke::new(1.0, t.hl_low));
    ui.scope_builder(UiBuilder::new().max_rect(tool.shrink2(vec2(16.0, 8.0))), |ui| toolbar(ui, t, app, wrap));
    ui.scope_builder(UiBuilder::new().max_rect(bar), |ui| formula_bar(ui, t, app));
    ui.scope_builder(UiBuilder::new().max_rect(body), |ui| grid::show(ui, t, app));
    p.rect_filled(tabs, 0.0, t.base);
    p.line_segment([tabs.left_top(), tabs.right_top()], Stroke::new(1.0, t.hl_low));
    ui.scope_builder(UiBuilder::new().max_rect(tabs), |ui| tab_bar(ui, t, app));
}

fn tool(ui: &mut Ui, t: &Theme, ic: Icon, on: bool, enabled: bool, tip: &str) -> bool {
    let resp = ui.add_enabled_ui(enabled, |ui| parts::icon_button(ui, t, ic, on)).inner;
    resp.on_hover_text(tip).clicked()
}

fn toolbar(ui: &mut Ui, t: &Theme, app: &mut App, wrap: bool) {
    let r = ui.max_rect();
    if wrap {
        let (first, second) = r.split_top_bottom_at_y(r.max.y - ROW_H);
        ui.scope_builder(UiBuilder::new().max_rect(first), |ui| ui.horizontal_centered(|ui| format_tools(ui, t, app)));
        ui.scope_builder(UiBuilder::new().max_rect(second), |ui| ui.horizontal_centered(|ui| sheet_tools(ui, t, app)));
    } else {
        ui.horizontal_centered(|ui| {
            format_tools(ui, t, app);
            separator(ui, t);
            sheet_tools(ui, t, app);
        });
    }
}

fn format_tools(ui: &mut Ui, t: &Theme, app: &mut App) {
    let (can_undo, can_redo) = app.view.as_ref().map_or((false, false), |v| (v.can_undo(), v.can_redo()));
    let f = app.active_format();
    let k = parts::key_hint;
    ui.spacing_mut().item_spacing.x = 4.0;
    if tool(ui, t, Icon::Undo, false, can_undo, &format!("Undo ({})", k("Ctrl+Z"))) {
        app.undo(false);
    }
    if tool(ui, t, Icon::Redo, false, can_redo, &format!("Redo ({})", k("Ctrl+Y"))) {
        app.undo(true);
    }
    separator(ui, t);
    if tool(ui, t, Icon::Bold, f.bold, true, &format!("Bold ({})", k("Ctrl+B"))) {
        app.toggle_bold();
    }
    if tool(ui, t, Icon::Italic, f.italic, true, &format!("Italic ({})", k("Ctrl+I"))) {
        app.toggle_italic();
    }
    for &align in format::Align::ALL {
        let (ic, tip) = match align {
            format::Align::Left => (Icon::AlignLeft, "Align left"),
            format::Align::Center => (Icon::AlignCenter, "Align center"),
            format::Align::Right => (Icon::AlignRight, "Align right"),
        };
        let on = f.align == Some(align);
        if tool(ui, t, ic, on, true, tip) {
            app.set_format(|c| c.align = (!on).then_some(align));
        }
    }
    number_menu(ui, t, app, f.number_format);
    fill_menu(ui, t, app, f.fill);
    if tool(ui, t, Icon::ClearFormat, false, true, "Clear formatting") {
        app.clear_format();
    }
}

fn sheet_tools(ui: &mut Ui, t: &Theme, app: &mut App) {
    let ctx = ui.ctx().clone();
    let k = parts::key_hint;
    ui.spacing_mut().item_spacing.x = 4.0;
    if tool(ui, t, Icon::RowAdd, false, true, "Insert rows above") {
        app.edit_lines(Axis::Row, true);
    }
    if tool(ui, t, Icon::RowDel, false, true, "Delete the selected rows") {
        app.edit_lines(Axis::Row, false);
    }
    if tool(ui, t, Icon::ColAdd, false, true, "Insert columns to the left") {
        app.edit_lines(Axis::Col, true);
    }
    if tool(ui, t, Icon::ColDel, false, true, "Delete the selected columns") {
        app.edit_lines(Axis::Col, false);
    }
    separator(ui, t);
    if tool(ui, t, Icon::Import, false, true, &format!("Open an .xlsx, .ods or .csv file as a new sheet ({})", k("Ctrl+O"))) {
        app.pick_file(&ctx);
    }
    file_menu(ui, t, app);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| share_menu(ui, t, app));
}

/// One row of a toolbar menu, with a check mark on the chosen one.
fn menu_row(ui: &mut Ui, t: &Theme, label: &str, on: bool) -> Response {
    let w = (parts::text_size(ui.painter(), label, W::Medium, 12.5).x + 46.0).max(200.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(6), t.hl_low);
    }
    if on {
        parts::icon(p, pos2(rect.min.x + 14.0, rect.center().y), Icon::Check, 13.0, t.iris);
    }
    parts::text(p, pos2(rect.min.x + 30.0, rect.center().y), Align2::LEFT_CENTER, label, W::Medium, 12.5, t.text);
    resp
}

/// A toolbar button with a painted chevron, since the UI font has no arrow glyphs.
fn drop_button(ui: &mut Ui, t: &Theme, label: &str) -> Response {
    let ts = parts::text_size(ui.painter(), label, W::SemiBold, 12.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(ts.x + 34.0, 29.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let hover = resp.hovered() || Popup::is_id_open(ui.ctx(), Popup::default_response_id(&resp));
    if hover {
        p.rect_filled(rect, CornerRadius::same(8), t.hl_low);
    }
    let c = if hover { t.text } else { t.subtle };
    parts::text(p, pos2(rect.min.x + 10.0, rect.center().y), Align2::LEFT_CENTER, label, W::SemiBold, 12.0, c);
    let x = rect.max.x - 14.0;
    let y = rect.center().y;
    p.line(vec![pos2(x - 3.5, y - 1.5), pos2(x, y + 2.0), pos2(x + 3.5, y - 1.5)], Stroke::new(1.5, c));
    resp
}

fn number_menu(ui: &mut Ui, t: &Theme, app: &mut App, current: Option<NumberFormat>) {
    let label = match current {
        None => "Automatic",
        Some(NumberFormat::Number) => "Number",
        Some(NumberFormat::Percent) => "Percent",
        Some(NumberFormat::Euro) => "Euro",
    };
    let resp = drop_button(ui, t, label).on_hover_text("Number format");
    let mut picked = None;
    Popup::menu(&resp).frame(parts::float_frame(t).inner_margin(6)).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if menu_row(ui, t, "Automatic", current.is_none()).clicked() {
            picked = Some(None);
        }
        for &nf in NumberFormat::ALL {
            if menu_row(ui, t, nf.label(), current == Some(nf)).clicked() {
                picked = Some(Some(nf));
            }
        }
        if picked.is_some() {
            ui.close();
        }
    });
    if let Some(nf) = picked {
        app.set_format(|c| c.number_format = nf);
    }
}

fn fill_menu(ui: &mut Ui, t: &Theme, app: &mut App, current: Option<Fill>) {
    let resp = ui.add(|ui: &mut Ui| parts::icon_button(ui, t, Icon::Fill, current.is_some())).on_hover_text("Fill colour");
    let mut picked = None;
    Popup::menu(&resp).frame(parts::float_frame(t).inner_margin(8)).show(|ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for &fill in Fill::ALL {
                let (rect, r) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                let r = r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(fill.key());
                let color = parts::fill_color(t, fill);
                let color = if r.hovered() { color.lerp_to_gamma(t.text, 0.08) } else { color };
                ui.painter().rect_filled(rect, CornerRadius::same(6), color);
                if current == Some(fill) {
                    parts::icon(ui.painter(), rect.center(), Icon::Check, 13.0, t.text);
                }
                if r.clicked() {
                    picked = Some(Some(fill));
                }
            }
        });
        ui.add_space(4.0);
        if menu_row(ui, t, "No fill", current.is_none()).clicked() {
            picked = Some(None);
        }
        if picked.is_some() {
            ui.close();
        }
    });
    if let Some(fill) = picked {
        app.set_format(|c| c.fill = fill);
    }
}

fn file_menu(ui: &mut Ui, t: &Theme, app: &mut App) {
    let resp = ui.add(|ui: &mut Ui| parts::icon_button(ui, t, Icon::Export, false)).on_hover_text("Export, copy and show the file");
    let files = if cfg!(target_os = "macos") { "Show in Finder" } else { "Show in Files" };
    let mut picked = None;
    Popup::menu(&resp).frame(parts::float_frame(t).inner_margin(6)).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for f in Format::ALL {
            if menu_row(ui, t, &format!("Export as {}", f.label()), false).clicked() {
                picked = Some(FileAct::Export(f));
            }
        }
        ui.add_space(4.0);
        let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter().rect_filled(line, 0.0, t.hl_low);
        ui.add_space(4.0);
        for (label, act) in [("Copy this tab as CSV", FileAct::CopyCsv), ("Copy file path", FileAct::CopyPath), (files, FileAct::Reveal)] {
            if menu_row(ui, t, label, false).clicked() {
                picked = Some(act);
            }
        }
        if picked.is_some() {
            ui.close();
        }
    });
    let ctx = ui.ctx().clone();
    match picked {
        Some(FileAct::Export(f)) => app.export(&ctx, f),
        Some(FileAct::CopyCsv) => app.copy_csv(&ctx),
        Some(FileAct::CopyPath) => app.copy_path(&ctx),
        Some(FileAct::Reveal) => app.reveal_file(),
        None => {}
    }
}

#[derive(Clone, Copy)]
enum FileAct {
    Export(Format),
    CopyCsv,
    CopyPath,
    Reveal,
}

fn share_menu(ui: &mut Ui, t: &Theme, app: &mut App) {
    let shared = app.book().is_some_and(|b| b.share_id.is_some());
    let resp = ui
        .add_enabled_ui(!app.sharing, |ui| parts::button(ui, t, if shared { "Shared" } else { "Share" }, Btn::Ghost, Some(Icon::Share), None))
        .inner;
    let ctx = ui.ctx().clone();
    let mut act = None;
    Popup::menu(&resp).frame(parts::float_frame(t).inner_margin(10)).show(|ui| {
        ui.set_max_width(260.0);
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.label(
            egui::RichText::new("Anyone with the link can see every tab of the sheet, but not change it. Turning it off kills the link for good.")
                .font(font(W::Regular, 12.0))
                .color(t.subtle),
        );
        if parts::button(ui, t, "Copy public link", Btn::Primary, None, None).clicked() {
            act = Some(true);
        }
        if shared && parts::button(ui, t, "Turn the link off", Btn::Secondary, None, None).clicked() {
            act = Some(false);
        }
        if act.is_some() {
            ui.close();
        }
    });
    if let Some(on) = act {
        app.share(&ctx, on);
    }
}

fn formula_bar(ui: &mut Ui, t: &Theme, app: &mut App) {
    let r = ui.max_rect();
    let p = ui.painter().clone();
    let Some(v) = &app.view else { return };
    let name = v.area().name();
    let addr = Rect::from_min_size(r.min, vec2(96.0, r.height()));
    parts::text(&p, pos2(addr.min.x + 14.0, r.center().y), Align2::LEFT_CENTER, &name, W::Mono, 12.5, t.subtle);
    p.line_segment([addr.right_top(), addr.right_bottom()], Stroke::new(1.0, t.hl_low));
    parts::text(&p, pos2(addr.max.x + 12.0, r.center().y), Align2::LEFT_CENTER, "fx", W::Mono, 12.0, t.muted);
    let field = Rect::from_min_max(pos2(addr.max.x + 34.0, r.min.y + 4.0), pos2(r.max.x - 12.0, r.max.y - 4.0));
    let anchor = v.sel.anchor;
    let id = Id::unique(BAR_EDIT);
    let editing = v.edit.is_some();
    if editing {
        let Some(v) = &mut app.view else { return };
        let Some(e) = &mut v.edit else { return };
        let fresh = e.fresh && e.source == Source::Bar;
        let resp = ui.put(field, bar_edit(&mut e.text, t));
        if resp.has_focus() && e.source == Source::Cell {
            // The person moved from the cell to the bar.
            e.source = Source::Bar;
            e.mode = Mode::Edit;
        }
        if fresh {
            resp.request_focus();
            e.fresh = false;
            crate::views::grid::cursor_to_end(ui.ctx(), id, &e.text);
        }
    } else {
        let mut shown = app.cell_input(anchor.0, anchor.1);
        let resp = ui.put(field, bar_edit(&mut shown, t));
        if resp.has_focus() {
            app.start_edit(Mode::Edit, Some(shown), Source::Bar);
            if let Some(e) = app.view.as_mut().and_then(|v| v.edit.as_mut()) {
                e.fresh = false;
            }
        }
    }
}

fn bar_edit<'a>(text: &'a mut String, t: &Theme) -> TextEdit<'a> {
    TextEdit::singleline(text)
        .id(Id::unique(BAR_EDIT))
        .frame(Frame::NONE)
        .font(font(W::Mono, 13.0))
        .text_color(t.text)
        .desired_width(f32::INFINITY)
        .align(Align2::LEFT_CENTER)
}

enum TabAct {
    Show(usize),
    Add,
    StartRename(usize),
    Rename(usize, String),
    CancelRename,
    Move(usize, usize),
    Delete(usize),
}

fn tab_bar(ui: &mut Ui, t: &Theme, app: &mut App) {
    let r = ui.max_rect();
    let Some(wb) = app.book() else { return };
    let Some(v) = &app.view else { return };
    let names: Vec<String> = wb.tabs.iter().map(|t| t.name.clone()).collect();
    let current = v.tab;
    let mut renaming = v.renaming.clone();
    let mut act = None;
    let p = ui.painter().clone();
    let plus = Rect::from_min_size(r.min + vec2(6.0, 4.0), vec2(30.0, r.height() - 8.0));
    let pr = ui.interact(plus, Id::unique("add-tab"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(format!("Add a tab ({})", parts::key_hint("Ctrl+T")));
    if pr.hovered() {
        p.rect_filled(plus, CornerRadius::same(6), t.overlay);
    }
    parts::icon(&p, plus.center(), Icon::Plus, 14.0, if pr.hovered() { t.text } else { t.subtle });
    if pr.clicked() {
        act = Some(TabAct::Add);
    }
    let mut x = plus.max.x + 8.0;
    let n = names.len();
    for (i, name) in names.iter().enumerate() {
        if let Some((ri, text)) = &mut renaming
            && *ri == i
        {
            let rect = Rect::from_min_size(pos2(x, r.min.y + 5.0), vec2(160.0, r.height() - 10.0));
            p.rect(rect, CornerRadius::same(6), t.surface, Stroke::new(1.0, t.iris), egui::StrokeKind::Inside);
            let out = ui.put(
                rect.shrink2(vec2(8.0, 0.0)),
                TextEdit::singleline(text).id(Id::unique("tab-rename")).frame(Frame::NONE).font(font(W::Medium, 13.0)).char_limit(80).align(Align2::LEFT_CENTER),
            );
            if !out.has_focus() && !out.lost_focus() {
                // The whole name starts selected, so typing replaces it.
                out.request_focus();
                let id = Id::unique("tab-rename");
                let mut st = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
                st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(text.chars().count()),
                )));
                st.store(ui.ctx(), id);
            }
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                act = Some(TabAct::CancelRename);
            } else if out.lost_focus() {
                act = Some(TabAct::Rename(i, text.clone()));
            }
            x = rect.max.x + 2.0;
            continue;
        }
        let ts = parts::text_size(&p, name, W::Medium, 13.0);
        let rect = Rect::from_min_size(pos2(x, r.min.y), vec2(ts.x + 30.0, r.height()));
        let resp = ui
            .interact(rect, Id::unique(("tab", i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("Double-click to rename. Right-click to move or delete.");
        let on = i == current;
        if on {
            p.rect_filled(rect, 0.0, t.surface);
            p.line_segment([rect.left_top(), rect.right_top()], Stroke::new(2.0, t.iris));
        } else if resp.hovered() {
            p.rect_filled(rect, 0.0, t.overlay);
        }
        p.line_segment([rect.right_top() + vec2(0.0, 8.0), rect.right_bottom() - vec2(0.0, 8.0)], Stroke::new(1.0, t.hl_low));
        parts::text(&p, pos2(rect.min.x + 14.0, rect.center().y), Align2::LEFT_CENTER, name, if on { W::SemiBold } else { W::Medium }, 13.0, if on { t.text } else { t.subtle });
        if resp.double_clicked() {
            act = Some(TabAct::StartRename(i));
        } else if resp.clicked() && !on {
            act = Some(TabAct::Show(i));
        }
        resp.context_menu(|ui| {
            ui.set_min_width(150.0);
            if ui.button("Rename").clicked() {
                act = Some(TabAct::StartRename(i));
            }
            if i > 0 && ui.button("Move left").clicked() {
                act = Some(TabAct::Move(i, i - 1));
            }
            if i + 1 < n && ui.button("Move right").clicked() {
                act = Some(TabAct::Move(i, i + 1));
            }
            if n > 1 && ui.button("Delete tab").clicked() {
                act = Some(TabAct::Delete(i));
            }
        });
        x = rect.max.x;
    }
    if let Some(v) = &mut app.view {
        v.renaming = renaming;
    }
    match act {
        Some(TabAct::Show(i)) => app.show_tab(i),
        Some(TabAct::Add) => app.add_tab(),
        Some(TabAct::StartRename(i)) => {
            app.commit(None);
            if let Some(v) = &mut app.view {
                v.renaming = Some((i, names[i].clone()));
            }
        }
        Some(TabAct::Rename(i, name)) => {
            if let Some(v) = &mut app.view {
                v.renaming = None;
            }
            app.rename_tab(i, &name);
        }
        Some(TabAct::CancelRename) => {
            if let Some(v) = &mut app.view {
                v.renaming = None;
            }
        }
        Some(TabAct::Move(a, b)) => app.move_tab(a, b),
        Some(TabAct::Delete(i)) => app.delete_tab(i),
        None => {}
    }
}
