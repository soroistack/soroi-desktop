use std::ops::Range;

use eframe::egui::{
    self, Align, Align2, CornerRadius, CursorIcon, FontSelection, Id, Layout, Modifiers, Rect, ScrollArea, Sense, Stroke,
    StrokeKind, TextEdit, Ui, UiBuilder, pos2,
    text::{LayoutJob, TextFormat, TextWrapping},
    vec2,
};

use super::files::{HEAD_H, ROW_H, empty};
use super::glyph;
use crate::app::{App, FIND_ID};
use crate::date;
use crate::format;
use crate::fs::{self, Entry, Tab};
use crate::search::text::Line;
use crate::search::{Reading, Scope, index, matcher};
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, font};

const GAP: f32 = 16.0;
const PAD: f32 = 14.0;
const SIZE_W: f32 = 76.0;
const DATE_W: f32 = 92.0;
const MENU_W: f32 = 230.0;
/// With room for the matching line under the name.
pub const TALL_ROW_H: f32 = 48.0;

const INSIDE: &str = "Text inside";

/// The query field. It takes the place of the breadcrumb.
pub fn field(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    let Some(s) = app.search.as_mut() else { return };
    let id = Id::unique(FIND_ID);
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    let p = ui.painter().clone();
    let stroke = if focused { Stroke::new(1.5, t.iris) } else { Stroke::new(1.0, t.hl_med) };
    p.rect(rect, CornerRadius::same(8), t.surface, stroke, StrokeKind::Inside);
    parts::icon(&p, pos2(rect.min.x + 18.0, rect.center().y), Icon::Search, 14.0, if focused { t.iris } else { t.muted });
    let ks = parts::kbd_size(&p, "Esc");
    let chip_w = 34.0 + parts::text_size(&p, INSIDE, W::SemiBold, 12.0).x;
    let chip = Rect::from_min_size(pos2(rect.max.x - 22.0 - ks.x - chip_w, rect.center().y - 11.0), vec2(chip_w, 22.0));
    let inner = Rect::from_min_max(pos2(rect.min.x + 34.0, rect.min.y + 1.0), pos2(chip.min.x - 8.0, rect.max.y - 1.0));
    let hint = if s.inside { "Search names and the text in files" } else { "Search files and folders by name" };
    let hint = egui::RichText::new(hint).font(font(W::Medium, 13.0)).color(t.muted);
    let edit = TextEdit::singleline(&mut s.text)
        .id(id)
        .frame(egui::Frame::NONE)
        .hint_text(hint)
        .font(FontSelection::from(font(W::Medium, 13.0)))
        .text_color(t.text)
        .align(Align2::LEFT_CENTER)
        .desired_width(inner.width());
    let resp = ui.put(inner, edit);
    if std::mem::take(&mut s.focus) {
        resp.request_focus();
        // Typing goes on at the end of the text.
        if let Some(mut st) = TextEdit::load_state(ui.ctx(), id) {
            let end = egui::text::CCursor::new(s.text.chars().count());
            st.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
            st.store(ui.ctx(), id);
        }
    }
    let on = s.inside;
    let toggle = ui.interact(chip, id.with("inside"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let (fill, tc) = match (on, toggle.hovered()) {
        (true, _) => (Theme::tint(t.iris, 0.16), t.iris),
        (_, true) => (t.overlay, t.text),
        _ => (egui::Color32::TRANSPARENT, t.subtle),
    };
    p.rect_filled(chip, CornerRadius::same(5), fill);
    parts::icon(&p, pos2(chip.min.x + 15.0, chip.center().y), Icon::Doc, 13.0, tc);
    parts::text(&p, pos2(chip.min.x + 26.0, chip.center().y), Align2::LEFT_CENTER, INSIDE, W::SemiBold, 12.0, tc);
    let k = parts::kbd(&p, t, pos2(rect.max.x - 10.0 - ks.x, rect.center().y), "Esc");
    let close = ui.interact(k.expand(4.0), id.with("close"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    if resp.changed() {
        app.ask_search();
    }
    let about = if on { "Search names only" } else { "Search the text in files too. It reads the disk, so it is slower." };
    if toggle.on_hover_text(format!("{about} {}", parts::key_hint("Ctrl Shift F"))).clicked() {
        app.set_inside(!on);
    }
    if close.on_hover_text("Close the search").clicked() {
        app.close_search(ui.ctx());
    }
}

pub fn toolbar(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    let Some(scope) = app.search.as_ref().map(|s| s.scope) else { return };
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)));
    let ui = &mut child;
    ui.spacing_mut().item_spacing.x = 10.0;
    let labels = Tab::ALL.map(Tab::label);
    let on = Tab::ALL.iter().position(|x| *x == app.tab).unwrap_or(0);
    let scope_button = parts::text_size(ui.painter(), scope.label(), W::SemiBold, 12.0).x + 34.0;
    let tabs = vec2(ui.available_width() - scope_button, rect.height());
    let picked = ui.allocate_ui_with_layout(tabs, Layout::left_to_right(Align::Center), |ui| parts::segmented(ui, t, "tabs", &labels, on));
    if let Some(i) = picked.inner {
        app.set_tab(Tab::ALL[i]);
    }
    let scopes = Scope::ALL.map(Scope::label);
    let at = Scope::ALL.iter().position(|x| *x == scope).unwrap_or(0);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let p = ui.painter().clone();
        let full: f32 = scopes.iter().map(|s| parts::text_size(&p, s, W::SemiBold, 12.0).x + 24.0).sum::<f32>() + 10.0;
        let ks = parts::kbd_size(&p, "Tab");
        if ui.available_width() > full + ks.x + 12.0 {
            let pick = ui.allocate_ui_with_layout(vec2(full, rect.height()), Layout::left_to_right(Align::Center), |ui| parts::segmented(ui, t, "scope", &scopes, at));
            if let Some(i) = pick.inner {
                app.set_scope(Scope::ALL[i]);
            }
            let (r, _) = ui.allocate_exact_size(ks, Sense::hover());
            parts::kbd(&p, t, r.left_center(), "Tab");
        } else if parts::button(ui, t, scopes[at], parts::Btn::Secondary, None, None).on_hover_text("Where to search (Tab)").clicked() {
            app.set_scope(Scope::ALL[(at + 1) % Scope::ALL.len()]);
        }
    });
}

