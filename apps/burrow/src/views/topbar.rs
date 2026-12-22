use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Align, Align2, CornerRadius, CursorIcon, Id, Key, Layout, Modifiers, Rect, Response, Sense, Stroke, StrokeKind,
    TextEdit, Ui, pos2, vec2,
};

use super::spinner;
use crate::app::{App, PATH_ID};
use crate::format;
use crate::fs;
use crate::places;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, font, layout, motion};

const H: f32 = 34.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, narrow: bool) {
    let mut crumbs = Rect::NOTHING;
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 38.0), Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if !narrow || !app.picking() {
            let (mark, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
            parts::brand(ui.painter(), t, mark);
            ui.add_space(10.0);
        }
        if let Some(p) = &app.pick {
            let title: String = p.title().chars().take(40).collect();
            // The buttons in a narrow row take 270 px.
            let room = if narrow { ui.available_width() - 270.0 } else { f32::INFINITY };
            let g = layout::cut(ui.painter(), &title, W::Bold, 14.0, t.text, room);
            let (r, _) = ui.allocate_exact_size(vec2(g.size().x + 10.0, 30.0), Sense::hover());
            ui.painter().galley(Align2::LEFT_CENTER.anchor_size(r.left_center(), g.size()).min, g, t.text);
        }
        let ctx = ui.ctx().clone();
        if narrow && parts::icon_button(ui, t, Icon::Sidebar, app.side_open.is_some()).on_hover_text("Places and drives").clicked() {
            app.side_open = if app.side_open.is_some() { None } else { Some(app.dir.clone()) };
        }
        if nav(ui, t, Icon::Back, !app.back.is_empty()).on_hover_text("Back (Alt Left)").clicked() {
            app.go_back(&ctx);
        }
        if nav(ui, t, Icon::Forward, !app.fwd.is_empty()).on_hover_text("Forward (Alt Right)").clicked() {
            app.go_forward(&ctx);
        }
        if nav(ui, t, Icon::Up, app.dir.parent().is_some()).on_hover_text("Up (Backspace)").clicked() {
            app.up(&ctx);
        }
        ui.add_space(6.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let theme = parts::icon_button(ui, t, Icon::Gear, app.theme_menu).on_hover_text("Settings");
            app.theme_button = theme.rect;
            if theme.clicked() {
                app.theme_menu = !app.theme_menu;
            }
            let hid = if app.settings.hidden { Icon::Eye } else { Icon::EyeOff };
            let tip = if app.settings.hidden { "Hide hidden files (Ctrl H)" } else { "Show hidden files (Ctrl H)" };
            if parts::icon_button(ui, t, hid, app.settings.hidden).on_hover_text(tip).clicked() {
                app.toggle_hidden();
            }
            if !app.picking() && parts::icon_button(ui, t, Icon::Terminal, false).on_hover_text("Open a terminal here (F4)").clicked() {
                app.terminal_here();
            }
            if parts::icon_button(ui, t, Icon::Search, app.search.is_some()).on_hover_text("Search the whole system (Ctrl F)").clicked() {
                if app.search.is_some() {
                    app.close_search(&ctx);
                } else {
                    app.open_search(&ctx);
                }
            }
            if app.job.as_ref().is_some_and(|j| j.stoppable()) && parts::icon_button(ui, t, Icon::X, false).on_hover_text("Stop").clicked() {
                app.stop_job();
            }
            if !narrow {
                status(ui, t, app, false);
                crumbs = ui.allocate_exact_size(vec2(ui.available_width(), H), Sense::hover()).0;
            } else if !app.picking() {
                status(ui, t, app, true);
            }
        });
    });
    if narrow {
        crumbs = ui.allocate_exact_size(vec2(ui.available_width(), H), Sense::hover()).0;
    }
    let ui = &mut ui.new_child(eframe::egui::UiBuilder::new().max_rect(crumbs));
    if app.search.is_some() && crumbs != Rect::NOTHING {
        super::search::field(ui, t, app, crumbs);
    } else {
        breadcrumb(ui, t, app, crumbs);
    }
}

/// Icon button that dims and ignores clicks when there is nowhere to go.
fn nav(ui: &mut Ui, t: &Theme, ic: Icon, enabled: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 30.0), if enabled { Sense::click() } else { Sense::hover() });
    let resp = if enabled { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp };
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), enabled && resp.hovered());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(8), t.surface.lerp_to_gamma(t.overlay, hover));
    let c = if enabled { t.subtle.lerp_to_gamma(t.text, hover) } else { t.hl_high };
    parts::icon(p, rect.center(), ic, 15.0, c);
    resp
}

