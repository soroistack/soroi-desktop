//! Colors and sizes for the Markdown in the editor. Syntax stays visible but faint.
//! An image line gets a tall row, and the editor paints the image into it.

use eframe::egui::{Align, Color32, Stroke, text::LayoutJob, text::TextFormat};

use crate::doc::{self, inline};
use crate::theme::{Theme, W, font};

pub const BODY: f32 = 15.0;
const BODY_LINE: f32 = 25.0;
/// The space above and below an image inside its row.
pub const IMAGE_PAD: f32 = 8.0;
/// Height of the faint `![](...)` text above an image.
pub const IMAGE_LABEL: f32 = 15.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Fence,
    Code,
    Rule,
    Heading(usize),
    Image(String),
    Text,
}

#[derive(Clone, Debug)]
pub struct Line {
    /// Byte range of the line, without its newline.
    pub start: usize,
    pub end: usize,
    /// Bytes of quote markers, list markers and indent before the content.
    pub prefix: usize,
    pub quote: bool,
    pub kind: Kind,
}

/// Splits the text into lines and tells what each one is.
pub fn lines(text: &str) -> Vec<Line> {
    let mut out = Vec::new();
    let mut in_code = false;
    let mut start = 0;
    for raw in text.split('\n') {
        let end = start + raw.len();
        let (prefix, quote) = prefix_of(raw);
        let rest = &raw[prefix..];
        let kind = if in_code {
            if rest == "```" {
                in_code = false;
                Kind::Fence
            } else {
                Kind::Code
            }
        } else if rest.starts_with("```") {
            in_code = true;
            Kind::Fence
        } else if rest == "---" {
            Kind::Rule
        } else if let Some(level) = heading_level(rest) {
            Kind::Heading(level)
        } else if let Some((_, src)) = doc::image_line(rest) {
            Kind::Image(src)
        } else {
            Kind::Text
        };
        let prefix = if kind == Kind::Code { 0 } else { prefix };
        out.push(Line {
            start,
            end,
            prefix,
            quote,
            kind,
        });
        start = end + 1;
    }
    out
}

fn heading_level(s: &str) -> Option<usize> {
    let n = s.chars().take_while(|&c| c == '#').count();
    ((1..=3).contains(&n) && s[n..].starts_with(' ')).then_some(n)
}

/// Bytes of leading indent, `> ` and list markers.
fn prefix_of(line: &str) -> (usize, bool) {
    let mut i = 0;
    let mut quote = false;
    loop {
        let rest = &line[i..];
        if rest.starts_with(' ') {
            i += 1;
        } else if rest.starts_with('>') {
            quote = true;
            i += if rest.starts_with("> ") { 2 } else { 1 };
        } else if doc::task_marker(rest).is_some() {
            i += 6;
        } else if rest.starts_with("- ") {
            i += 2;
        } else if let Some((_, w)) = doc::ordered_marker(rest) {
            i += w;
        } else {
            return (i, quote);
        }
    }
}

pub struct Style<'a> {
    pub t: &'a Theme,
    /// True when a `[[label]]` points at a page.
    pub resolves: &'a dyn Fn(&str) -> bool,
    /// The image height for a source at the current width.
    pub image_height: &'a dyn Fn(&str) -> f32,
}

fn fmt(w: W, size: f32, color: Color32, line: f32) -> TextFormat {
    TextFormat {
        font_id: font(w, size),
        color,
        line_height: Some(line),
        valign: Align::Center,
        ..Default::default()
    }
}

fn heading_size(level: usize) -> (f32, f32) {
    match level {
        1 => (27.0, 40.0),
        2 => (21.0, 34.0),
        _ => (17.5, 29.0),
    }
}

