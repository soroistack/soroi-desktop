//! The text of a message: marks, links, mentions, lists, quotes and code, with emojis as pictures.

use eframe::egui::{
    Align2, Color32, Context, CornerRadius, CursorIcon, Galley, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2,
    text::{LayoutJob, TextFormat},
    text_selection::LabelSelectionState,
    vec2,
};
use std::sync::Arc;

use crate::client::Client;
use crate::emoji;
use crate::text::{self, Block, Kind, Line, Piece, Style};
use crate::theme::{Theme, W, font, parts};
use crate::views::Action;

const SIZE: f32 = 14.0;
const LINE: f32 = 22.0;
/// The space an emoji takes in a line of text.
const EMOJI: f32 = 20.0;

/// What a part of the text does or shows.
#[derive(Clone)]
enum Part {
    Text,
    Link(String),
    Person(String),
    Code,
    Emoji(String),
}

struct Job {
    job: LayoutJob,
    parts: Vec<Part>,
    /// Where each part ends, in characters.
    ends: Vec<usize>,
}

impl Job {
    fn new(width: f32) -> Job {
        let mut job = LayoutJob::default();
        job.wrap.max_width = width.max(40.0);
        Job {
            job,
            parts: Vec::new(),
            ends: Vec::new(),
        }
    }

    fn push(&mut self, s: &str, format: TextFormat, part: Part) {
        self.job.append(s, 0.0, format);
        self.ends.push(self.ends.last().unwrap_or(&0) + s.chars().count());
        self.parts.push(part);
    }
}

pub fn format(t: &Theme, style: Style, mono: bool, color: Color32) -> TextFormat {
    let w = match (mono, style.bold) {
        (true, false) => W::Mono,
        (true, true) => W::MonoMedium,
        (false, true) => W::SemiBold,
        (false, false) => W::Regular,
    };
    TextFormat {
        font_id: font(w, if mono { SIZE - 1.0 } else { SIZE }),
        line_height: Some(LINE),
        color,
        italics: style.italic,
        strikethrough: if style.strike { Stroke::new(1.0, t.subtle) } else { Stroke::NONE },
        ..Default::default()
    }
}

/// Cuts text into runs. The flag tells which ones are an emoji.
pub fn split(s: &str) -> Vec<(&str, bool)> {
    let (mut out, mut from, mut at) = (Vec::new(), 0, 0);
    while at < s.len() {
        match emoji::at_start(&s[at..]) {
            Some(len) => {
                out.push((&s[from..at], false));
                out.push((&s[at..at + len], true));
                at += len;
                from = at;
            }
            None => at += s[at..].chars().next().map_or(1, char::len_utf8),
        }
    }
    out.push((&s[from..], false));
    out.retain(|r| !r.0.is_empty());
    out
}

/// Invisible characters exactly as wide as the picture that goes over them. They stay in the text, so
/// copying and the caret work.
pub fn emoji_format(ctx: &Context, e: &str) -> TextFormat {
    let wide = ctx.fonts_mut(|f| {
        f.layout_no_wrap(e.to_string(), font(W::Regular, SIZE), Color32::TRANSPARENT)
            .size()
            .x
    });
    let size = if wide > 1.0 { SIZE * EMOJI / wide } else { SIZE };
    TextFormat {
        font_id: font(W::Regular, size),
        line_height: Some(LINE),
        color: Color32::TRANSPARENT,
        ..Default::default()
    }
}

fn push_emoji(ctx: &Context, job: &mut Job, e: &str) {
    job.push(e, emoji_format(ctx, e), Part::Emoji(e.to_string()));
}

fn push_line(ctx: &Context, job: &mut Job, t: &Theme, c: &Client, line: &Line, color: Color32) {
    for Piece { kind, style, link, .. } in &line.pieces {
        let mut f = format(t, *style, false, color);
        let mut part = Part::Text;
        if let Some(href) = link {
            f.color = t.readable(t.iris, t.base);
            part = Part::Link(href.clone());
        }
        match kind {
            Kind::Text(s) => {
                for (run, is_emoji) in split(s) {
                    if is_emoji {
                        push_emoji(ctx, job, run)
                    } else {
                        job.push(run, f.clone(), part.clone())
                    }
                }
            }
            Kind::Code(s) => job.push(s, format(t, *style, true, t.text), if link.is_some() { part } else { Part::Code }),
            Kind::Mention(id) => {
                f.font_id = font(W::Medium, SIZE);
                let mine = *id == c.me;
                f.color = t.readable(if mine { t.gold } else { t.iris }, t.base);
                job.push(&format!("@{}", c.name(id)), f, Part::Person(id.clone()));
            }
            Kind::Emoji(name) if c.emojis.iter().any(|e| e.name == *name) => push_emoji(ctx, job, &format!(":{name}:")),
            Kind::Emoji(name) => job.push(&format!(":{name}:"), f, part),
            Kind::Markup => {}
        }
    }
}

