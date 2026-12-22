//! The emoji page: a grid of emojis, with the name of the selected one and the skin tones below it.

use std::ops::Range;
use std::process::Command;

use eframe::egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontData, FontFamily, FontId, Id, Painter, Pos2, Rect, ScrollArea,
    Sense, Stroke, Ui, UiBuilder, Vec2, pos2, vec2,
};

use super::{ALL, Emoji, TONES, recent, search};
use crate::theme::parts;
use crate::theme::{Theme, W, motion};
use crate::ui::list::clip;

pub const COLS: usize = 14;
const CELL: Vec2 = vec2(52.0, 48.0);
const SIZE: f32 = 26.0;
const HEAD_H: f32 = 30.0;
const INFO_H: f32 = 42.0;
const FONT: &str = "emoji";

#[derive(PartialEq)]
enum Font {
    Unread,
    Loading,
    Ready,
    Missing,
}

pub struct EmojiPage {
    all: Vec<&'static Emoji>,
    recent: Vec<&'static Emoji>,
    /// The grid. Every section starts on a new row.
    sections: Vec<(&'static str, Vec<&'static Emoji>)>,
    filter: String,
    /// Counts through all sections.
    pub selected: usize,
    scroll_to: bool,
    font: Font,
}

#[derive(Default)]
pub struct Picked {
    pub clicked: Option<usize>,
    pub hovered: Option<usize>,
    pub tone: Option<usize>,
}

impl EmojiPage {
    fn new(recent: Vec<&'static Emoji>) -> EmojiPage {
        let mut p = EmojiPage {
            all: ALL.iter().collect(),
            recent,
            sections: Vec::new(),
            filter: String::new(),
            selected: 0,
            scroll_to: true,
            font: Font::Unread,
        };
        p.refilter();
        p
    }

    pub fn load() -> EmojiPage {
        EmojiPage::new(recent())
    }

    /// Made-up used emojis for `--screenshot`.
    pub fn demo() -> EmojiPage {
        let used = ["👍", "😂", "❤️", "🎉", "🙏", "🔥", "👀", "🚀"];
        EmojiPage::new(used.iter().filter_map(|t| ALL.iter().find(|e| e.text == *t)).collect())
    }

    pub fn set_filter(&mut self, f: &str) {
        if self.filter != f {
            self.filter = f.to_string();
            self.refilter();
            self.selected = 0;
            self.scroll_to = true;
        }
    }

    fn refilter(&mut self) {
        self.sections = if self.filter.trim().is_empty() {
            let mut s = vec![("Recently Used", self.recent.clone())];
            s.extend(self.all.chunk_by(|a, b| a.group == b.group).map(|g| (g[0].group, g.to_vec())));
            s
        } else {
            vec![("Results", search(&self.filter, &self.all, &self.recent))]
        };
        self.sections.retain(|(_, list)| !list.is_empty());
    }

