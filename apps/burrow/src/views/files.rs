use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, Id, Key, Layout, Modifiers, Rect, ScrollArea, Sense, Stroke,
    StrokeKind, TextEdit, Ui, UiBuilder, pos2,
    text::{CCursor, CCursorRange, LayoutJob, TextWrapping},
    vec2,
};

use super::glyph;
use crate::app::{App, RENAME_ID, SEARCH_ID};
use crate::date;
use crate::format;
use crate::fs::{Entry, SortKey, Tab, archive, ops};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{self, Theme, W, font};

pub const ROW_H: f32 = 30.0;
pub const HEAD_H: f32 = 36.0;
const GAP: f32 = 16.0;
const PAD: f32 = 14.0;

struct Col {
    key: SortKey,
    title: &'static str,
    width: f32,
    right: bool,
}

/// The name column is 0 here: it takes what is left, see `layout`.
const COLS: [Col; 4] = [
    Col { key: SortKey::Name, title: "Name", width: 0.0, right: false },
    Col { key: SortKey::Size, title: "Size", width: 76.0, right: true },
    Col { key: SortKey::Kind, title: "Kind", width: 124.0, right: false },
    Col { key: SortKey::Modified, title: "Modified", width: 92.0, right: false },
];

/// A narrow table leaves out the kind, which the icon shows too. It gets no width.
fn layout(rect: Rect) -> ([f32; 4], [f32; 4]) {
    let mut ws = COLS.map(|c| c.width);
    let mut free = rect.width() - ws.iter().sum::<f32>() - GAP * 3.0 - PAD * 2.0;
    if free < 180.0 {
        free += ws[2] + GAP;
        ws[2] = 0.0;
    }
    ws[0] = free.max(120.0);
    let mut xs = [0.0; 4];
    let mut x = rect.left() + PAD;
    for i in 0..4 {
        xs[i] = x;
        if ws[i] > 0.0 {
            x += ws[i] + GAP;
        }
    }
    (xs, ws)
}

/// The grid has no columns, so the sort keys sit side by side at the left.
fn sort_layout(p: &egui::Painter, rect: Rect) -> ([f32; 4], [f32; 4]) {
    let mut xs = [0.0; 4];
    let mut ws = [0.0; 4];
    let mut x = rect.left() + PAD + 6.0;
    for (i, c) in COLS.iter().enumerate() {
        xs[i] = x;
        ws[i] = parts::text_size(p, c.title, W::SemiBold, 12.0).x + 14.0;
        x += ws[i] + GAP;
    }
    (xs, ws)
}

/// Below this width the tabs and a full filter box do not fit side by side.
const COMPACT_TOOLBAR: f32 = 760.0;
/// Below this width the tabs show no counts.
const COUNTS: f32 = 540.0;

pub fn toolbar(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    let compact = rect.width() < COMPACT_TOOLBAR;
    let searching = ui.ctx().memory(|m| m.has_focus(Id::unique(SEARCH_ID))) || app.table.focus_search || !app.filter.is_empty();
    // A narrow toolbar shows a search button. The filter then takes the whole row while it is in use.
    if compact && searching {
        let r = Rect::from_center_size(rect.center(), vec2(rect.width(), 32.0));
        search(ui, t, app, r);
        return;
    }
    let mut search_rect = Rect::NOTHING;
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)));
    let ui = &mut child;
    ui.spacing_mut().item_spacing.x = 10.0;
    let visible: Vec<&Entry> = app.listing.entries.iter().filter(|e| (app.settings.hidden || !e.hidden()) && app.pick_shows(e)).collect();
    let labels: Vec<String> = Tab::ALL
        .iter()
        .map(|tab| {
            let n = visible.iter().filter(|e| tab.shows(e)).count();
            if n == 0 || rect.width() < COUNTS { tab.label().to_string() } else { format!("{}  {n}", tab.label()) }
        })
        .collect();
    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    let on = Tab::ALL.iter().position(|x| *x == app.tab).unwrap_or(0);
    if compact {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if parts::icon_button(ui, t, Icon::Search, false).on_hover_text("Filter this folder (/)").clicked() {
                app.table.focus_search = true;
            }
            view_button(ui, t, app);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                if let Some(i) = parts::segmented(ui, t, "tabs", &refs, on) {
                    app.set_tab(Tab::ALL[i]);
                }
            });
        });
        return;
    }
    if let Some(i) = parts::segmented(ui, t, "tabs", &refs, on) {
        app.set_tab(Tab::ALL[i]);
    }
    let p = ui.painter().clone();
    let ks = parts::kbd_size(&p, "Tab");
    let (r, _) = ui.allocate_exact_size(ks, Sense::hover());
    parts::kbd(&p, t, r.left_center(), "Tab");
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let w = (ui.available_width() - 40.0).min(300.0);
        let (r, _) = ui.allocate_exact_size(vec2(w, 32.0), Sense::hover());
        search_rect = r;
        view_button(ui, t, app);
    });
    search(ui, t, app, search_rect);
}

