//! The page body editor: one TextEdit with Markdown colors, images painted into their rows,
//! a `[[` menu for page links, and Ctrl+click to follow links.

pub mod highlight;

use std::sync::Arc;

use eframe::egui::{
    self, Align2, CornerRadius, CursorIcon, Event, Frame, Id, Key, Modifiers, Order, Rect, Sense, TextEdit, Ui, pos2,
    text::{CCursor, CCursorRange},
    vec2,
};

use crate::api::Summary;
use crate::doc::{Links, inline};
use crate::images::Images;
use crate::theme::{Theme, W, parts};

/// The open `[[` menu: where `[[` starts, the typed query and the highlighted row.
#[derive(Clone, Debug, Default)]
pub struct LinkMenu {
    pub start: usize,
    pub query: String,
    pub index: usize,
}

#[derive(Default)]
pub struct Body {
    pub text: String,
    pub menu: Option<LinkMenu>,
}

pub struct Input<'a> {
    pub t: &'a Theme,
    pub links: &'a Links,
    pub pages: &'a [Summary],
    pub page_id: &'a str,
    pub images: &'a Images,
    pub read_only: bool,
}

#[derive(Default)]
pub struct Output {
    pub changed: bool,
    pub open_page: Option<String>,
    pub open_url: Option<String>,
    pub create_page: Option<String>,
    /// Image sources in the text, to load.
    pub sources: Vec<String>,
    pub focused: bool,
    /// Shift+Tab asks to go back to the title.
    pub to_title: bool,
}

#[derive(Clone)]
enum Pick {
    Page(String),
    Create(String),
}

/// Screenshots only: the hidden window never gets keyboard focus, so the menu acts as if it had it.
pub static ASSUME_FOCUS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn editor_id(page_id: &str) -> Id {
    Id::unique(("body", page_id))
}

fn char_index(text: &str, byte: usize) -> usize {
    text[..byte.min(text.len())].chars().count()
}

fn byte_index(text: &str, ci: usize) -> usize {
    text.char_indices().nth(ci).map_or(text.len(), |(b, _)| b)
}

fn set_cursor(ctx: &egui::Context, id: Id, ci: usize) {
    if let Some(mut state) = TextEdit::load_state(ctx, id) {
        state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(ci))));
        TextEdit::store_state(ctx, id, state);
    }
}

/// True when the cursor's line starts with a space or a tab. Shift+Tab moves that line out instead.
fn indented(ctx: &egui::Context, id: Id, text: &str) -> bool {
    let cursor = TextEdit::load_state(ctx, id)
        .and_then(|s| s.cursor.char_range())
        .map_or(0, |r| byte_index(text, r.primary.index.0));
    let line_start = text[..cursor].rfind('\n').map_or(0, |i| i + 1);
    text[line_start..].starts_with([' ', '\t'])
}

/// The `[[query` right before the cursor on the same line, if any.
fn menu_at(text: &str, cursor: usize) -> Option<(usize, String)> {
    let line_start = text[..cursor].rfind('\n').map_or(0, |i| i + 1);
    let before = &text[line_start..cursor];
    let open = before.rfind("[[")?;
    let query = &before[open + 2..];
    if query.contains("]]") || query.chars().count() > 60 || before[..open].ends_with('\\') {
        return None;
    }
    Some((line_start + open, query.to_string()))
}

fn candidates(pages: &[Summary], page_id: &str, query: &str) -> Vec<(Pick, String)> {
    let q = query.trim().to_lowercase();
    let mut out: Vec<(Pick, String)> = pages
        .iter()
        .filter(|p| p.id != page_id && !p.title.trim().is_empty() && p.title.to_lowercase().contains(&q))
        .take(8)
        .map(|p| (Pick::Page(p.title.clone()), p.title.clone()))
        .collect();
    let exact = pages.iter().any(|p| p.title.trim().to_lowercase() == q);
    if !q.is_empty() && !exact {
        out.push((
            Pick::Create(query.trim().to_string()),
            format!("Create page \u{201c}{}\u{201d}", query.trim()),
        ));
    }
    out
}

/// Wraps the selection in `mark`, or inserts `mark mark` and puts the cursor between.
fn wrap_selection(body: &mut Body, ctx: &egui::Context, id: Id, mark: &str) -> bool {
    let Some(range) = TextEdit::load_state(ctx, id).and_then(|s| s.cursor.char_range()) else {
        return false;
    };
    let [a, b] = range.sorted_cursors();
    let (from, to) = (byte_index(&body.text, a.index.0), byte_index(&body.text, b.index.0));
    let inner = body.text[from..to].to_string();
    body.text.replace_range(from..to, &format!("{mark}{inner}{mark}"));
    let ci = char_index(&body.text, to + 2 * mark.len());
    let start = if from == to { a.index.0 + mark.chars().count() } else { ci };
    set_cursor(ctx, id, start);
    true
}

