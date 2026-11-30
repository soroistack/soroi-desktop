//! Enough Markdown for chat answers: headings, lists, code, quotes, bold, italics, inline code, links.

use eframe::egui::{self, Color32, CornerRadius, Frame, Label, Margin, Stroke, Ui, text::LayoutJob, vec2};

use crate::theme::{Theme, W, font};

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Para(String),
    Heading(u8, String),
    Item {
        depth: usize,
        marker: String,
        text: String,
    },
    /// A fenced block, or a table, which reads best in a fixed-width font.
    Code(String),
    Quote(String),
    Rule,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Style {
    Plain,
    Bold,
    Italic,
    Code,
    Link,
}

/// Splits Markdown into blocks. An open code fence runs to the end, so a streaming answer renders as it grows.
pub fn blocks(md: &str) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    let mut lines = md.lines().peekable();
    let mut blank = false;
    while let Some(raw) = lines.next() {
        let line = raw.trim_end();
        let t = line.trim_start();
        if t.starts_with("```") {
            let mut code = Vec::new();
            for l in lines.by_ref() {
                if l.trim_start().starts_with("```") {
                    break;
                }
                code.push(l);
            }
            out.push(Block::Code(code.join("\n")));
            continue;
        }
        if t.starts_with('|') {
            let mut rows = vec![t.to_string()];
            while let Some(l) = lines.peek().filter(|l| l.trim_start().starts_with('|')) {
                let l = l.trim().to_string();
                lines.next();
                // The |---|---| line only marks the header.
                if !l.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ')) {
                    rows.push(l);
                }
            }
            out.push(Block::Code(rows.join("\n")));
            continue;
        }
        if t.is_empty() {
            blank = true;
            continue;
        }
        let after_blank = std::mem::replace(&mut blank, false);
        if t.chars().all(|c| matches!(c, '-' | '*' | '_' | ' '))
            && t.chars().filter(|c| !c.is_whitespace()).count() >= 3
        {
            out.push(Block::Rule);
            continue;
        }
        let hashes = t.chars().take_while(|&c| c == '#').count();
        if (1..=6).contains(&hashes) && t[hashes..].starts_with(' ') {
            out.push(Block::Heading(hashes as u8, t[hashes..].trim().to_string()));
            continue;
        }
        if let Some(q) = t.strip_prefix('>') {
            match out.last_mut() {
                Some(Block::Quote(prev)) => {
                    prev.push(' ');
                    prev.push_str(q.trim());
                }
                _ => out.push(Block::Quote(q.trim().to_string())),
            }
            continue;
        }
        let indent = line.len() - t.len();
        if let Some((marker, text)) = list_item(t) {
            out.push(Block::Item { depth: indent / 2, marker, text: text.to_string() });
            continue;
        }
        // A plain line continues the paragraph or list item above it, unless a blank line came between.
        match out.last_mut().filter(|_| !after_blank) {
            Some(Block::Para(prev)) | Some(Block::Item { text: prev, .. }) => {
                prev.push(' ');
                prev.push_str(t);
            }
            _ => out.push(Block::Para(t.to_string())),
        }
    }
    out
}

fn list_item(t: &str) -> Option<(String, &str)> {
    for b in ["- ", "* ", "+ "] {
        if let Some(rest) = t.strip_prefix(b) {
            return Some(("•".into(), rest));
        }
    }
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 && digits < 4 {
        let rest = &t[digits..];
        if let Some(r) = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")) {
            return Some((format!("{}.", &t[..digits]), r));
        }
    }
    None
}

/// Inline spans: **bold**, *italic*, `code` and [text](url). Unclosed marks stay as typed.
pub fn spans(s: &str) -> Vec<(String, Style)> {
    let mut out: Vec<(String, Style)> = Vec::new();
    let mut plain = String::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    let find = |from: usize, pat: &[char]| -> Option<usize> {
        (from..chars.len().saturating_sub(pat.len() - 1)).find(|&j| chars[j..j + pat.len()] == *pat)
    };
    while i < chars.len() {
        let c = chars[i];
        let hit = if c == '`' {
            find(i + 1, &['`']).map(|e| (chars[i + 1..e].iter().collect(), Style::Code, e + 1))
        } else if (c == '*' || c == '_') && chars.get(i + 1) == Some(&c) {
            find(i + 2, &[c, c]).filter(|&e| e > i + 2).map(|e| (chars[i + 2..e].iter().collect(), Style::Bold, e + 2))
        } else if c == '*' && chars.get(i + 1).is_some_and(|n| !n.is_whitespace()) {
            find(i + 1, &['*']).filter(|&e| e > i + 1).map(|e| (chars[i + 1..e].iter().collect(), Style::Italic, e + 1))
        } else if c == '[' {
            find(i + 1, &[']', '('])
                .and_then(|m| find(m + 2, &[')']).map(|e| (chars[i + 1..m].iter().collect(), Style::Link, e + 1)))
        } else {
            None
        };
        match hit {
            Some((text, style, next)) => {
                if !plain.is_empty() {
                    out.push((std::mem::take(&mut plain), Style::Plain));
                }
                out.push((text, style));
                i = next;
            }
            None => {
                plain.push(c);
                i += 1;
            }
        }
    }
    if !plain.is_empty() {
        out.push((plain, Style::Plain));
    }
    out
}