    pub fn current(&self) -> Option<&'static Emoji> {
        self.sections.iter().flat_map(|(_, list)| list).nth(self.selected).copied()
    }

    /// The emojis of each grid row, as ranges of `selected`.
    fn rows(&self) -> Vec<Range<usize>> {
        let mut rows = Vec::new();
        let mut start = 0;
        for (_, list) in &self.sections {
            let end = start + list.len();
            rows.extend((start..end).step_by(COLS).map(|i| i..(i + COLS).min(end)));
            start = end;
        }
        rows
    }

    pub fn move_by(&mut self, step: isize) {
        let count: usize = self.sections.iter().map(|(_, list)| list.len()).sum();
        self.selected = self.selected.saturating_add_signed(step).min(count.saturating_sub(1));
        self.scroll_to = true;
    }

    /// Keeps the column, or takes the end of a shorter row.
    pub fn move_rows(&mut self, step: isize) {
        let rows = self.rows();
        let Some(row) = rows.iter().position(|r| r.contains(&self.selected)) else { return };
        let to = &rows[row.saturating_add_signed(step).min(rows.len() - 1)];
        self.selected = (to.start + self.selected - rows[row].start).min(to.end - 1);
        self.scroll_to = true;
    }

    /// Loads the emoji font of the system on the first call. egui can draw with it from the next frame on.
    fn font_ready(&mut self, ctx: &egui::Context) -> bool {
        match self.font {
            Font::Unread => {
                let loaded = ctx.fonts(|f| f.definitions().font_data.contains_key(FONT));
                let bytes = if loaded { None } else { font_path().and_then(|p| std::fs::read(p).ok()) };
                if let Some(b) = bytes {
                    let family = InsertFontFamily { family: family(), priority: FontPriority::Highest };
                    ctx.add_font(FontInsert::new(FONT, FontData::from_owned(b), vec![family]));
                } else if !loaded {
                    self.font = Font::Missing;
                    self.sections.clear();
                    return false;
                }
                self.font = Font::Loading;
                ctx.request_repaint();
            }
            Font::Loading => {
                self.font = Font::Ready;
                // An older font lacks the newest emojis. They would show as empty boxes.
                self.all.retain(|e| {
                    e.text
                        .chars()
                        .filter(|c| !matches!(c, '\u{200d}' | '\u{fe0f}'))
                        .all(|c| ctx.fonts_mut(|f| f.has_glyph(&FontId::new(SIZE, family()), c)))
                });
                self.refilter();
            }
            Font::Ready | Font::Missing => {}
        }
        self.font == Font::Ready
    }
}

fn family() -> FontFamily {
    FontFamily::Name(FONT.into())
}

fn font_path() -> Option<String> {
    if cfg!(target_os = "macos") {
        return Some("/System/Library/Fonts/Apple Color Emoji.ttc".into());
    }
    let out = Command::new("fc-match").args(["--format=%{color} %{file}", "emoji:color=true"]).output().ok()?;
    // Without a colour font, fc-match gives the closest other font.
    String::from_utf8_lossy(&out.stdout).strip_prefix("True ").map(String::from)
}

/// Draws an emoji with its picture, not its line box, in the middle.
fn draw(p: &Painter, center: Pos2, text: String, size: f32) {
    let g = p.layout_no_wrap(text, FontId::new(size, family()), Color32::WHITE);
    let at = center - g.mesh_bounds.center().to_vec2();
    p.galley(at, g, Color32::WHITE);
}