/// The page link or web link under char index `ci`.
fn link_at(text: &str, ci: usize, links: &Links) -> (Option<String>, Option<String>) {
    let at = byte_index(text, ci);
    let line_start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[at..].find('\n').map_or(text.len(), |i| at + i);
    let line = &text[line_start..line_end];
    let rel = at - line_start;
    for span in inline::parse(line) {
        let hit = span.range.start <= rel && rel <= span.range.end;
        if !hit {
            continue;
        }
        match span.kind {
            inline::Kind::PageLink(_) => return (links.resolve(&line[span.range]), None),
            inline::Kind::Text(m) if m.link.is_some() => return (None, m.link),
            _ => {}
        }
    }
    (None, None)
}

pub fn show(ui: &mut Ui, body: &mut Body, input: &Input) -> Output {
    let ctx = ui.ctx().clone();
    let t = input.t;
    let id = editor_id(input.page_id);
    let mut out = Output::default();
    let focused = ctx.memory(|m| m.has_focus(id));

    // Keys the menu and the shortcuts own. They are taken before the TextEdit sees them.
    let mut pick: Option<Pick> = None;
    if focused && body.menu.is_none() && !indented(&ctx, id, &body.text) {
        out.to_title = ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Tab));
    }
    if focused && !input.read_only {
        if let Some(menu) = body.menu.as_mut() {
            let list = candidates(input.pages, input.page_id, &menu.query);
            let n = list.len();
            ctx.input_mut(|i| {
                if n > 0 && i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                    menu.index = (menu.index + 1) % n;
                }
                if n > 0 && i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                    menu.index = (menu.index + n - 1) % n;
                }
                if n > 0 && (i.consume_key(Modifiers::NONE, Key::Enter) || i.consume_key(Modifiers::NONE, Key::Tab)) {
                    pick = list.get(menu.index).map(|(p, _)| p.clone());
                }
            });
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                body.menu = None;
            }
        }
        let (bold, italic) = ctx.input_mut(|i| (i.consume_key(Modifiers::COMMAND, Key::B), i.consume_key(Modifiers::COMMAND, Key::I)));
        if bold {
            out.changed |= wrap_selection(body, &ctx, id, "**");
        }
        if italic {
            out.changed |= wrap_selection(body, &ctx, id, "*");
        }
    }
    if let (Some(p), Some(menu)) = (pick, body.menu.take()) {
        let cursor = (menu.start + 2 + menu.query.len()).min(body.text.len());
        let title = match p {
            Pick::Page(title) => title,
            Pick::Create(title) => {
                out.create_page = Some(title.clone());
                title
            }
        };
        let insert = format!("[[{title}]] ");
        body.text.replace_range(menu.start..cursor, &insert);
        set_cursor(&ctx, id, char_index(&body.text, menu.start + insert.len()));
        out.changed = true;
    }

    let width = ui.available_width();
    let images = input.images;
    let links = input.links;
    let resolves = |label: &str| links.resolve(label).is_some();
    let image_height = |src: &str| images.size(src, width).y;
    let mut layouter = |ui: &Ui, text: &dyn egui::TextBuffer, wrap: f32| -> Arc<egui::Galley> {
        let style = highlight::Style {
            t,
            resolves: &resolves,
            image_height: &image_height,
        };
        ui.fonts_mut(|f| f.layout_job(highlight::job(text.as_str(), &style, wrap)))
    };
    let edit = TextEdit::multiline(&mut body.text)
        .id(id)
        .frame(Frame::NONE)
        .margin(vec2(0.0, 0.0))
        .desired_width(f32::INFINITY)
        .desired_rows(12)
        .lock_focus(true)
        .interactive(!input.read_only)
        .hint_text("Write here. Type [[ to link a page. Drop or paste an image.")
        .layouter(&mut layouter);
    let res = edit.show(ui);
    out.changed |= res.response.response.changed();
    out.focused = res.response.response.has_focus();

    // Images, painted into the tall rows the layouter made for them.
    let text = &body.text;
    for line in highlight::lines(text) {
        let highlight::Kind::Image(src) = &line.kind else { continue };
        out.sources.push(src.clone());
        let row = res.galley.pos_from_cursor(CCursor::new(char_index(text, line.start + line.prefix)));
        // A long label wraps. The last row of the line is the tall one.
        let last = res.galley.pos_from_cursor(CCursor::new(char_index(text, line.end)));
        let top = res.galley_pos + vec2(row.min.x, last.min.y) + vec2(0.0, highlight::IMAGE_LABEL + highlight::IMAGE_PAD * 0.5);
        let size = images.size(src, (width - row.min.x).max(80.0));
        images.paint(ui, t, src, Rect::from_min_size(top, size));
    }

    // Ctrl+click follows page links and web links.
    let r = &res.response.response;
    let command = ctx.input(|i| i.modifiers.command);
    if let Some(pos) = r.hover_pos().filter(|_| command) {
        let ci = res.galley.cursor_from_pos(pos - res.galley_pos).index.0;
        let (page, url) = link_at(text, ci, links);
        if page.is_some() || url.is_some() {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
            if r.clicked() {
                out.open_page = page;
                out.open_url = url;
            }
        }
    }

    // The `[[` menu follows the cursor.
    let cursor = res.cursor_range.map(|c| byte_index(text, c.primary.index.0));
    let focused = out.focused || ASSUME_FOCUS.load(std::sync::atomic::Ordering::Relaxed);
    let found = cursor.filter(|_| focused && !input.read_only).and_then(|c| menu_at(text, c));
    body.menu = match (found, body.menu.take()) {
        (Some((start, query)), Some(old)) if old.start == start => Some(LinkMenu {
            index: if old.query == query { old.index } else { 0 },
            start,
            query,
        }),
        (Some((start, query)), _) => Some(LinkMenu { start, query, index: 0 }),
        (None, _) => None,
    };
    if let (Some(menu), Some(c)) = (&body.menu, res.cursor_range) {
        let caret = res.galley.pos_from_cursor(c.primary);
        let at = res.galley_pos + vec2(caret.min.x, caret.max.y + 4.0);
        if let Some(p) = link_menu(&ctx, t, at, menu, input) {
            let insert_pick = match p {
                Pick::Page(title) => title,
                Pick::Create(title) => {
                    out.create_page = Some(title.clone());
                    title
                }
            };
            let end = c_byte(text, c.primary.index.0);
            let insert = format!("[[{insert_pick}]] ");
            body.text.replace_range(menu.start..end, &insert);
            set_cursor(&ctx, id, char_index(&body.text, menu.start + insert.len()));
            ctx.memory_mut(|m| m.request_focus(id));
            body.menu = None;
            out.changed = true;
        }
    }
    out
}

