//! The page editor's state and commands: cursor, selection, typing style, undo, clipboard and keys.
//! `view` draws the pages and turns mouse input into positions.

pub mod view;

use std::time::{Duration, Instant};

use eframe::egui::{self, Event, Key, Modifiers, text::CCursor};

use crate::doc::edit::Pos;
use crate::doc::{Align, Block, Doc, Kind, Style};
use crate::layout::{Layout, Look};
use crate::model::Document;

/// Edits within this time and at the cursor join one undo step.
const JOIN_TYPING: Duration = Duration::from_millis(1200);
const MAX_UNDO: usize = 300;

#[derive(Clone)]
struct Snapshot {
    doc: Doc,
    cursor: Pos,
    anchor: Pos,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    Typing,
    Deleting,
    Other,
}

pub struct Editor {
    pub doc_id: String,
    pub cursor: Pos,
    pub anchor: Pos,
    /// The x the cursor keeps while it moves up and down.
    h_pos: Option<f32>,
    /// The style for the next typed text, set by Ctrl+B with no selection and kept on an empty line.
    pub typing: Option<Style>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    last_step: Option<(Step, Instant, Pos)>,
    /// Text this app copied, with its blocks, so a paste here keeps the formatting.
    copied: Option<(String, Vec<Block>)>,
    pub follow: bool,
    pub blink: Instant,
    pub layout: Option<Layout>,
    /// Paragraph x positions on screen, from the last frame, for up and down.
    pub origin: egui::Pos2,
    pub dragging: bool,
    /// Takes the keyboard on the next frame.
    pub want_focus: bool,
}

/// What a key or command did to the document.
#[derive(Default)]
pub struct Outcome {
    pub changed: bool,
    pub open_url: Option<String>,
}

impl Editor {
    pub fn new(d: &Document) -> Editor {
        let start = d.doc.start();
        Editor {
            doc_id: d.id.clone(),
            cursor: start,
            anchor: start,
            h_pos: None,
            typing: None,
            undo: Vec::new(),
            redo: Vec::new(),
            last_step: None,
            copied: None,
            follow: true,
            blink: Instant::now(),
            layout: None,
            origin: egui::Pos2::ZERO,
            dragging: false,
            want_focus: true,
        }
    }

    pub fn has_selection(&self) -> bool {
        self.cursor != self.anchor
    }

