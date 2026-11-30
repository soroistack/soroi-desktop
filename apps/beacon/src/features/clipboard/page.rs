//! The clipboard page: copied texts on the left, the selected one in full on the right.

use eframe::egui::{
    Align2, CornerRadius, CursorIcon, Label, Rect, RichText, ScrollArea, Sense, Stroke, Ui, UiBuilder, Vec2, pos2, vec2,
};

use super::{Entry, History};
use crate::search::usage;
use crate::theme::parts;
use crate::theme::{Theme, W, font};
use crate::ui::list::clip;

const LIST_W: f32 = 300.0;
const ROW_H: f32 = 40.0;
const META_H: f32 = 36.0;
/// Layout of a huge text on every frame is slow, and the preview only needs the start.
const PREVIEW_CHARS: usize = 6000;

pub struct ClipPage {
    entries: Vec<Entry>,
    /// Indexes into `entries` that match the filter.
    shown: Vec<usize>,
    filter: String,
    pub selected: usize,
    pub scroll_to: bool,
    now: u64,
}

impl ClipPage {
    pub fn new(h: History) -> ClipPage {
        let mut p = ClipPage {
            entries: h.entries,
            shown: Vec::new(),
            filter: String::new(),
            selected: 0,
            scroll_to: true,
            now: usage::now(),
        };
        p.refilter();
        p
    }

    pub fn load() -> ClipPage {
        ClipPage::new(History::load())
    }

    /// Made-up entries for `--screenshot`.
    pub fn demo() -> ClipPage {
        let now = usage::now();
        let texts = [
            (40, "cargo test -p beacon"),
            (300, "https://github.com/soroistack/soroi-desktop/pull/12"),
            (
                1800,
                "fn main() {\n    let args: Vec<String> = std::env::args().collect();\n    println!(\"{args:?}\");\n}\n",
            ),
            (7200, "Meeting moved to Thursday 14:00, room 3B."),
            (90000, "kaarel@soroi.dev"),
            (200000, "#c4a7e7"),
        ];
        let entries = texts.iter().map(|(ago, t)| Entry { text: t.to_string(), at: now - ago }).collect();
        ClipPage::new(History { entries })
    }

    /// Keeps the same entry selected when a delete changes the list.
    pub fn replace(&mut self, h: History) {
        let keep = self.selected;
        self.entries = h.entries;
        self.refilter();
        self.selected = keep.min(self.shown.len().saturating_sub(1));
    }

    pub fn set_filter(&mut self, f: &str) {
        if self.filter != f {
            self.filter = f.to_string();
            self.refilter();
            self.selected = 0;
            self.scroll_to = true;
        }
    }

    /// Every word of the filter must be in the text, in any case.
    fn refilter(&mut self) {
        let words: Vec<String> = self.filter.split_whitespace().map(str::to_lowercase).collect();
        self.shown = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                if words.is_empty() {
                    return true;
                }
                let t = e.text.to_lowercase();
                words.iter().all(|w| t.contains(w.as_str()))
            })
            .map(|(i, _)| i)
            .collect();
    }

    pub fn len(&self) -> usize {
        self.shown.len()
    }

    pub fn current(&self) -> Option<&Entry> {
        self.shown.get(self.selected).map(|&i| &self.entries[i])
    }

    pub fn is_empty_history(&self) -> bool {
        self.entries.is_empty()
    }
}