/// Switches between the list and the grid. The icon shows the view a click gives.
fn view_button(ui: &mut Ui, t: &Theme, app: &mut App) {
    let (ic, tip) = if app.settings.grid { (Icon::List, "Show as list (Ctrl G)") } else { (Icon::Grid, "Show as grid (Ctrl G)") };
    if parts::icon_button(ui, t, ic, false).on_hover_text(tip).clicked() {
        app.toggle_grid();
    }
}

fn search(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    if rect == Rect::NOTHING || rect.width() < 120.0 {
        return;
    }
    let id = Id::unique(SEARCH_ID);
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    let p = ui.painter().clone();
    let stroke = if focused { Stroke::new(1.5, t.iris) } else { Stroke::new(1.0, t.hl_med) };
    p.rect(rect, CornerRadius::same(8), t.surface, stroke, StrokeKind::Inside);
    parts::icon(&p, pos2(rect.min.x + 18.0, rect.center().y), Icon::Search, 14.0, if focused { t.iris } else { t.muted });
    let right_slot = 34.0;
    let inner = Rect::from_min_max(pos2(rect.min.x + 34.0, rect.min.y + 1.0), pos2(rect.max.x - right_slot, rect.max.y - 1.0));
    let hint = egui::RichText::new("Filter this folder").font(font(W::Medium, 13.0)).color(t.muted);
    let edit = TextEdit::singleline(&mut app.filter)
        .id(id)
        .frame(egui::Frame::NONE)
        .hint_text(hint)
        .font(font(W::Medium, 13.0))
        .text_color(t.text)
        .align(Align2::LEFT_CENTER)
        .desired_width(inner.width());
    let resp = ui.put(inner, edit);
    if resp.changed() {
        app.table.dirty = true;
    }
    if app.table.focus_search {
        resp.request_focus();
        app.table.focus_search = false;
    }
    let slot = Rect::from_center_size(pos2(rect.max.x - right_slot / 2.0 - 2.0, rect.center().y), vec2(22.0, 22.0));
    if !app.filter.is_empty() {
        let clear = ui.interact(slot, id.with("clear"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if clear.hovered() {
            p.rect_filled(slot, CornerRadius::same(5), t.overlay);
        }
        parts::icon(&p, slot.center(), Icon::X, 11.0, if clear.hovered() { t.text } else { t.subtle });
        if clear.clicked() {
            app.filter.clear();
            app.table.dirty = true;
        }
    } else if !focused {
        let ks = parts::kbd_size(&p, "/");
        parts::kbd(&p, t, pos2(slot.center().x - ks.x / 2.0, slot.center().y), "/");
    }
}

/// What a click or menu asked for. Applied after the rows are drawn, when nothing borrows the app.
pub(super) enum Act {
    Open(Entry),
    Click(String, Modifiers),
    SelectIfNot(String),
    ClearSel,
    Commit,
    Cancel,
    Rename,
    Trash,
    Delete,
    Copy,
    Cut,
    CopyPath,
    Paste,
    NewFolder,
    Terminal,
    Hidden,
    Restore,
    EmptyTrash,
    Sort(SortKey),
    Extract { own_folder: bool },
    ExtractTo,
    Compress,
    Optimize,
    AddPlace(PathBuf),
    RemovePlace(PathBuf),
}

pub fn table(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    let p = ui.painter().clone();
    p.rect_filled(rect, CornerRadius::same(10), t.surface);
    let head = Rect::from_min_size(rect.min, vec2(rect.width(), HEAD_H));
    let grid = app.settings.grid;
    let (xs, ws) = if grid { sort_layout(&p, rect) } else { layout(rect) };
    let mut acts = Vec::new();

    for (i, c) in COLS.iter().enumerate().filter(|(i, _)| ws[*i] > 0.0) {
        let cell = Rect::from_min_size(pos2(xs[i], head.min.y), vec2(ws[i], HEAD_H));
        let on = c.key == app.settings.sort;
        let resp = ui.interact(cell, Id::unique(("head", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let color = if on { t.iris } else if resp.hovered() { t.text } else { t.subtle };
        let wt = if on { W::SemiBold } else { W::Medium };
        let ts = parts::text_size(&p, c.title, wt, 12.0);
        let arrow = if on { 12.0 } else { 0.0 };
        let left = if c.right && !grid { cell.max.x - ts.x - arrow } else { cell.min.x };
        let left = if i == 0 && !grid { left + 24.0 } else { left };
        let r = parts::text(&p, pos2(left, cell.center().y), Align2::LEFT_CENTER, c.title, wt, 12.0, color);
        if on {
            sort_arrow(&p, pos2(r.max.x + 7.0, cell.center().y), app.settings.desc, t.iris);
        }
        if resp.clicked() {
            acts.push(Act::Sort(c.key));
        }
    }
    p.hline(rect.x_range().shrink(8.0), head.max.y, Stroke::new(1.0, t.hl_low.lerp_to_gamma(t.hl_med, 0.5)));

    let body = Rect::from_min_max(pos2(rect.min.x, head.max.y + 4.0), pos2(rect.max.x, rect.max.y - 6.0));
    app.table.view_h = body.height();
    let in_trash = app.in_trash();

    // The free space under the rows: a click clears the selection, a right click opens the folder menu.
    let bg = ui.interact(body, Id::unique("table-bg"), Sense::click());
    if bg.clicked() {
        acts.push(Act::ClearSel);
    }
    let has_clip = app.clip.is_some();
    let hidden_on = app.settings.hidden;
    let picking = app.picking();
    let place_paths: Vec<PathBuf> = app.places.places.iter().map(|p| p.path.clone()).collect();
    let dir = app.dir.clone();
    bg.context_menu(|ui| folder_menu(ui, t, &mut acts, &dir, &place_paths, in_trash, has_clip, hidden_on, picking));

    if let Some(msg) = empty_message(app) {
        let (head, sub) = msg;
        let bottom = empty(ui, t, body, &head, &sub);
        if app.listing.error.is_some() {
            let y = (bottom + 24.0).max(body.center().y + 52.0);
            let btn = Rect::from_center_size(pos2(body.center().x, y), vec2(150.0, 30.0));
            let mut child = ui.new_child(UiBuilder::new().max_rect(btn).layout(Layout::top_down(Align::Center)));
            if parts::button(&mut child, t, "Go to Home", Btn::Secondary, Some(Icon::Home), Some("Alt Home")).clicked() {
                let home = app.home.clone();
                app.go(ui.ctx(), home, true);
            }
        }
        apply(ui, app, acts);
        return;
    }

    if grid {
        super::grid::show(ui, t, app, body, &mut acts, &place_paths, in_trash, picking);
        apply(ui, app, acts);
        return;
    }
    app.table.cols = 1;
    app.table.line_h = ROW_H;
    let mut scroll = ScrollArea::vertical().id_salt(("files", app.dir.clone())).auto_shrink([false, false]);
    if app.table.scroll_to_cursor {
        app.table.scroll_to_cursor = false;
        if let Some(i) = app.sel.cursor.as_ref().and_then(|n| app.table.rows.iter().position(|&i| app.listing.entries.get(i).is_some_and(|e| &e.name == n))) {
            let top = i as f32 * ROW_H;
            let off = app.table.offset;
            if top < off {
                scroll = scroll.vertical_scroll_offset(top);
            } else if top + ROW_H > off + body.height() {
                scroll = scroll.vertical_scroll_offset(top + ROW_H - body.height());
            }
        }
    }
    let now = date::now();
    let rows = &app.table.rows;
    let entries = &app.listing.entries;
    let sel = &app.sel;
    let rename = &mut app.rename;
    let cut: Vec<std::path::PathBuf> = app.clip.as_ref().filter(|c| c.cut).map(|c| c.paths.clone()).unwrap_or_default();
    let out = ui
        .scope_builder(UiBuilder::new().max_rect(body), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            scroll.show_rows(ui, ROW_H, rows.len(), |ui, range| {
                for &i in &rows[range] {
                    let Some(e) = entries.get(i) else { continue };
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                    let on = sel.names.contains(&e.name);
                    let is_cursor = sel.cursor.as_deref() == Some(e.name.as_str());
                    let renaming = rename.as_ref().is_some_and(|r| r.old == e.name);
                    paint_row(ui, t, r, e, on, is_cursor, resp.hovered(), cut.contains(&e.path), now, renaming);
                    if renaming && let Some(rn) = rename.as_mut() {
                        rename_field(ui, t, r, rn, &mut acts);
                    }
                    if resp.double_clicked() {
                        acts.push(Act::Open(e.clone()));
                    } else if resp.clicked() {
                        acts.push(Act::Click(e.name.clone(), ui.input(|i| i.modifiers)));
                    }
                    if resp.secondary_clicked() {
                        acts.push(Act::SelectIfNot(e.name.clone()));
                    }
                    resp.context_menu(|ui| item_menu(ui, t, &mut acts, e, &place_paths, in_trash, picking));
                }
            })
        })
        .inner;
    app.table.offset = out.state.clamped_offset().y;
    apply(ui, app, acts);
}

pub(super) fn apply(ui: &Ui, app: &mut App, acts: Vec<Act>) {
    let ctx = ui.ctx().clone();
    for a in acts {
        match a {
            Act::Open(e) => {
                app.sel.only(&e.name);
                app.open_path(&ctx, &e);
            }
            Act::Click(n, m) => {
                if app.rename.is_some() {
                    app.commit_rename(&ctx);
                }
                app.click(&n, m);
            }
            Act::SelectIfNot(n) => {
                if !app.sel.names.contains(&n) {
                    app.sel.only(&n);
                }
            }
            Act::ClearSel => {
                if app.rename.is_some() {
                    app.commit_rename(&ctx);
                }
                app.sel.clear();
            }
            Act::Commit => app.commit_rename(&ctx),
            Act::Cancel => app.rename = None,
            Act::Rename => app.start_rename(),
            Act::Trash => app.trash_selected(&ctx),
            Act::Delete => app.ask_delete(),
            Act::Copy => app.copy(&ctx, false),
            Act::Cut => app.copy(&ctx, true),
            Act::CopyPath => app.copy_path(&ctx),
            Act::Paste => app.paste(&ctx, None),
            Act::NewFolder => app.new_folder(&ctx),
            Act::Terminal => app.terminal_here(),
            Act::Hidden => app.toggle_hidden(),
            Act::Restore => app.restore_selected(&ctx),
            Act::EmptyTrash => app.ask_empty_trash(),
            Act::Sort(k) => app.sort_by(k),
            Act::Extract { own_folder } => app.extract_selected(&ctx, own_folder),
            Act::ExtractTo => app.ask_extract_to(),
            Act::Compress => app.compress_selected(&ctx),
            Act::Optimize => app.optimize_selected(),
            Act::AddPlace(p) => app.add_place(p),
            Act::RemovePlace(p) => app.remove_place(&p),
        }
    }
}

const MENU_W: f32 = 230.0;

/// The menu row that adds a folder to Places, or removes it when it is there already.
fn place_row(path: &Path, place_paths: &[PathBuf]) -> (Icon, &'static str, Act) {
    if place_paths.iter().any(|p| p == path) {
        (Icon::X, "Remove from Places", Act::RemovePlace(path.to_path_buf()))
    } else {
        (Icon::Plus, "Add to Places", Act::AddPlace(path.to_path_buf()))
    }
}

pub(super) fn item_menu(ui: &mut Ui, t: &Theme, acts: &mut Vec<Act>, e: &Entry, place_paths: &[PathBuf], in_trash: bool, picking: bool) {
    let mut item = |ui: &mut Ui, ic, label: &str, hint: Option<&str>, danger, act| {
        let hint = hint.map(parts::key_hint);
        if parts::menu_item(ui, t, ic, label, hint.as_deref(), danger, MENU_W).clicked() {
            acts.push(act);
            ui.close();
        }
    };
    if in_trash {
        item(ui, Icon::Undo, "Restore", None, false, Act::Restore);
        item(ui, Icon::Copy, "Copy", Some("Ctrl C"), false, Act::Copy);
        separator(ui, t);
        item(ui, Icon::Trash, "Delete for good", Some("Del"), true, Act::Delete);
        return;
    }
    if picking {
        let (ic, label) = if e.dir { (Icon::Folder, "Open") } else { (Icon::Check, "Pick") };
        item(ui, ic, label, Some("Enter"), false, Act::Open(e.clone()));
        item(ui, Icon::Copy, "Copy path", Some("Ctrl Shift C"), false, Act::CopyPath);
        item(ui, Icon::Pencil, "Rename", Some("F2"), false, Act::Rename);
        if e.dir {
            let (ic, label, act) = place_row(&e.path, place_paths);
            item(ui, ic, label, None, false, act);
        }
        return;
    }
    let open = if e.dir { "Open" } else { "Open in default app" };
    item(ui, if e.dir { Icon::Folder } else { Icon::Link }, open, Some("Enter"), false, Act::Open(e.clone()));
    separator(ui, t);
    item(ui, Icon::Cut, "Cut", Some("Ctrl X"), false, Act::Cut);
    item(ui, Icon::Copy, "Copy", Some("Ctrl C"), false, Act::Copy);
    item(ui, Icon::Copy, "Copy path", Some("Ctrl Shift C"), false, Act::CopyPath);
    item(ui, Icon::Pencil, "Rename", Some("F2"), false, Act::Rename);
    if e.dir {
        let (ic, label, act) = place_row(&e.path, place_paths);
        item(ui, ic, label, None, false, act);
    }
    separator(ui, t);
    if let Some((_, stem)) = archive::format(&e.name) {
        item(ui, Icon::Download, "Extract here", None, false, Act::Extract { own_folder: false });
        let folder = format!("Extract to \u{201c}{}\u{201d}", short(&stem));
        item(ui, Icon::Folder, &folder, None, false, Act::Extract { own_folder: true });
        item(ui, Icon::Forward, "Extract to...", None, false, Act::ExtractTo);
    }
    item(ui, Icon::Archive, "Compress to zip", None, false, Act::Compress);
    if !e.dir && ops::convertible(&e.name) && ops::pinhole().is_some() {
        item(ui, Icon::Picture, "Optimize or convert", None, false, Act::Optimize);
    }
    separator(ui, t);
    item(ui, Icon::Trash, "Move to trash", Some("Del"), true, Act::Trash);
}

#[allow(clippy::too_many_arguments)]
fn folder_menu(
    ui: &mut Ui,
    t: &Theme,
    acts: &mut Vec<Act>,
    dir: &Path,
    place_paths: &[PathBuf],
    in_trash: bool,
    has_clip: bool,
    hidden_on: bool,
    picking: bool,
) {
    let mut item = |ui: &mut Ui, ic, label: &str, hint: Option<&str>, danger, act| {
        let hint = hint.map(parts::key_hint);
        if parts::menu_item(ui, t, ic, label, hint.as_deref(), danger, MENU_W).clicked() {
            acts.push(act);
            ui.close();
        }
    };
    if in_trash {
        item(ui, Icon::Trash, "Empty trash", None, true, Act::EmptyTrash);
        return;
    }
    item(ui, Icon::Plus, "New folder", Some("Ctrl Shift N"), false, Act::NewFolder);
    if has_clip && !picking {
        item(ui, Icon::Paste, "Paste", Some("Ctrl V"), false, Act::Paste);
    }
    if !picking {
        item(ui, Icon::Terminal, "Open a terminal here", Some("F4"), false, Act::Terminal);
    }
    item(ui, Icon::Copy, "Copy folder path", Some("Ctrl Shift C"), false, Act::CopyPath);
    let (ic, label, act) = place_row(dir, place_paths);
    item(ui, ic, label, None, false, act);
    let label = if hidden_on { "Hide hidden files" } else { "Show hidden files" };
    item(ui, if hidden_on { Icon::EyeOff } else { Icon::Eye }, label, Some("Ctrl H"), false, Act::Hidden);
}

/// A folder name short enough for a menu row.
fn short(s: &str) -> String {
    if s.chars().count() > 18 { s.chars().take(17).chain(['\u{2026}']).collect() } else { s.into() }
}

fn separator(ui: &mut Ui, t: &Theme) {
    let (r, _) = ui.allocate_exact_size(vec2(MENU_W, 7.0), Sense::hover());
    ui.painter().hline(r.x_range().shrink(6.0), r.center().y, Stroke::new(1.0, t.hl_med));
}

/// The text field over the name cell while renaming. Enter or a click elsewhere keeps the new name, Esc cancels.
fn rename_field(ui: &mut Ui, t: &Theme, row: Rect, rn: &mut crate::app::Rename, acts: &mut Vec<Act>) {
    let (xs, ws) = layout(row);
    rename_edit(ui, t, Rect::from_min_max(pos2(xs[0] + 20.0, row.min.y + 3.0), pos2(xs[0] + ws[0], row.max.y - 3.0)), rn, acts);
}

/// The rename text field in `r`.
pub(super) fn rename_edit(ui: &mut Ui, t: &Theme, r: Rect, rn: &mut crate::app::Rename, acts: &mut Vec<Act>) {
    ui.painter().rect(r, CornerRadius::same(5), t.base, Stroke::new(1.5, t.iris), StrokeKind::Inside);
    let id = Id::unique(RENAME_ID);
    let edit = TextEdit::singleline(&mut rn.text)
        .id(id)
        .frame(egui::Frame::NONE)
        .font(font(W::SemiBold, 13.0))
        .text_color(t.text)
        .align(Align2::LEFT_CENTER)
        .desired_width(r.width() - 10.0);
    let resp = ui.put(r.shrink2(vec2(5.0, 0.0)), edit);
    if rn.fresh {
        rn.fresh = false;
        resp.request_focus();
        // The name without its extension is selected, so typing replaces only that part.
        let stem = match rn.old.rfind('.') {
            Some(i) if i > 0 => rn.old[..i].chars().count(),
            _ => rn.old.chars().count(),
        };
        if let Some(mut s) = TextEdit::load_state(ui.ctx(), id) {
            s.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(stem))));
            s.store(ui.ctx(), id);
        }
    } else if resp.lost_focus() {
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            acts.push(Act::Cancel);
        } else {
            acts.push(Act::Commit);
        }
    }
}