    pub fn range(&self) -> (Pos, Pos) {
        (self.cursor.min(self.anchor), self.cursor.max(self.anchor))
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Keeps the positions valid after the doc changed elsewhere (sync).
    pub fn reset_to(&mut self, d: &Document) {
        self.cursor = d.doc.clamp(self.cursor);
        self.anchor = d.doc.clamp(self.anchor);
        self.undo.clear();
        self.redo.clear();
        self.last_step = None;
    }

    fn moved(&mut self, to: Pos, extend: bool) {
        self.cursor = to;
        if !extend {
            self.anchor = to;
        }
        self.typing = None;
        self.follow = true;
        self.blink = Instant::now();
    }

    /// Saves an undo step, unless this edit continues the last one.
    fn checkpoint(&mut self, d: &Document, step: Step) {
        let now = Instant::now();
        let joins = matches!(self.last_step, Some((s, at, pos)) if s == step && step != Step::Other && now - at < JOIN_TYPING && pos == self.cursor && !self.has_selection());
        if !joins {
            self.undo.push(Snapshot { doc: d.doc.clone(), cursor: self.cursor, anchor: self.anchor });
            if self.undo.len() > MAX_UNDO {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.last_step = Some((step, now, self.cursor));
    }

    fn after_edit(&mut self, d: &mut Document, at: Pos) {
        d.touch();
        self.cursor = at;
        self.anchor = at;
        self.follow = true;
        self.blink = Instant::now();
        if let Some((s, t, _)) = self.last_step {
            self.last_step = Some((s, t, at));
        }
    }

    pub fn undo(&mut self, d: &mut Document, redo: bool) -> bool {
        let Some(snap) = (if redo { self.redo.pop() } else { self.undo.pop() }) else { return false };
        let now = Snapshot { doc: d.doc.clone(), cursor: self.cursor, anchor: self.anchor };
        if redo {
            self.undo.push(now);
        } else {
            self.redo.push(now);
        }
        d.doc = snap.doc;
        d.touch();
        self.cursor = d.doc.clamp(snap.cursor);
        self.anchor = d.doc.clamp(snap.anchor);
        self.last_step = None;
        self.typing = None;
        self.follow = true;
        true
    }

    /// The style typed text gets here.
    pub fn typing_style(&self, d: &Document) -> Style {
        if let Some(s) = &self.typing {
            return s.clone();
        }
        let (a, _) = self.range();
        d.doc.para(a.block).map(|p| p.style_at(a.ch)).unwrap_or_default()
    }

    /// The styles under the selection, for the toolbar.
    pub fn styles(&self, d: &Document) -> Vec<Style> {
        if !self.has_selection() {
            return vec![self.typing_style(d)];
        }
        d.doc.styles_in(self.anchor, self.cursor)
    }

    fn delete_selection(&mut self, d: &mut Document) -> Pos {
        let (a, b) = self.range();
        d.doc.delete(a, b)
    }

    pub fn insert(&mut self, d: &mut Document, text: &str) {
        let style = self.typing_style(d);
        self.checkpoint(d, Step::Typing);
        let at = self.delete_selection(d);
        let end = d.doc.insert_text(at, text, &style);
        self.after_edit(d, end);
        // The look stays for the next character only while the paragraph is empty.
        self.typing = None;
    }

    pub fn paste(&mut self, d: &mut Document, text: &str) {
        let own = self.copied.as_ref().filter(|(t, _)| t.replace("\r\n", "\n").trim_end() == text.replace("\r\n", "\n").trim_end()).map(|(_, b)| b.clone());
        self.checkpoint(d, Step::Other);
        let at = self.delete_selection(d);
        let end = match own {
            Some(blocks) => d.doc.paste_blocks(at, &blocks),
            None => {
                let style = d.doc.para(at.block).map(|p| p.style_at(at.ch)).unwrap_or_default();
                // Pasted text keeps the font and size here, but not links or highlights.
                let style = Style { link: None, highlight: None, ..style };
                d.doc.insert_text(at, text, &style)
            }
        };
        self.after_edit(d, end);
    }

    pub fn copy(&mut self, d: &Document) -> Option<String> {
        if !self.has_selection() {
            return None;
        }
        let (a, b) = self.range();
        let blocks = d.doc.copy(a, b);
        let text = blocks
            .iter()
            .filter_map(|b| match b {
                Block::Para(p) => Some(p.text.clone()),
                Block::Other(v) => Some(crate::doc::json::node_text(v)),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        self.copied = Some((text.clone(), blocks));
        Some(text)
    }

    pub fn cut(&mut self, d: &mut Document) -> Option<String> {
        let text = self.copy(d)?;
        self.checkpoint(d, Step::Other);
        let at = self.delete_selection(d);
        self.after_edit(d, at);
        Some(text)
    }

    fn backspace(&mut self, d: &mut Document, word: bool) {
        if self.has_selection() {
            self.checkpoint(d, Step::Other);
            let at = self.delete_selection(d);
            return self.after_edit(d, at);
        }
        let at = self.cursor;
        self.checkpoint(d, Step::Deleting);
        let to = if at.ch == 0 {
            d.doc.join_back(at.block)
        } else {
            let from = if word { d.doc.word_step(at, false) } else { Pos::new(at.block, at.ch - 1) };
            d.doc.delete(from, at)
        };
        self.after_edit(d, to);
    }

    fn delete_forward(&mut self, d: &mut Document, word: bool) {
        if self.has_selection() {
            return self.backspace(d, false);
        }
        let at = self.cursor;
        self.checkpoint(d, Step::Other);
        let to = if at.ch >= d.doc.len_of(at.block) {
            d.doc.join_forward(at.block)
        } else {
            let end = if word { d.doc.word_step(at, true) } else { Pos::new(at.block, at.ch + 1) };
            d.doc.delete(at, end)
        };
        self.after_edit(d, to);
    }

    fn enter(&mut self, d: &mut Document, kind: EnterKind) {
        let style = self.typing_style(d);
        self.checkpoint(d, Step::Other);
        let at = self.delete_selection(d);
        let in_code = matches!(d.doc.para(at.block).map(|p| &p.kind), Some(Kind::Code { .. }));
        let to = match kind {
            EnterKind::Break => d.doc.insert_break(at, &style),
            EnterKind::Page => d.doc.insert_page_break(at),
            EnterKind::Split if in_code => d.doc.insert_text(at, "\n", &Style::default()),
            EnterKind::Split => d.doc.split(at),
        };
        self.after_edit(d, to);
        // A new empty line keeps the look of the text before it.
        if d.doc.para(to.block).is_some_and(|p| p.is_empty()) {
            self.typing = Some(style);
        }
    }

    /// Runs a change on the selection with one undo step.
    pub fn apply(&mut self, d: &mut Document, f: impl FnOnce(&mut Doc, Pos, Pos)) {
        self.checkpoint(d, Step::Other);
        let (a, b) = (self.anchor, self.cursor);
        f(&mut d.doc, a, b);
        d.touch();
        self.cursor = d.doc.clamp(self.cursor);
        self.anchor = d.doc.clamp(self.anchor);
        self.follow = true;
    }

    /// Changes the look of the selected text, or of the next typed text when nothing is selected.
    pub fn restyle(&mut self, d: &mut Document, f: impl Fn(&mut Style)) {
        if !self.has_selection() {
            let mut st = self.typing_style(d);
            f(&mut st);
            self.typing = Some(st);
            return;
        }
        self.apply(d, |doc, a, b| doc.restyle(a, b, &f));
    }

    /// Bold, italic and the like: on for all selected text, or off when all of it has it.
    pub fn toggle(&mut self, d: &mut Document, flag: fn(&mut Style) -> &mut bool) {
        let on = !self.styles(d).into_iter().all(|mut s| *flag(&mut s));
        self.restyle(d, move |s| *flag(s) = on);
    }

    pub fn set_kind(&mut self, d: &mut Document, kind: Kind) {
        self.apply(d, |doc, a, b| doc.set_kind(a, b, &kind));
    }

    pub fn set_align(&mut self, d: &mut Document, align: Option<Align>) {
        self.apply(d, |doc, a, b| doc.set_align(a, b, align));
    }

    pub fn toggle_list(&mut self, d: &mut Document, ordered: bool) {
        self.apply(d, |doc, a, b| doc.toggle_list(a, b, ordered));
    }

    pub fn page_break(&mut self, d: &mut Document) {
        self.enter(d, EnterKind::Page);
    }

    pub fn clear_format(&mut self, d: &mut Document) {
        self.restyle(d, |s| *s = Style { link: s.link.clone(), ..Style::default() });
    }

    pub fn select_all(&mut self, d: &Document) {
        self.anchor = d.doc.start();
        self.cursor = d.doc.end();
    }

    // ---- Moving ----

    fn galley_of(&self, block: usize) -> Option<&std::sync::Arc<egui::Galley>> {
        match &self.layout.as_ref()?.find(block)?.look {
            Look::Text { galley, .. } => Some(galley),
            _ => None,
        }
    }

    /// Up or down one line, across paragraphs, keeping the x position.
    fn vertical(&mut self, d: &Document, down: bool) -> Pos {
        let at = self.cursor;
        let Some(g) = self.galley_of(at.block).cloned() else { return at };
        let cur = CCursor::new(at.ch);
        let (next, h) = if down { g.cursor_down_one_row(&cur, self.h_pos) } else { g.cursor_up_one_row(&cur, self.h_pos) };
        let h = h.or(self.h_pos).or_else(|| Some(g.pos_from_cursor(cur).center().x));
        let last_row = g.layout_from_cursor(cur).row + 1 >= g.rows.len();
        let first_row = g.layout_from_cursor(cur).row == 0;
        let leaves = if down { last_row } else { first_row };
        let to = if !leaves {
            Pos::new(at.block, next.index.0)
        } else if let Some(j) = d.doc.next_para(at.block, down) {
            match self.galley_of(j) {
                Some(g2) => {
                    let x = h.unwrap_or(0.0) + self.x_of(at.block) - self.x_of(j);
                    let row = if down { g2.rows.first() } else { g2.rows.last() };
                    let y = row.map_or(0.0, |r| r.rect().center().y);
                    Pos::new(j, g2.cursor_from_pos(egui::vec2(x, y)).index.0)
                }
                None => Pos::new(j, 0),
            }
        } else if down {
            Pos::new(at.block, d.doc.len_of(at.block))
        } else {
            Pos::new(at.block, 0)
        };
        self.h_pos = h.map(|x| x + self.x_of(at.block) - self.x_of(to.block));
        to
    }

    fn x_of(&self, block: usize) -> f32 {
        self.layout.as_ref().and_then(|l| l.find(block)).map_or(0.0, |p| p.x)
    }

    fn row_edge(&self, at: Pos, end: bool) -> Pos {
        let Some(g) = self.galley_of(at.block) else { return at };
        let c = CCursor::new(at.ch);
        let to = if end { g.cursor_end_of_row(&c) } else { g.cursor_begin_of_row(&c) };
        Pos::new(at.block, to.index.0)
    }

    fn horizontal(&self, d: &Document, forward: bool, word: bool) -> Pos {
        let at = self.cursor;
        if word {
            return d.doc.word_step(at, forward);
        }
        if forward {
            if at.ch < d.doc.len_of(at.block) {
                Pos::new(at.block, at.ch + 1)
            } else {
                d.doc.next_para(at.block, true).map_or(at, |j| Pos::new(j, 0))
            }
        } else if at.ch > 0 {
            Pos::new(at.block, at.ch - 1)
        } else {
            d.doc.next_para(at.block, false).map_or(at, |j| Pos::new(j, d.doc.len_of(j)))
        }
    }

    /// Handles the keyboard while the editor has focus.
    pub fn keys(&mut self, ctx: &egui::Context, d: &mut Document) -> Outcome {
        let mut out = Outcome::default();
        let rev = d.rev;
        let events = ctx.input(|i| i.events.clone());
        for ev in events {
            match ev {
                Event::Text(t) => {
                    if !t.chars().all(char::is_control) {
                        self.insert(d, &t);
                    }
                }
                Event::Ime(egui::ImeEvent::Commit(t)) if !t.is_empty() => self.insert(d, &t),
                Event::Paste(t) => self.paste(d, &t),
                Event::Copy => {
                    if let Some(t) = self.copy(d) {
                        ctx.copy_text(t);
                    }
                }
                Event::Cut => {
                    if let Some(t) = self.cut(d) {
                        ctx.copy_text(t);
                    }
                }
                Event::Key { key, pressed: true, modifiers, .. } => self.key(d, key, modifiers),
                _ => {}
            }
        }
        out.changed = d.rev != rev;
        out
    }

    fn key(&mut self, d: &mut Document, key: Key, m: Modifiers) {
        let cmd = m.command;
        let shift = m.shift;
        let keep_h = matches!(key, Key::ArrowUp | Key::ArrowDown | Key::PageUp | Key::PageDown);
        if !keep_h {
            self.h_pos = None;
        }
        match key {
            Key::ArrowLeft | Key::ArrowRight if !m.alt => {
                let forward = key == Key::ArrowRight;
                let to = if self.has_selection() && !shift && !cmd {
                    let (a, b) = self.range();
                    if forward { b } else { a }
                } else {
                    self.horizontal(d, forward, cmd)
                };
                self.moved(to, shift);
            }
            Key::ArrowUp | Key::ArrowDown => {
                let to = self.vertical(d, key == Key::ArrowDown);
                self.moved(to, shift);
            }
            Key::PageUp | Key::PageDown => {
                let mut to = self.cursor;
                for _ in 0..30 {
                    self.cursor = to;
                    to = self.vertical(d, key == Key::PageDown);
                }
                self.moved(to, shift);
            }
            Key::Home if cmd => self.moved(d.doc.start(), shift),
            Key::End if cmd => self.moved(d.doc.end(), shift),
            Key::Home => self.moved(self.row_edge(self.cursor, false), shift),
            Key::End => self.moved(self.row_edge(self.cursor, true), shift),
            Key::Backspace => self.backspace(d, cmd || m.alt),
            Key::Delete => self.delete_forward(d, cmd),
            Key::Enter if cmd => self.enter(d, EnterKind::Page),
            Key::Enter if shift => self.enter(d, EnterKind::Break),
            Key::Enter => self.enter(d, EnterKind::Split),
            Key::Tab => {
                let (a, b) = self.range();
                let in_list = d.doc.paras_in(a, b).iter().any(|&i| matches!(d.doc.para(i).map(|p| &p.kind), Some(Kind::Item { .. })));
                if in_list {
                    self.apply(d, |doc, a, b| {
                        doc.indent(a, b, !shift);
                    });
                } else if !shift {
                    self.insert(d, "\t");
                }
            }
            Key::A if cmd => self.select_all(d),
            Key::B if cmd => self.toggle(d, |s| &mut s.bold),
            Key::I if cmd => self.toggle(d, |s| &mut s.italic),
            Key::U if cmd => self.toggle(d, |s| &mut s.underline),
            Key::S if cmd && shift => self.toggle(d, |s| &mut s.strike),
            Key::Z if cmd && shift => {
                self.undo(d, true);
            }
            Key::Z if cmd => {
                self.undo(d, false);
            }
            Key::Y if cmd => {
                self.undo(d, true);
            }
            Key::L if cmd && shift => self.set_align(d, None),
            Key::E if cmd && shift => self.set_align(d, Some(Align::Center)),
            Key::R if cmd && shift => self.set_align(d, Some(Align::Right)),
            Key::J if cmd && shift => self.set_align(d, Some(Align::Justify)),
            Key::Num7 if cmd && shift => self.toggle_list(d, true),
            Key::Num8 if cmd && shift => self.toggle_list(d, false),
            Key::Num0 if cmd && m.alt => self.set_kind(d, Kind::Paragraph),
            Key::Num1 | Key::Num2 | Key::Num3 | Key::Num4 if cmd && m.alt => {
                let level = match key {
                    Key::Num1 => 1,
                    Key::Num2 => 2,
                    Key::Num3 => 3,
                    _ => 4,
                };
                self.set_kind(d, Kind::Heading(level));
            }
            Key::Backslash if cmd => self.clear_format(d),
            _ => {}
        }
    }
}

enum EnterKind {
    Split,
    Break,
    Page,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_joins_one_undo_step_and_undo_restores() {
        let mut d = Document::new("");
        let mut e = Editor::new(&d);
        e.insert(&mut d, "a");
        e.insert(&mut d, "b");
        e.enter(&mut d, EnterKind::Split);
        e.insert(&mut d, "c");
        assert_eq!(d.doc.plain_text(), "ab\nc");
        e.undo(&mut d, false);
        assert_eq!(d.doc.plain_text(), "ab");
        e.undo(&mut d, false);
        e.undo(&mut d, false);
        assert_eq!(d.doc.plain_text(), "");
        e.undo(&mut d, true);
        assert_eq!(d.doc.plain_text(), "ab");
    }

    #[test]
    fn bold_without_selection_applies_to_the_next_text() {
        let mut d = Document::new("");
        let mut e = Editor::new(&d);
        e.insert(&mut d, "a");
        e.toggle(&mut d, |s| &mut s.bold);
        e.insert(&mut d, "b");
        let p = d.doc.para(0).unwrap();
        assert!(!p.style_at(1).bold);
        assert!(p.style_at(2).bold);
    }

    #[test]
    fn a_new_line_keeps_the_font_and_size() {
        let mut d = Document::new("");
        let mut e = Editor::new(&d);
        e.restyle(&mut d, |s| s.size = Some("18pt".into()));
        e.insert(&mut d, "Big");
        e.enter(&mut d, EnterKind::Split);
        e.insert(&mut d, "x");
        assert_eq!(d.doc.para(1).unwrap().style_at(1).size.as_deref(), Some("18pt"));
    }

    #[test]
    fn paste_of_own_copy_keeps_styles() {
        let mut d = Document::new("");
        let mut e = Editor::new(&d);
        e.insert(&mut d, "hey");
        e.select_all(&d);
        e.toggle(&mut d, |s| &mut s.italic);
        let text = e.copy(&d).unwrap();
        e.moved(d.doc.end(), false);
        e.paste(&mut d, &text);
        assert_eq!(d.doc.plain_text(), "heyhey");
        assert!(d.doc.para(0).unwrap().style_at(6).italic);
        e.paste(&mut d, "plain");
        assert!(d.doc.para(0).unwrap().style_at(11).italic, "plain text takes the look around it");
    }
}