pub fn job(text: &str, s: &Style, wrap: f32) -> LayoutJob {
    let t = s.t;
    let mut job = LayoutJob {
        wrap: eframe::egui::text::TextWrapping {
            max_width: wrap,
            ..Default::default()
        },
        ..Default::default()
    };
    let marker = t.muted;
    for line in lines(text) {
        let raw = &text[line.start..line.end];
        let (base_w, size, height, color) = match &line.kind {
            Kind::Heading(l) => {
                let (sz, lh) = heading_size(*l);
                (W::SemiBold, sz, lh, t.text)
            }
            Kind::Image(src) => (W::Mono, 11.0, IMAGE_LABEL + 2.0 * IMAGE_PAD + (s.image_height)(src), t.muted),
            Kind::Code | Kind::Fence => (W::Mono, 13.5, 22.0, t.text),
            _ if line.quote => (W::Italic, BODY, BODY_LINE, t.subtle),
            _ => (W::Regular, BODY, BODY_LINE, t.text),
        };
        let image = matches!(line.kind, Kind::Image(_));
        let mut base = fmt(base_w, size, color, height);
        // epaint centers any text with its own line height. On an image line only the last
        // character carries the tall height, so the rest of the line sits at the top.
        if image {
            base.valign = Align::TOP;
            base.line_height = None;
        }
        if line.prefix > 0 {
            let mut f = fmt(
                W::Medium,
                if image { size } else { BODY },
                if line.quote { t.iris } else { t.readable(t.iris, t.surface) },
                height,
            );
            f.valign = base.valign;
            f.line_height = base.line_height;
            job.append(&raw[..line.prefix], 0.0, f);
        }
        let rest = &raw[line.prefix..];
        match &line.kind {
            Kind::Code => {
                let mut f = base.clone();
                f.background = t.overlay;
                job.append(rest, 0.0, f);
            }
            Kind::Image(_) => {
                let last = rest.len() - 1;
                job.append(
                    &rest[..last],
                    0.0,
                    TextFormat {
                        color: marker,
                        ..base.clone()
                    },
                );
                job.append(
                    &rest[last..],
                    0.0,
                    TextFormat {
                        color: marker,
                        line_height: Some(height),
                        ..base.clone()
                    },
                );
            }
            Kind::Fence | Kind::Rule => job.append(
                rest,
                0.0,
                TextFormat {
                    color: marker,
                    ..base.clone()
                },
            ),
            Kind::Heading(level) => {
                let hashes = *level + 1;
                job.append(
                    &rest[..hashes],
                    0.0,
                    TextFormat {
                        color: marker,
                        ..base.clone()
                    },
                );
                inline_spans(&mut job, &rest[hashes..], &base, s, true);
            }
            Kind::Text => inline_spans(&mut job, rest, &base, s, false),
        }
        if line.end < text.len() {
            job.append("\n", 0.0, base);
        }
    }
    job
}

fn inline_spans(job: &mut LayoutJob, s: &str, base: &TextFormat, st: &Style, heading: bool) {
    let t = st.t;
    let size = base.font_id.size;
    let italic_base = base.font_id == font(W::Italic, size);
    for span in inline::parse(s) {
        let piece = &s[span.range.clone()];
        let mut f = base.clone();
        match span.kind {
            inline::Kind::Text(m) => {
                let italic = m.italic || italic_base;
                let w = if m.code {
                    W::Mono
                } else {
                    match (m.bold || heading, italic) {
                        (true, true) => W::SemiBoldItalic,
                        (true, false) if heading && m.bold => W::Bold,
                        (true, false) => W::SemiBold,
                        (false, true) => W::Italic,
                        (false, false) => W::Regular,
                    }
                };
                f.font_id = font(w, if m.code { size * 0.9 } else { size });
                if m.code {
                    f.color = t.readable(t.rose, t.surface);
                    f.background = t.overlay;
                }
                if m.link.is_some() {
                    f.color = t.readable(t.foam, t.surface);
                    f.underline = Stroke::new(1.0, Theme::tint(t.foam, 0.5));
                }
                if m.underline {
                    f.underline = Stroke::new(1.0, f.color);
                }
                if m.strike {
                    f.strikethrough = Stroke::new(1.0, f.color);
                    f.color = t.subtle;
                }
            }
            inline::Kind::Delim => f.color = t.muted,
            inline::Kind::Href => {
                f.color = t.muted;
                f.font_id = font(W::Mono, size * 0.8);
            }
            inline::Kind::PageLink(_) => {
                let ok = (st.resolves)(piece);
                let c = if ok { t.iris } else { t.gold };
                f.color = t.readable(c, t.surface);
                f.font_id = font(if heading { W::Bold } else { W::Medium }, size);
                f.background = Theme::tint(c, 0.14);
            }
            inline::Kind::HardBreak => {}
        }
        job.append(piece, 0.0, f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_lines() {
        let text = "# Head\n> - quoted item\n```\n# not a head\n```\n![x](/files/a)\n---\nplain";
        let kinds: Vec<Kind> = lines(text).into_iter().map(|l| l.kind).collect();
        assert_eq!(
            kinds,
            vec![
                Kind::Heading(1),
                Kind::Text,
                Kind::Fence,
                Kind::Code,
                Kind::Fence,
                Kind::Image("/files/a".into()),
                Kind::Rule,
                Kind::Text
            ]
        );
        let quoted = &lines(text)[1];
        assert!(quoted.quote);
        assert_eq!(quoted.prefix, 4);
        assert_eq!(lines("- [x] done")[0].prefix, 6);
    }

    #[test]
    fn the_job_covers_every_byte() {
        let t = crate::theme::Theme::MAIN;
        let style = Style {
            t: &t,
            resolves: &|_| true,
            image_height: &|_| 100.0,
        };
        let text = "# A **b**\n- [[Page]] and [x](https://y)\n\n```\ncode\n```\n![](/files/z)";
        let job = job(text, &style, 500.0);
        assert_eq!(job.text, text);
    }
}