enum Act {
    Open(Entry),
    Show(String),
    Click(String, Modifiers),
    SelectIfNot(String),
    ClearSel,
    Copy,
    Cut,
    CopyPath,
    Trash,
}

/// Left edges and widths of the name, folder, size and date columns.
/// A narrow table leaves out the size and the date. They get no width.
fn layout(rect: Rect) -> ([f32; 4], [f32; 4]) {
    let (size, date, gaps) = if rect.width() < 540.0 { (0.0, 0.0, 1.0) } else { (SIZE_W, DATE_W, 3.0) };
    let free = (rect.width() - size - date - GAP * gaps - PAD * 2.0).max(200.0);
    let ws = [free * 0.46, free * 0.54, size, date];
    let mut xs = [0.0; 4];
    let mut x = rect.left() + PAD;
    for i in 0..4 {
        xs[i] = x;
        x += ws[i] + GAP;
    }
    (xs, ws)
}

pub fn table(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    let p = ui.painter().clone();
    p.rect_filled(rect, CornerRadius::same(10), t.surface);
    let head = Rect::from_min_size(rect.min, vec2(rect.width(), HEAD_H));
    let (xs, ws) = layout(rect);
    for (i, title) in ["Name", "Folder", "Size", "Modified"].into_iter().enumerate().filter(|(i, _)| ws[*i] > 0.0) {
        let (x, a) = match i {
            0 => (xs[0] + 24.0, Align2::LEFT_CENTER),
            2 => (xs[2] + ws[2], Align2::RIGHT_CENTER),
            _ => (xs[i], Align2::LEFT_CENTER),
        };
        parts::text(&p, pos2(x, head.center().y), a, title, W::Medium, 12.0, t.subtle);
    }
    p.hline(rect.x_range().shrink(8.0), head.max.y, Stroke::new(1.0, t.hl_low.lerp_to_gamma(t.hl_med, 0.5)));
    let body = Rect::from_min_max(pos2(rect.min.x, head.max.y + 4.0), pos2(rect.max.x, rect.max.y - 6.0));
    app.table.view_h = body.height();

    let mut acts = Vec::new();
    if ui.interact(body, Id::unique("find-bg"), Sense::click()).clicked() {
        acts.push(Act::ClearSel);
    }
    if app.table.rows.is_empty() {
        let (head, sub) = empty_message(app);
        empty(ui, t, body, &head, &sub);
        return;
    }
    let text = app.search.as_ref().map(|s| s.text.clone()).unwrap_or_default();
    let words = matcher::words(&text);
    let Some(open) = app.search.as_ref() else { return };
    let row_h = if open.inside { TALL_ROW_H } else { ROW_H };
    let lines = &open.lines;
    let mut scroll = ScrollArea::vertical().id_salt("find").auto_shrink([false, false]);
    if std::mem::take(&mut app.table.scroll_to_cursor)
        && let Some(i) = app.sel.cursor.as_ref().and_then(|n| app.table.rows.iter().position(|&i| app.listing.entries.get(i).is_some_and(|e| &e.name == n)))
    {
        let (top, off) = (i as f32 * row_h, app.table.offset);
        if top < off {
            scroll = scroll.vertical_scroll_offset(top);
        } else if top + row_h > off + body.height() {
            scroll = scroll.vertical_scroll_offset(top + row_h - body.height());
        }
    }
    let now = date::now();
    let picking = app.picking();
    let (rows, entries, sel, home) = (&app.table.rows, &app.listing.entries, &app.sel, &app.home);
    let out = ui
        .scope_builder(UiBuilder::new().max_rect(body), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            scroll.show_rows(ui, row_h, rows.len(), |ui, range| {
                for &i in &rows[range] {
                    let Some(e) = entries.get(i) else { continue };
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
                    let on = sel.names.contains(&e.name);
                    let cursor = sel.cursor.as_deref() == Some(e.name.as_str());
                    let folder = e.path.parent().map(|d| fs::tilde(d, home)).unwrap_or_default();
                    paint_row(ui, t, r, e, &folder, &words, lines.get(&e.name), [on, cursor, resp.hovered()], now);
                    if resp.double_clicked() {
                        acts.push(Act::Open(e.clone()));
                    } else if resp.clicked() {
                        acts.push(Act::Click(e.name.clone(), ui.input(|i| i.modifiers)));
                    }
                    if resp.secondary_clicked() {
                        acts.push(Act::SelectIfNot(e.name.clone()));
                    }
                    resp.context_menu(|ui| menu(ui, t, &mut acts, e, picking));
                }
            })
        })
        .inner;
    app.table.offset = out.state.clamped_offset().y;

    let ctx = ui.ctx().clone();
    for a in acts {
        match a {
            Act::Open(e) => {
                app.sel.only(&e.name);
                app.open_path(&ctx, &e);
            }
            Act::Show(n) => {
                app.sel.only(&n);
                app.show_in_folder(&ctx);
            }
            Act::Click(n, m) => app.click(&n, m),
            Act::SelectIfNot(n) => {
                if !app.sel.names.contains(&n) {
                    app.sel.only(&n);
                }
            }
            Act::ClearSel => app.sel.clear(),
            Act::Copy => app.copy(&ctx, false),
            Act::Cut => app.copy(&ctx, true),
            Act::CopyPath => app.copy_path(&ctx),
            Act::Trash => app.trash_selected(&ctx),
        }
    }
}