fn c_byte(text: &str, ci: usize) -> usize {
    byte_index(text, ci)
}

/// Draws the menu. Returns a row picked with the mouse.
fn link_menu(ctx: &egui::Context, t: &Theme, at: egui::Pos2, menu: &LinkMenu, input: &Input) -> Option<Pick> {
    let list = candidates(input.pages, input.page_id, &menu.query);
    let mut picked = None;
    egui::Area::new(Id::unique("link-menu"))
        .order(Order::Foreground)
        .fixed_pos(at)
        .show(ctx, |ui| {
            parts::float_frame(t).inner_margin(6).show(ui, |ui| {
                ui.set_width(300.0);
                if list.is_empty() {
                    let (rect, _) = ui.allocate_exact_size(vec2(288.0, 30.0), Sense::hover());
                    parts::text(
                        ui.painter(),
                        rect.left_center() + vec2(10.0, 0.0),
                        Align2::LEFT_CENTER,
                        "Type a page title",
                        W::Medium,
                        13.0,
                        t.muted,
                    );
                }
                for (i, (p, label)) in list.iter().enumerate() {
                    let (rect, resp) = ui.allocate_exact_size(vec2(288.0, 30.0), Sense::click());
                    let on = i == menu.index || resp.hovered();
                    if on {
                        ui.painter().rect_filled(rect, CornerRadius::same(6), t.hl_med);
                    }
                    let (ic_color, text_color) = match p {
                        Pick::Page(_) => (t.iris, t.text),
                        Pick::Create(_) => (t.foam, t.subtle),
                    };
                    ui.painter().circle_filled(pos2(rect.min.x + 14.0, rect.center().y), 3.0, ic_color);
                    let shown = parts::fit(ui.painter(), label, W::Medium, 13.0, 250.0);
                    parts::text(
                        ui.painter(),
                        pos2(rect.min.x + 26.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        &shown,
                        W::Medium,
                        13.0,
                        text_color,
                    );
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        picked = Some(p.clone());
                    }
                }
            });
        });
    picked
}

/// Files dropped on the window this frame: (bytes, file name).
pub fn dropped_images(ctx: &egui::Context) -> Vec<(Vec<u8>, String)> {
    let paths: Vec<std::path::PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
    paths
        .into_iter()
        .filter_map(|p| {
            let name = p.file_name()?.to_string_lossy().to_string();
            Some((std::fs::read(&p).ok()?, name))
        })
        .collect()
}

/// True when Ctrl+V came without text, so the clipboard may hold an image.
pub fn pasted_without_text(ctx: &egui::Context) -> bool {
    ctx.input(|i| {
        let pressed = i
            .events
            .iter()
            .any(|e| matches!(e, Event::Key { key: Key::V, pressed: true, modifiers, .. } if modifiers.command));
        let text = i.events.iter().any(|e| matches!(e, Event::Paste(_)));
        pressed && !text
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_opens_after_double_bracket() {
        assert_eq!(menu_at("see [[Road", 10), Some((4, "Road".into())));
        assert_eq!(menu_at("see [[Road]] x", 14), None);
        assert_eq!(menu_at("[[a\nb", 5), None);
        assert_eq!(menu_at("x \\[[a", 6), None);
    }

    #[test]
    fn finds_links_under_the_pointer() {
        let id = "11111111-1111-4111-8111-111111111111";
        let links = Links::new(vec![(id.into(), "Plan".into())]);
        let text = "go [[Plan]] or [site](https://soroi.dev)";
        assert_eq!(link_at(text, 7, &links).0.as_deref(), Some(id));
        assert_eq!(link_at(text, 17, &links).1.as_deref(), Some("https://soroi.dev"));
        assert_eq!(link_at(text, 1, &links), (None, None));
    }
}