/// Draws the text and its emoji pictures, and takes clicks on links and people.
fn galley(ui: &mut Ui, t: &Theme, c: &Client, id: Id, job: Job, at: Pos2, actions: &mut Vec<Action>) -> f32 {
    let (parts, ends) = (job.parts, job.ends);
    let part = |char: usize| ends.partition_point(|end| *end <= char);
    let galley = ui.fonts_mut(|f| f.layout_job(job.job));
    // The list only wants the height.
    if !ui.is_visible() {
        return galley.size().y;
    }
    let rect = Rect::from_min_size(at, galley.size());
    let resp = ui.interact(rect, id, Sense::CLICK | Sense::DRAG);
    let hit = |p: Pos2| char_at(&galley, p - at.to_vec2()).and_then(|c| parts.get(part(c)));
    if let Some(p) = resp.hover_pos() {
        match hit(p) {
            Some(Part::Link(href)) => {
                ui.set_cursor_icon(CursorIcon::PointingHand);
                resp.clone().on_hover_text_at_pointer(href);
            }
            Some(Part::Person(_)) => ui.set_cursor_icon(CursorIcon::PointingHand),
            _ => ui.set_cursor_icon(CursorIcon::Text),
        }
    }
    if resp.clicked()
        && let Some(p) = resp.interact_pointer_pos()
    {
        match hit(p) {
            Some(Part::Link(href)) => actions.push(Action::Link(href.clone())),
            Some(Part::Person(id)) => actions.push(Action::Person(id.clone())),
            _ => {}
        }
    }
    let mut from = 0;
    for row in &galley.rows {
        let mut last = usize::MAX;
        for (i, g) in row.row.glyphs.iter().enumerate() {
            let s = part(from + i);
            if let Some(Part::Emoji(e)) = parts.get(s)
                && s != last
            {
                let min = at + row.pos.to_vec2() + vec2(g.pos.x, (LINE - EMOJI) / 2.0);
                picture(ui, t, c, e, Rect::from_min_size(min, Vec2::splat(EMOJI)).shrink(1.0));
            }
            // Code and names get a soft tile behind them. Links get a line, closer than egui draws it.
            let (tile, link) = match parts.get(s) {
                Some(Part::Code) => (Some(t.hl_med), false),
                Some(Part::Person(id)) => (Some(Theme::tint(if *id == c.me { t.gold } else { t.iris }, 0.14)), false),
                Some(Part::Link(_)) => (None, true),
                _ => (None, false),
            };
            if s != last && (link || tile.is_some()) {
                let end = row.row.glyphs[i..]
                    .iter()
                    .enumerate()
                    .take_while(|(n, _)| part(from + i + n) == s)
                    .last();
                let right = end.map_or(g.pos.x, |(_, g)| g.pos.x + g.advance_width);
                let min = at + row.pos.to_vec2() + vec2(g.pos.x, 0.0);
                if let Some(fill) = tile {
                    let r = Rect::from_min_size(min, vec2(right - g.pos.x, LINE)).expand2(vec2(2.0, -2.0));
                    ui.painter().rect_filled(r, 5.0, fill);
                } else {
                    let line = Stroke::new(1.0, t.readable(t.iris, t.base).gamma_multiply(0.5));
                    ui.painter().hline(min.x..=min.x + right - g.pos.x, min.y + g.pos.y + 2.5, line);
                }
            }
            last = s;
        }
        from += row.char_count_including_newline().0;
    }
    LabelSelectionState::label_text_selection(ui, &resp, at, galley.clone(), t.text, Stroke::NONE);
    galley.size().y
}

/// The character under the pointer.
fn char_at(g: &Arc<Galley>, p: Pos2) -> Option<usize> {
    let at = g.rows.iter().position(|r| r.rect().y_range().contains(p.y))?;
    let row = &g.rows[at];
    let x = p.x - row.pos.x;
    let i = row
        .row
        .glyphs
        .iter()
        .position(|g| (g.pos.x..=g.pos.x + g.advance_width).contains(&x))?;
    Some(g.rows[..at].iter().map(|r| r.char_count_including_newline().0).sum::<usize>() + i)
}

/// One emoji, or a grey dot until its picture is there.
pub fn picture(ui: &Ui, t: &Theme, c: &Client, e: &str, rect: Rect) {
    if let Some(tex) = c.pictures.emoji(e, &c.emojis) {
        let size = tex.size_vec2();
        let k = (rect.width() / size.x).min(rect.height() / size.y);
        let r = Rect::from_center_size(rect.center(), size * k);
        ui.painter()
            .image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    } else {
        ui.painter().circle_filled(rect.center(), rect.height() * 0.4, t.hl_med);
    }
}