fn menu(ui: &mut Ui, t: &Theme, acts: &mut Vec<Act>, e: &Entry, picking: bool) {
    let mut item = |ui: &mut Ui, ic, label: &str, hint: Option<&str>, danger, act| {
        let hint = hint.map(parts::key_hint);
        if parts::menu_item(ui, t, ic, label, hint.as_deref(), danger, MENU_W).clicked() {
            acts.push(act);
            ui.close();
        }
    };
    let (ic, open) = match (e.dir, picking) {
        (true, _) => (Icon::Folder, "Open"),
        (false, true) => (Icon::Check, "Pick"),
        (false, false) => (Icon::Link, "Open in default app"),
    };
    item(ui, ic, open, Some("Enter"), false, Act::Open(e.clone()));
    item(ui, Icon::Folder, "Show in its folder", Some("Ctrl Enter"), false, Act::Show(e.name.clone()));
    if picking {
        item(ui, Icon::Copy, "Copy path", Some("Ctrl Shift C"), false, Act::CopyPath);
        return;
    }
    item(ui, Icon::Cut, "Cut", Some("Ctrl X"), false, Act::Cut);
    item(ui, Icon::Copy, "Copy", Some("Ctrl C"), false, Act::Copy);
    item(ui, Icon::Copy, "Copy path", Some("Ctrl Shift C"), false, Act::CopyPath);
    item(ui, Icon::Trash, "Move to trash", Some("Del"), true, Act::Trash);
}