/// The message for a table without rows, or `None` when there are rows to show.
fn empty_message(app: &App) -> Option<(String, String)> {
    if let Some(e) = &app.listing.error {
        return Some(("Cannot open this folder".into(), e.clone()));
    }
    if app.listing.loading && app.listing.entries.is_empty() {
        return Some(("Loading".into(), String::new()));
    }
    if !app.table.rows.is_empty() {
        return None;
    }
    if !app.filter.trim().is_empty() {
        return Some((format!("Nothing matches \u{201c}{}\u{201d}", app.filter.trim()), "Press Esc to clear the filter.".into()));
    }
    if app.in_trash() && app.listing.entries.is_empty() {
        return Some(("The trash is empty".into(), "Items you delete wait here until you empty it.".into()));
    }
    if let Some(p) = &app.pick
        && !app.listing.entries.iter().any(|e| p.shows(e))
    {
        let sub = if p.req.mode.picks_folder() { "Select picks this folder itself." } else { "No file here fits what the app asks for." };
        return Some((if p.req.mode.picks_folder() { "No folders in here" } else { "Nothing to pick here" }.into(), sub.into()));
    }
    if app.listing.entries.is_empty() {
        return Some(("This folder is empty".into(), "Drop files here, or paste with Ctrl+V.".into()));
    }
    if app.tab != Tab::All {
        return Some((format!("No {} here", app.tab.label().to_lowercase()), "Press Tab for the next list.".into()));
    }
    Some(("Only hidden files here".into(), "Press Ctrl+H to show them.".into()))
}