/// The first line with text, with runs of spaces made one.
pub fn title(text: &str) -> String {
    let line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    line.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn age(now: u64, at: u64) -> String {
    let s = now.saturating_sub(at);
    match s {
        0..60 => "now".into(),
        60..3600 => format!("{}m", s / 60),
        3600..86400 => format!("{}h", s / 3600),
        _ => format!("{}d", s / 86400),
    }
}

fn age_long(now: u64, at: u64) -> String {
    let s = now.saturating_sub(at);
    let (n, unit) = match s {
        0..60 => return "Copied just now".into(),
        60..3600 => (s / 60, "minute"),
        3600..86400 => (s / 3600, "hour"),
        _ => (s / 86400, "day"),
    };
    format!("Copied {n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

fn plural(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

/// Draws the page. Returns the row the user clicked, and the row under a moving pointer.
pub fn show(ui: &mut Ui, t: &Theme, page: &mut ClipPage) -> (Option<usize>, Option<usize>) {
    let full = ui.max_rect();
    if page.shown.is_empty() {
        let (head, body) = if page.is_empty_history() {
            ("No clipboard history yet", "Run beacon --clipboard-watch at login to record copies.")
        } else {
            ("No matches", "")
        };
        let p = ui.painter();
        parts::text(p, full.center() - vec2(0.0, 10.0), Align2::CENTER_CENTER, head, W::Medium, 13.0, t.muted);
        parts::text(p, full.center() + vec2(0.0, 12.0), Align2::CENTER_CENTER, body, W::Regular, 12.0, t.muted);
        return (None, None);
    }
    let list = Rect::from_min_max(full.min, pos2(full.min.x + LIST_W, full.max.y));
    let preview = Rect::from_min_max(pos2(list.max.x, full.min.y), full.max);
    ui.painter().vline(list.max.x, full.y_range(), Stroke::new(1.0, t.hl_med.gamma_multiply(0.8)));

    let moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO);
    let (mut clicked, mut hovered) = (None, None);
    let scroll_to = std::mem::take(&mut page.scroll_to);
    ui.scope_builder(UiBuilder::new().max_rect(list), |ui| {
        ScrollArea::vertical().id_salt("clips").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(6.0);
            for (row, &i) in page.shown.iter().enumerate() {
                let e = &page.entries[i];
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                let on = row == page.selected;
                if ui.is_rect_visible(rect) {
                    let p = ui.painter();
                    let inner = rect.shrink2(vec2(8.0, 1.0));
                    if on {
                        p.rect_filled(inner, CornerRadius::same(8), Theme::tint(t.iris, 0.13));
                    } else if resp.hovered() {
                        p.rect_filled(inner, CornerRadius::same(8), t.hl_low);
                    }
                    let ar = parts::text(
                        p,
                        pos2(inner.max.x - 12.0, inner.center().y),
                        Align2::RIGHT_CENTER,
                        &age(page.now, e.at),
                        W::Medium,
                        11.5,
                        t.muted,
                    );
                    let x = inner.min.x + 12.0;
                    let label = clip(p, &title(&e.text), W::Medium, 13.0, ar.min.x - 12.0 - x);
                    parts::text(p, pos2(x, inner.center().y), Align2::LEFT_CENTER, &label, W::Medium, 13.0, t.text);
                }
                if on && scroll_to {
                    ui.scroll_to_rect(rect.expand2(vec2(0.0, if row == 0 { 6.0 } else { 4.0 })), None);
                }
                if resp.clicked() {
                    clicked = Some(row);
                }
                if resp.hovered() && moved {
                    hovered = Some(row);
                }
            }
            ui.add_space(6.0);
        });
    });

    let Some(e) = page.current() else { return (clicked, hovered) };
    let text_rect =
        Rect::from_min_max(preview.min, pos2(preview.max.x, preview.max.y - META_H)).shrink2(vec2(18.0, 14.0));
    let mut shown: String = e.text.chars().take(PREVIEW_CHARS).collect();
    if shown.len() < e.text.len() {
        shown.push('…');
    }
    ui.scope_builder(UiBuilder::new().max_rect(text_rect), |ui| {
        ScrollArea::vertical().id_salt(("clip-preview", page.selected)).auto_shrink([false, false]).show(ui, |ui| {
            ui.add(Label::new(RichText::new(shown).font(font(W::Mono, 12.5)).color(t.text)).wrap().selectable(false));
        });
    });
    let meta = Rect::from_min_max(pos2(preview.min.x, preview.max.y - META_H), preview.max);
    let p = ui.painter();
    p.hline(meta.x_range(), meta.min.y + 0.5, Stroke::new(1.0, t.hl_med.gamma_multiply(0.8)));
    let info = format!(
        "{}  ·  {}  ·  {}",
        age_long(page.now, e.at),
        plural(e.text.lines().count().max(1), "line"),
        plural(e.text.chars().count(), "character")
    );
    parts::text(p, pos2(meta.min.x + 18.0, meta.center().y), Align2::LEFT_CENTER, &info, W::Regular, 12.0, t.muted);
    (clicked, hovered)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_skip_blank_lines() {
        assert_eq!(title("\n\n   let  x =  1;\nmore"), "let x = 1;");
        assert_eq!(age(1000, 1000 - 125), "2m");
        assert_eq!(age_long(100_000, 100_000 - 3600), "Copied 1 hour ago");
    }

    #[test]
    fn filter_needs_every_word() {
        let now = 10;
        let entries = ["Hello World", "hello there", "other"].map(|s| Entry { text: s.into(), at: now }).to_vec();
        let mut p = ClipPage::new(History { entries });
        p.set_filter("hello WORLD");
        assert_eq!(p.len(), 1);
        assert_eq!(p.current().map(|e| e.text.as_str()), Some("Hello World"));
        p.set_filter("");
        assert_eq!(p.len(), 3);
    }
}