/// `14.2 million files and folders`.
fn amount(n: usize) -> String {
    match n {
        1 => "1 file or folder".into(),
        0..10_000 => format!("{n} files and folders"),
        10_000..1_000_000 => format!("{} thousand files and folders", n / 1000),
        _ => format!("{:.1} million files and folders", n as f64 / 1e6),
    }
}

fn empty_message(app: &App) -> (String, String) {
    let Some(s) = &app.search else { return Default::default() };
    let st = app.search_status();
    let where_ = match s.scope {
        Scope::Everywhere => "everywhere".to_string(),
        Scope::Home => "in your home folder".to_string(),
        Scope::Here if app.dir == app.home => "in your home folder".into(),
        Scope::Here => format!("in {}", fs::tilde(&app.dir, &app.home)),
    };
    let seen = if st.building { format!("Reading the disk for the first time: {} so far", amount(st.entries)) } else { String::new() };
    if matcher::words(&s.text).is_empty() {
        let sub = if st.building {
            seen
        } else if s.inside {
            "Type a part of a name, or text from a file. Text must match as you write it, in any case.".into()
        } else { "Type a part of a name. More words narrow it down, and they match folders too.".into() };
        let head = if st.building || st.entries == 0 { format!("Search {where_}") } else { format!("Search {} {where_}", amount(st.entries)) };
        // The count is for the whole index, so it only fits the widest scope.
        let head = if s.scope == Scope::Everywhere { head } else { format!("Search {where_}") };
        return (head, sub);
    }
    if s.answer.is_none() || st.building {
        return ("Searching".into(), seen);
    }
    match s.answer.and_then(|a| a.reading) {
        Some(r) if r.short => return ("No name matches".into(), "Text needs two characters or more.".into()),
        Some(r) if !r.over => return ("No name matches, reading files".into(), read_so_far(r)),
        _ => {}
    }
    let mut tips = Vec::new();
    if !s.inside {
        tips.push("Text inside looks in the files too.");
    }
    if s.scope != Scope::Everywhere {
        tips.push("Tab searches everywhere.");
    }
    if app.tab != Tab::All {
        tips.push("Only one kind shows, All shows the rest.");
    }
    if s.inside {
        tips.push("Binary files, files over 8 MB and folders like node_modules are not read.");
    }
    (format!("Nothing {where_} matches \u{201c}{}\u{201d}", s.text.trim()), tips.join(" "))
}