pub fn show(ui: &mut Ui, t: &Theme, page: &mut EmojiPage, tone: usize) -> Picked {
    let mut out = Picked::default();
    let full = ui.max_rect();
    let ready = page.font_ready(ui.ctx());
    if page.font == Font::Missing || page.sections.is_empty() {
        let (head, body) = if page.font == Font::Missing {
            ("No color emoji font found", "Install Noto Color Emoji and open Beacon again.")
        } else {
            ("No matches", "")
        };
        let p = ui.painter();
        parts::text(p, full.center() - vec2(0.0, 10.0), Align2::CENTER_CENTER, head, W::Medium, 13.0, t.muted);
        parts::text(p, full.center() + vec2(0.0, 12.0), Align2::CENTER_CENTER, body, W::Regular, 12.0, t.muted);
        return out;
    }
    if !ready {
        return out;
    }
    let grid = Rect::from_min_max(full.min, pos2(full.max.x, full.max.y - INFO_H));
    let left = full.min.x + (full.width() - COLS as f32 * CELL.x) / 2.0;
    let moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO);
    let scroll_to = std::mem::take(&mut page.scroll_to);
    ui.scope_builder(UiBuilder::new().max_rect(grid), |ui| {
        ScrollArea::vertical().id_salt("emojis").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut idx = 0;
            for (title, list) in &page.sections {
                let (hr, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEAD_H), Sense::hover());
                let at = pos2(hr.min.x + 20.0, hr.center().y + 3.0);
                parts::text(ui.painter(), at, Align2::LEFT_CENTER, title, W::SemiBold, 11.5, t.muted);
                for (row, emojis) in list.chunks(COLS).enumerate() {
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), CELL.y), Sense::hover());
                    if scroll_to && (idx..idx + emojis.len()).contains(&page.selected) {
                        ui.scroll_to_rect(rect.expand2(vec2(0.0, if row == 0 { HEAD_H } else { 4.0 })), None);
                    }
                    if ui.is_rect_visible(rect) {
                        for (col, e) in emojis.iter().enumerate() {
                            let cell = Rect::from_min_size(pos2(left + col as f32 * CELL.x, rect.min.y), CELL);
                            let i = idx + col;
                            let resp = ui
                                .interact(cell, Id::unique(("emoji", i)), Sense::click())
                                .on_hover_cursor(CursorIcon::PointingHand);
                            if i == page.selected {
                                let r = cell.shrink(2.0);
                                ui.painter().rect_filled(r, CornerRadius::same(9), Theme::tint(t.iris, 0.24));
                            }
                            draw(ui.painter(), cell.center(), e.with_tone(tone), SIZE);
                            if resp.clicked() {
                                out.clicked = Some(i);
                            }
                            if resp.hovered() && moved {
                                out.hovered = Some(i);
                            }
                        }
                    }
                    idx += emojis.len();
                }
            }
            ui.add_space(6.0);
        });
    });

    let info = Rect::from_min_max(pos2(full.min.x, grid.max.y), full.max);
    let y = info.center().y;
    let p = ui.painter().clone();
    p.hline(info.x_range(), info.min.y + 0.5, Stroke::new(1.0, t.hl_med.gamma_multiply(0.8)));
    let mut x = info.max.x - 20.0 - parts::kbd_size(&p, "Ctrl T").x;
    parts::kbd(&p, t, pos2(x, y), "Ctrl T");
    x -= 8.0 + 28.0 * TONES.len() as f32;
    let name_end = x - 16.0;
    for (i, (_, name, modifier)) in TONES.iter().enumerate() {
        let r = Rect::from_min_size(pos2(x + 28.0 * i as f32, y - 14.0), vec2(28.0, 28.0));
        let resp = ui
            .interact(r, Id::unique(("emoji-tone", i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(*name);
        let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
        let fill = if i == tone { Theme::tint(t.iris, 0.4) } else { t.hl_low.gamma_multiply(hover) };
        p.rect_filled(r.shrink(1.0), CornerRadius::same(7), fill);
        draw(&p, r.center(), format!("✋{modifier}"), 14.0);
        if resp.clicked() {
            out.tone = Some(i);
        }
    }
    if let Some(e) = page.current() {
        let x = info.min.x + 20.0;
        let mut chars = e.name.chars();
        let name: String = chars.next().into_iter().flat_map(char::to_uppercase).chain(chars).collect();
        let name = clip(&p, &name, W::Medium, 13.0, name_end - x);
        let r = parts::text(&p, pos2(x, y), Align2::LEFT_CENTER, &name, W::Medium, 13.0, t.text);
        if let Some(code) = e.codes.split(' ').next().filter(|c| !c.is_empty()) {
            let at = r.max.x + 10.0;
            let code = clip(&p, &format!(":{code}:"), W::Regular, 12.0, (name_end - at).max(0.0));
            parts::text(&p, pos2(at, y), Align2::LEFT_CENTER, &code, W::Regular, 12.0, t.muted);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_cross_sections_of_any_length() {
        let mut p = EmojiPage::demo();
        assert_eq!(p.current().map(|e| e.text), Some("👍"));
        p.move_by(5);
        p.move_rows(1);
        // 8 used emojis fill the first row in part, so the next row starts at 8.
        assert_eq!(p.selected, 8 + 5);
        p.move_rows(1);
        assert_eq!(p.selected, 8 + COLS + 5);
        p.move_by(5);
        p.move_rows(-2);
        assert_eq!(p.selected, 7);
        p.move_rows(-1);
        p.move_by(-100);
        assert_eq!(p.selected, 0);
        p.move_rows(1000);
        p.move_by(1000);
        assert_eq!(p.current().map(|e| e.group), Some("Flags"));
        p.set_filter("qqzz");
        p.move_rows(1);
        p.move_by(1);
        assert!(p.current().is_none());
    }
}