/// Draws a message body at `at` and returns its height.
#[allow(clippy::too_many_arguments)]
pub fn show(ui: &mut Ui, t: &Theme, c: &Client, id: Id, body: &str, edited: bool, at: Pos2, width: f32, actions: &mut Vec<Action>) -> f32 {
    if emoji::only_emojis(body) && !edited {
        return big(ui, t, c, body, at);
    }
    let blocks = text::parse(body);
    let mut y = at.y;
    let mut i = 0;
    while i < blocks.len() {
        let id = id.with(i);
        if y > at.y && !matches!((&blocks[i], &blocks[i - 1]), (Block::Line(_), Block::Line(_))) {
            y += 4.0;
        }
        match &blocks[i] {
            Block::Line(_) => {
                let mut job = Job::new(width);
                let from = i;
                while let Some(Block::Line(l)) = blocks.get(i) {
                    if i > from {
                        job.push("\n", format(t, Style::default(), false, t.text), Part::Text);
                    }
                    push_line(ui.ctx(), &mut job, t, c, l, t.text);
                    i += 1;
                }
                i -= 1;
                if job.job.is_empty() {
                    y += LINE;
                } else {
                    y += galley(ui, t, c, id, job, pos2(at.x, y), actions);
                }
            }
            Block::Quote(lines) => {
                let mut job = Job::new(width - 14.0);
                for (n, l) in lines.iter().enumerate() {
                    if n > 0 {
                        job.push("\n", format(t, Style::default(), false, t.subtle), Part::Text);
                    }
                    push_line(ui.ctx(), &mut job, t, c, l, t.subtle);
                }
                let h = galley(ui, t, c, id, job, pos2(at.x + 14.0, y), actions);
                ui.painter()
                    .rect_filled(Rect::from_min_size(pos2(at.x, y + 2.0), vec2(3.0, h - 4.0)), 2.0, t.hl_high);
                y += h;
            }
            Block::List { start, items } => {
                let last = start.map(|s| (s + items.len() as u32).to_string().len()).unwrap_or(1);
                let indent = start.map_or(18.0, |_| 14.0 + last as f32 * 8.0);
                for (n, l) in items.iter().enumerate() {
                    match start {
                        Some(s) => {
                            let label = format!("{}.", s + n as u32);
                            parts::text(
                                ui.painter(),
                                pos2(at.x + indent - 6.0, y + LINE / 2.0),
                                Align2::RIGHT_CENTER,
                                &label,
                                W::Regular,
                                SIZE,
                                t.subtle,
                            );
                        }
                        None => {
                            ui.painter().circle_filled(pos2(at.x + 7.0, y + LINE / 2.0 + 0.5), 2.2, t.subtle);
                        }
                    }
                    let mut job = Job::new(width - indent);
                    push_line(ui.ctx(), &mut job, t, c, l, t.text);
                    if job.job.is_empty() {
                        y += LINE;
                    } else {
                        y += galley(ui, t, c, id.with(n), job, pos2(at.x + indent, y), actions);
                    }
                }
            }
            Block::Code { text, .. } => {
                let mut job = LayoutJob::default();
                job.wrap.max_width = width - 24.0;
                let f = TextFormat {
                    font_id: font(W::Mono, 12.5),
                    line_height: Some(19.0),
                    color: t.text,
                    ..Default::default()
                };
                job.append(text, 0.0, f);
                let g = ui.fonts_mut(|f| f.layout_job(job));
                let rect = Rect::from_min_size(pos2(at.x, y), vec2(width, g.size().y + 18.0));
                y += rect.height();
                if ui.is_visible() {
                    ui.painter()
                        .rect_filled(rect, CornerRadius::same(8), t.surface.lerp_to_gamma(t.hl_low, 0.6));
                    let pos = rect.min + vec2(12.0, 9.0);
                    let resp = ui
                        .interact(Rect::from_min_size(pos, g.size()), id, Sense::CLICK | Sense::DRAG)
                        .on_hover_cursor(CursorIcon::Text);
                    LabelSelectionState::label_text_selection(ui, &resp, pos, g, t.text, Stroke::NONE);
                }
            }
        }
        i += 1;
    }
    if edited {
        parts::text(
            ui.painter(),
            pos2(at.x, y + 8.0),
            Align2::LEFT_CENTER,
            "Edited",
            W::Regular,
            11.0,
            t.muted,
        );
        y += 16.0;
    }
    y - at.y
}

/// A message of only emojis shows them big.
fn big(ui: &Ui, t: &Theme, c: &Client, body: &str, at: Pos2) -> f32 {
    let mut rest = body.trim();
    let mut x = at.x;
    while let Some(len) = emoji::at_start(rest) {
        picture(ui, t, c, &rest[..len], Rect::from_min_size(pos2(x, at.y + 2.0), Vec2::splat(32.0)));
        x += 38.0;
        rest = rest[len..].trim_start();
    }
    38.0
}