/// The places in `name` that the words match, without overlaps.
fn marks(name: &str, words: &[Vec<u8>]) -> Vec<Range<usize>> {
    let folded = index::fold(name.as_bytes());
    let mut v: Vec<Range<usize>> = words
        .iter()
        .filter_map(|w| folded.windows(w.len()).position(|x| x == &w[..]).map(|i| i..i + w.len()))
        .filter(|r| name.is_char_boundary(r.start) && name.is_char_boundary(r.end))
        .collect();
    v.sort_by_key(|r| r.start);
    let mut out: Vec<Range<usize>> = Vec::new();
    for r in v {
        match out.last_mut() {
            Some(l) if r.start <= l.end => l.end = l.end.max(r.end),
            _ => out.push(r),
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn paint_row(ui: &Ui, t: &Theme, r: Rect, e: &Entry, folder: &str, words: &[Vec<u8>], line: Option<&Line>, [on, cursor, hover]: [bool; 3], now: i64) {
    let p = ui.painter();
    let fill = r.shrink2(vec2(6.0, 1.0));
    if on {
        p.rect_filled(fill, CornerRadius::same(6), Theme::tint(t.iris, 0.16));
        if cursor {
            p.rect_filled(Rect::from_min_size(pos2(fill.min.x, r.center().y - 8.0), vec2(3.0, 16.0)), CornerRadius::same(2), t.iris);
        }
    } else if hover {
        p.rect_filled(fill, CornerRadius::same(6), t.overlay);
    }
    let (xs, ws) = layout(r);
    let mid = r.center().y - if line.is_some() { 9.0 } else { 0.0 };
    let bg = if on { t.surface.lerp_to_gamma(t.iris, 0.16) } else { t.surface };
    glyph(p, t, pos2(xs[0] + 8.0, mid), e, 16.0, bg);

    let name = e.base();
    let plain = if e.broken { t.love } else if e.hidden() { t.subtle } else { t.text };
    let fmt = |w, color, background| TextFormat { font_id: font(w, 13.0), color, background, ..Default::default() };
    let mut job = LayoutJob::default();
    let mut at = 0;
    for m in marks(name, words) {
        job.append(&name[at..m.start], 0.0, fmt(W::Medium, plain, egui::Color32::TRANSPARENT));
        job.append(&name[m.clone()], 0.0, fmt(W::Bold, t.readable(t.gold, bg), Theme::tint(t.gold, 0.14)));
        at = m.end;
    }
    job.append(&name[at..], 0.0, fmt(W::Medium, plain, egui::Color32::TRANSPARENT));
    job.wrap = TextWrapping::truncate_at_width(ws[0] - 24.0 - if e.link { 18.0 } else { 0.0 });
    let g = p.layout_job(job);
    let end = xs[0] + 24.0 + g.size().x;
    p.galley(pos2(xs[0] + 24.0, mid - g.size().y / 2.0), g, plain);
    if e.link {
        parts::icon(p, pos2(end + 10.0, mid), Icon::Link, 11.0, t.muted);
    }

    parts::text(p, pos2(xs[1], mid), Align2::LEFT_CENTER, &cut_start(p, folder, ws[1]), W::Medium, 12.0, t.subtle);
    if !e.dir && ws[2] > 0.0 {
        parts::text(p, pos2(xs[2] + ws[2], mid), Align2::RIGHT_CENTER, &format::size(e.size), W::Mono, 12.0, t.subtle);
    }
    if ws[3] > 0.0 {
        parts::text(p, pos2(xs[3], mid), Align2::LEFT_CENTER, &date::short(e.modified, now), W::Medium, 12.0, t.subtle);
    }
    if let Some(l) = line {
        let fmt = |color, background| TextFormat { font_id: font(W::Mono, 11.0), color, background, ..Default::default() };
        let none = egui::Color32::TRANSPARENT;
        let mut job = LayoutJob::default();
        job.append(&format!("{}  ", l.number), 0.0, fmt(t.muted, none));
        job.append(&l.text[..l.mark.start], 0.0, fmt(t.subtle, none));
        job.append(&l.text[l.mark.clone()], 0.0, fmt(t.readable(t.gold, bg), Theme::tint(t.gold, 0.14)));
        job.append(&l.text[l.mark.end..], 0.0, fmt(t.subtle, none));
        job.wrap = TextWrapping::truncate_at_width(r.width() - PAD * 2.0 - 24.0);
        let g = p.layout_job(job);
        p.galley(pos2(xs[0] + 24.0, r.center().y + 10.0 - g.size().y / 2.0), g, t.subtle);
    }
}

/// Drops the first folders of a long path. The last ones say the most.
fn cut_start(p: &egui::Painter, path: &str, room: f32) -> String {
    let fits = |s: &str| parts::text_size(p, s, W::Medium, 12.0).x <= room;
    if fits(path) {
        return path.to_string();
    }
    let mut rest = path;
    while let Some(i) = rest[1..].find('/') {
        rest = &rest[i + 1..];
        let s = format!("\u{2026}{rest}");
        if fits(&s) {
            return s;
        }
        if rest.len() < 2 {
            break;
        }
    }
    // One folder name that is too long by itself.
    let chars: Vec<char> = path.chars().collect();
    let keep = (1..chars.len()).find(|&n| fits(&chars[n..].iter().collect::<String>())).unwrap_or(chars.len() - 1);
    format!("\u{2026}{}", chars[(keep + 1).min(chars.len())..].iter().collect::<String>())
}

fn read_so_far(r: Reading) -> String {
    if r.of == 0 { "Picking the files to read".into() } else { format!("{} of {} files read", thousands(r.done), thousands(r.of)) }
}

/// `1 234 567`.
fn thousands(n: usize) -> String {
    super::details::group(n as u64)
}

/// What the top bar says: how many match and how long it took, or what the index does.
pub fn status(app: &App) -> (String, bool) {
    let st = app.search_status();
    if st.building {
        return (format!("Indexing, {}", amount(st.entries)), true);
    }
    let Some(a) = app.search.as_ref().and_then(|s| s.answer) else { return (String::new(), st.refreshing) };
    let Some(r) = a.reading else {
        let ms = a.took.as_millis().max(1);
        let names = if a.total > a.shown { format!("Best {} of {}", a.shown, a.total) } else { format::count(a.total, "match", "matches") };
        return (format!("{names} \u{b7} {ms} ms"), st.refreshing);
    };
    let names = if a.total > a.shown { format!("Best {} of {} names", a.shown, thousands(a.total)) } else { format::count(a.total, "name", "names") };
    let texts = if r.full { format!("first {} with the text", a.texts) } else { format!("{} with the text", a.texts) };
    let rest = match r {
        Reading { short: true, .. } => return (format!("{names} \u{b7} text needs two characters"), st.refreshing),
        Reading { over: true, .. } => format!("{:.1} s", a.took.as_secs_f32()),
        Reading { of: 0, .. } => "reading".into(),
        _ => format!("{}%", r.done * 100 / r.of),
    };
    (format!("{names} \u{b7} {texts} \u{b7} {rest}"), st.refreshing || !r.over)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_merge_and_keep_to_characters() {
        let w = |s: &str| matcher::words(s);
        assert_eq!(marks("Main.rs", &w("main rs")), vec![0..4, 5..7]);
        assert_eq!(marks("abcd", &w("ab bc")), vec![0..3]);
        assert_eq!(marks("ÕHTU.txt", &w("õhtu")), vec![0..5]);
        assert!(marks("x", &w("long")).is_empty());
    }
}