/// Path parts from the nearest known root: Home, Trash or the file system root.
fn segments(app: &App) -> Vec<(String, PathBuf, Option<Icon>)> {
    let trash = app.trash.files();
    let (root, label, icon) = if app.dir.starts_with(&trash) {
        (trash, "Trash", Icon::Trash)
    } else if app.dir.starts_with(&app.home) {
        (app.home.clone(), "Home", Icon::Home)
    } else {
        (PathBuf::from("/"), "Computer", Icon::Drive)
    };
    let mut out = vec![(label.to_string(), root.clone(), Some(icon))];
    let mut p = root.clone();
    if let Ok(rest) = app.dir.strip_prefix(&root) {
        for c in rest.components() {
            p.push(c);
            out.push((c.as_os_str().to_string_lossy().into_owned(), p.clone(), None));
        }
    }
    out
}

fn breadcrumb(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    if rect == Rect::NOTHING {
        return;
    }
    if app.path_edit.is_some() {
        path_field(ui, t, app, rect);
        return;
    }
    let p = ui.painter().clone();
    p.rect(rect, CornerRadius::same(8), t.surface, Stroke::new(1.0, t.hl_med), StrokeKind::Inside);
    // A click on the free space turns the bar into a text field.
    let bg = ui.interact(rect, Id::unique("crumbs-bg"), Sense::click()).on_hover_cursor(CursorIcon::Text);
    if bg.clicked() {
        app.path_edit = Some(fs::tilde(&app.dir, &app.home) + "/");
    }
    let segs = segments(app);
    let sep_w = 18.0;
    let mut widths: Vec<f32> = segs
        .iter()
        .enumerate()
        .map(|(i, (l, _, ic))| {
            let wt = if i + 1 == segs.len() { W::SemiBold } else { W::Medium };
            parts::text_size(&p, l, wt, 13.0).x + 16.0 + if ic.is_some() { 20.0 } else { 0.0 }
        })
        .collect();
    // Long paths drop their first parts, after the root, until the rest fits.
    let room = rect.width() - 16.0 - 90.0;
    let mut skip = 0;
    let total = |skip: usize| widths[0] + widths[1 + skip..].iter().map(|w| w + sep_w).sum::<f32>() + if skip > 0 { 30.0 + sep_w } else { 0.0 };
    while segs.len() > 2 && skip < segs.len() - 2 && total(skip) > room {
        skip += 1;
    }
    // The last part gets shorter when even it does not fit.
    let over = total(skip) - room;
    if over > 0.0 {
        let last = widths.len() - 1;
        widths[last] = (widths[last] - over).max(48.0);
    }
    let mut x = rect.min.x + 6.0;
    let mid = rect.center().y;
    let mut go = None;
    for (i, ((label, path, ic), w)) in segs.iter().zip(&widths).enumerate() {
        if i > 0 && i <= skip {
            if i == 1 {
                parts::icon(&p, pos2(x + sep_w / 2.0, mid), Icon::Forward, 10.0, t.muted);
                x += sep_w;
                parts::text(&p, pos2(x + 15.0, mid), Align2::CENTER_CENTER, "...", W::SemiBold, 13.0, t.muted);
                x += 30.0;
            }
            continue;
        }
        if i > 0 {
            parts::icon(&p, pos2(x + sep_w / 2.0, mid), Icon::Forward, 10.0, t.muted);
            x += sep_w;
        }
        let last = i + 1 == segs.len();
        let r = Rect::from_min_size(pos2(x, rect.min.y + 4.0), vec2(*w, rect.height() - 8.0));
        let resp = ui.interact(r, Id::unique(("crumb", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if resp.hovered() {
            p.rect_filled(r, CornerRadius::same(6), t.overlay);
        }
        let c = if last || resp.hovered() { t.text } else { t.subtle };
        let mut tx = r.min.x + 8.0;
        if let Some(ic) = ic {
            parts::icon(&p, pos2(tx + 7.0, mid), *ic, 14.0, if last { t.iris } else { c });
            tx += 20.0;
        }
        let g = layout::cut(&p, label, if last { W::SemiBold } else { W::Medium }, 13.0, c, r.max.x - 7.0 - tx);
        p.galley(Align2::LEFT_CENTER.anchor_size(pos2(tx, mid), g.size()).min, g, c);
        if resp.clicked() {
            go = Some(path.clone());
        }
        x += w;
    }
    let ks = parts::kbd_size(&p, "Ctrl L");
    parts::kbd(&p, t, pos2(rect.max.x - 10.0 - ks.x, mid), &parts::key_hint("Ctrl L"));
    if let Some(path) = go {
        app.go(ui.ctx(), path, true);
    }
}

fn path_field(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    let id = Id::unique(PATH_ID);
    let p = ui.painter().clone();
    p.rect(rect, CornerRadius::same(8), t.surface, Stroke::new(1.5, t.iris), StrokeKind::Inside);
    parts::icon(&p, pos2(rect.min.x + 18.0, rect.center().y), Icon::Folder, 14.0, t.iris);
    let inner = Rect::from_min_max(pos2(rect.min.x + 34.0, rect.min.y + 1.0), pos2(rect.max.x - 10.0, rect.max.y - 1.0));
    let ctx = ui.ctx().clone();
    let focused = ctx.memory(|m| m.has_focus(id));
    let enter = focused && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    let esc = focused && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
    let complete = std::mem::take(&mut app.path_tab) && focused;
    let Some(text) = app.path_edit.as_mut() else { return };
    if complete {
        let before = text.clone();
        *text = tab_complete(text, &app.home, &app.dir);
        if *text != before
            && let Some(mut s) = TextEdit::load_state(&ctx, id)
        {
            let end = egui::text::CCursor::new(text.chars().count());
            s.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
            s.store(&ctx, id);
        }
    }
    let edit = TextEdit::singleline(text)
        .id(id)
        .frame(egui::Frame::NONE)
        .font(font(W::Mono, 13.0))
        .text_color(t.text)
        .align(Align2::LEFT_CENTER)
        .desired_width(inner.width());
    let resp = ui.put(inner, edit);
    if !focused && !resp.lost_focus() {
        resp.request_focus();
        return;
    }
    if enter {
        let want = fs::expand(text, &app.home, &app.dir);
        app.path_edit = None;
        if want.is_dir() {
            app.go(&ctx, want, true);
        } else if want.is_file() {
            app.go(&ctx, want.parent().map_or(app.home.clone(), Path::to_path_buf), true);
            app.toast(true, "Showing the file in its folder", &fs::tilde(&want, &app.home));
        } else {
            app.toast(false, "No such folder", &fs::tilde(&want, &app.home));
        }
    } else if esc || resp.lost_focus() {
        app.path_edit = None;
    }
}

/// Completes the last part of a typed path to the longest shared start of the folders that match.
fn tab_complete(text: &str, home: &Path, cwd: &Path) -> String {
    let (head, tail) = match text.rfind('/') {
        Some(i) => (&text[..=i], &text[i + 1..]),
        None => ("", text),
    };
    let dir = fs::expand(if head.is_empty() { "." } else { head }, home, cwd);
    let Ok(rd) = std::fs::read_dir(&dir) else { return text.to_string() };
    let mut names: Vec<String> = rd
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with(tail) && (tail.starts_with('.') || !n.starts_with('.')))
        .collect();
    names.sort();
    let Some(first) = names.first() else { return text.to_string() };
    let mut common = first.clone();
    for n in &names[1..] {
        let len = common.chars().zip(n.chars()).take_while(|(a, b)| a == b).count();
        common = common.chars().take(len).collect();
    }
    let slash = if names.len() == 1 { "/" } else { "" };
    format!("{head}{common}{slash}")
}

/// What the window shows or does. A narrow window leaves out the free space, which the sidebar has too.
fn status(ui: &mut Ui, t: &Theme, app: &App, narrow: bool) {
    let p = ui.painter().clone();
    let (found, indexing) = if app.search.is_some() { super::search::status(app) } else { Default::default() };
    let busy = app.job.is_some() || app.listing.loading || indexing;
    let label = if let Some(j) = &app.job {
        let pct = (j.done.saturating_mul(100)).checked_div(j.total).map(|p| format!(" {}%", p.min(100))).unwrap_or_default();
        let what = if j.stoppable() { j.what.clone() } else { format::count(j.count, "item", "items") };
        format!("{} {what}{pct}", j.kind.verb())
    } else if app.search.is_some() {
        found
    } else {
        let n = app.table.rows.len();
        let drive = places::drive_for(&app.places.drives, &app.dir).filter(|_| !narrow);
        let free = drive.map(|d| format!(" · {} free", format::size(d.free))).unwrap_or_default();
        format!("{}{free}", format::count(n, "item", "items"))
    };
    let g = layout::cut(&p, &label, W::Medium, 12.0, t.muted, ui.available_width() - 24.0);
    let (rect, _) = ui.allocate_exact_size(vec2(g.size().x + 22.0, 20.0), Sense::hover());
    let r = Align2::RIGHT_CENTER.anchor_size(rect.right_center(), g.size());
    p.galley(r.min, g, t.muted);
    if busy {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
        spinner(&p, ui.input(|i| i.time), pos2(r.min.x - 12.0, r.center().y), 6.0, t.iris);
    } else {
        p.circle_filled(pos2(r.min.x - 11.5, r.center().y), 3.5, if app.listing.error.is_some() { t.love } else { t.foam });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completes_folders() {
        let dir = std::env::temp_dir().join(format!("burrow-complete-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["Documents", "Downloads", "Desktop", ".hidden"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let home = Path::new("/nowhere");
        assert_eq!(tab_complete("Doc", home, &dir), "Documents/");
        assert_eq!(tab_complete("Do", home, &dir), "Do");
        assert_eq!(tab_complete("D", home, &dir), "D");
        assert_eq!(tab_complete(".h", home, &dir), ".hidden/");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