/// A heading and a line under it in the middle of an empty table. Returns the bottom of the text.
pub(super) fn empty(ui: &Ui, t: &Theme, body: Rect, head: &str, sub: &str) -> f32 {
    let p = ui.painter();
    let w = body.width() - 32.0;
    let g = theme::layout::cut(p, head, W::SemiBold, 14.0, t.text, w);
    p.galley(Align2::CENTER_CENTER.anchor_size(body.center() - vec2(0.0, 12.0), g.size()).min, g, t.text);
    theme::layout::centered(p, body.center() + vec2(0.0, 12.0), sub, W::Medium, 12.0, t.muted, w)
}

fn sort_arrow(p: &egui::Painter, c: egui::Pos2, desc: bool, color: Color32) {
    let (a, b) = if desc { (-2.0, 2.5) } else { (2.0, -2.5) };
    let pts = vec![pos2(c.x - 4.0, c.y + a), pos2(c.x + 4.0, c.y + a), pos2(c.x, c.y + b)];
    p.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

#[allow(clippy::too_many_arguments)]
fn paint_row(ui: &Ui, t: &Theme, r: Rect, e: &Entry, on: bool, cursor: bool, hover: bool, cut: bool, now: i64, renaming: bool) {
    let p = ui.painter();
    let fill_rect = r.shrink2(vec2(6.0, 1.0));
    if on {
        p.rect_filled(fill_rect, CornerRadius::same(6), Theme::tint(t.iris, 0.16));
        if cursor {
            p.rect_filled(Rect::from_min_size(pos2(fill_rect.min.x, r.center().y - 8.0), vec2(3.0, 16.0)), CornerRadius::same(2), t.iris);
        }
    } else if hover {
        p.rect_filled(fill_rect, CornerRadius::same(6), t.overlay);
    }
    if cursor && !on {
        p.rect_stroke(fill_rect, CornerRadius::same(6), Stroke::new(1.0, t.hl_high), StrokeKind::Inside);
    }
    let (xs, ws) = layout(r);
    let mid = r.center().y;
    let bg = if on { t.surface.lerp_to_gamma(t.iris, 0.16) } else { t.surface };
    let fade = if cut { 0.45 } else { 1.0 };
    glyph(p, t, pos2(xs[0] + 8.0, mid), e, 16.0, bg);

    if !renaming {
        let name_c = if e.broken {
            t.love
        } else if on {
            t.iris
        } else if e.hidden() {
            t.subtle
        } else {
            t.text
        };
        let room = ws[0] - 24.0 - if e.link { 18.0 } else { 0.0 };
        let mut job = LayoutJob::single_section(e.name.clone(), egui::TextFormat { font_id: font(W::SemiBold, 13.0), color: name_c.gamma_multiply(fade), ..Default::default() });
        job.wrap = TextWrapping::truncate_at_width(room);
        let g = p.layout_job(job);
        let end = xs[0] + 24.0 + g.size().x;
        p.galley(pos2(xs[0] + 24.0, mid - g.size().y / 2.0), g, name_c);
        if e.link {
            parts::icon(p, pos2(end + 10.0, mid), Icon::Link, 11.0, t.muted);
        }
    }

    let sub = t.subtle.gamma_multiply(fade);
    if e.dir {
        let s = e.items.map(|n| format::count(n, "item", "items")).unwrap_or_default();
        parts::text(p, pos2(xs[1] + ws[1], mid), Align2::RIGHT_CENTER, &s, W::Medium, 12.0, t.muted.gamma_multiply(fade));
    } else {
        parts::text(p, pos2(xs[1] + ws[1], mid), Align2::RIGHT_CENTER, &format::size(e.size), W::Mono, 12.0, sub);
    }
    let kind = if e.broken { "Broken link".to_string() } else { e.kind.describe(e.base()) };
    if ws[2] > 0.0 {
        let clip = Rect::from_min_max(pos2(xs[2], r.min.y), pos2(xs[2] + ws[2], r.max.y));
        parts::text(&p.with_clip_rect(clip), pos2(xs[2], mid), Align2::LEFT_CENTER, &kind, W::Medium, 12.0, sub);
    }
    parts::text(p, pos2(xs[3], mid), Align2::LEFT_CENTER, &date::short(e.modified, now), W::Medium, 12.0, sub);
}