const BODY: f32 = 13.5;

fn job(t: &Theme, text: &str, w: W, size: f32, color: Color32, width: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    for (s, style) in spans(text) {
        let mut f =
            egui::TextFormat { font_id: font(w, size), color, line_height: Some(size * 1.5), ..Default::default() };
        match style {
            Style::Plain => {}
            Style::Bold => f.font_id = font(W::Bold, size),
            Style::Italic => f.italics = true,
            Style::Code => {
                f.font_id = font(W::Mono, size - 1.0);
                f.background = t.overlay;
            }
            Style::Link => {
                f.color = t.readable(t.iris, t.base);
                f.underline = Stroke::new(1.0, t.iris.gamma_multiply(0.5));
            }
        }
        job.append(&s, 0.0, f);
    }
    job.wrap.max_width = width;
    job
}

pub fn show(ui: &mut Ui, t: &Theme, md: &str) {
    ui.spacing_mut().item_spacing.y = 8.0;
    for b in blocks(md) {
        let width = ui.available_width();
        match b {
            Block::Para(s) => {
                ui.add(Label::new(job(t, &s, W::Regular, BODY, t.text, width)).wrap());
            }
            Block::Heading(level, s) => {
                let size = match level {
                    1 => 17.0,
                    2 => 15.5,
                    _ => 14.0,
                };
                ui.add_space(2.0);
                ui.add(Label::new(job(t, &s, W::SemiBold, size, t.text, width)).wrap());
            }
            Block::Item { depth, marker, text } => {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(4.0 + depth as f32 * 18.0);
                    let (mr, _) = ui.allocate_exact_size(vec2(22.0, BODY * 1.5), egui::Sense::hover());
                    if marker == "•" {
                        ui.painter().circle_filled(mr.left_center() + vec2(4.0, 0.0), 2.5, t.muted);
                    } else {
                        ui.painter().text(
                            mr.left_center(),
                            egui::Align2::LEFT_CENTER,
                            &marker,
                            font(W::SemiBold, BODY),
                            t.muted,
                        );
                    }
                    ui.vertical(|ui| {
                        let w = ui.available_width();
                        ui.add(Label::new(job(t, &text, W::Regular, BODY, t.text, w)).wrap());
                    });
                });
            }
            Block::Code(code) => {
                Frame::NONE
                    .fill(t.surface)
                    .stroke(Stroke::new(1.0, t.hl_low))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(Label::new(egui::RichText::new(code).font(font(W::Mono, 12.5)).color(t.text)).wrap());
                    });
            }
            Block::Quote(s) => {
                Frame::NONE.inner_margin(Margin { left: 12, right: 0, top: 2, bottom: 2 }).show(ui, |ui| {
                    let r = ui.add(Label::new(job(t, &s, W::Regular, BODY, t.subtle, width - 12.0)).wrap()).rect;
                    ui.painter().vline(r.left() - 10.0, r.y_range(), Stroke::new(2.0, t.hl_med));
                });
            }
            Block::Rule => {
                let (r, _) = ui.allocate_exact_size(vec2(width, 9.0), egui::Sense::hover());
                ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, t.hl_med));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_cover_common_answers() {
        let md = "# Title\nSome text\nthat wraps.\n\n- one\n- two\n  more\n1. first\n\nAfter the list.\n```rust\nfn x() {}\n```\n> quoted\n\n---\n| a | b |\n|---|---|\n| 1 | 2 |";
        assert_eq!(
            blocks(md),
            [
                Block::Heading(1, "Title".into()),
                Block::Para("Some text that wraps.".into()),
                Block::Item { depth: 0, marker: "•".into(), text: "one".into() },
                Block::Item { depth: 0, marker: "•".into(), text: "two more".into() },
                Block::Item { depth: 0, marker: "1.".into(), text: "first".into() },
                Block::Para("After the list.".into()),
                Block::Code("fn x() {}".into()),
                Block::Quote("quoted".into()),
                Block::Rule,
                Block::Code("| a | b |\n| 1 | 2 |".into()),
            ]
        );
    }

    #[test]
    fn an_open_fence_runs_to_the_end() {
        assert_eq!(blocks("```\nlet a = 1;\nlet b"), [Block::Code("let a = 1;\nlet b".into())]);
    }

    #[test]
    fn inline_marks_become_spans() {
        assert_eq!(
            spans("Use **cargo** and `ls`, see [docs](https://x.y) *now*"),
            [
                ("Use ".into(), Style::Plain),
                ("cargo".into(), Style::Bold),
                (" and ".into(), Style::Plain),
                ("ls".into(), Style::Code),
                (", see ".into(), Style::Plain),
                ("docs".into(), Style::Link),
                (" ".into(), Style::Plain),
                ("now".into(), Style::Italic),
            ]
        );
        assert_eq!(spans("2 * 3 and **open"), [("2 * 3 and **open".into(), Style::Plain)]);
    }
}
