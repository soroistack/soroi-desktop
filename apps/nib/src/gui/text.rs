//! Paints cells of text. Letters come from the font, lines and blocks are drawn as shapes, so they join.

use std::collections::HashMap;

use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, Ui, Vec2, pos2, vec2};
use soroi_desktop_theme::{W, font};

use crate::color::{BOLD, ITALIC, STRIKE, Style, Theme, UNDERCURL, UNDERLINE};
use crate::grid::{self, Cell, Grid, TAIL};

/// The measures of the text.
pub struct Look {
    pub size: f32,
    /// A cell, in whole pixels of the screen.
    pub cell: Vec2,
    scale: f32,
    /// What the font leaves between a letter and the cell.
    space: f32,
    /// If a character is as wide as the others in the font.
    plain: HashMap<char, bool>,
}

impl Look {
    pub fn new(ui: &Ui, size: f32) -> Look {
        let scale = ui.pixels_per_point();
        let wide = ui.fonts_mut(|f| f.glyph_width(&font(W::Mono, size), 'm'));
        let cell = vec2((wide * scale).round().max(1.0) / scale, (size * 1.55 * scale).round() / scale);
        Look { size, cell, scale, space: cell.x - wide, plain: HashMap::new() }
    }

    /// Nothing is measured before the first frame.
    pub fn empty(size: f32) -> Look {
        Look { size, cell: vec2(8.0, 20.0), scale: 0.0, space: 0.0, plain: HashMap::new() }
    }

    pub fn fits(&self, ui: &Ui, size: f32) -> bool {
        self.size == size && self.scale == ui.pixels_per_point()
    }

    /// The size of the letters that are not code.
    pub fn small(&self) -> f32 {
        (self.size * 0.93).round()
    }

    pub fn snap(&self, v: f32) -> f32 {
        (v * self.scale).round() / self.scale
    }

    fn is_plain(&mut self, p: &Painter, c: char) -> bool {
        if c.is_ascii() {
            return true;
        }
        let (size, want) = (self.size, self.cell.x - self.space);
        *self.plain.entry(c).or_insert_with(|| {
            let f = font(W::Mono, size);
            p.fonts_mut(|x| x.has_glyph(&f, c) && (x.glyph_width(&f, c) - want).abs() < 0.01)
        })
    }

    pub fn font(&self, bold: bool) -> FontId {
        font(if bold { W::MonoMedium } else { W::Mono }, self.size)
    }
}

/// A part of a grid and where it goes.
pub struct Place {
    pub at: Pos2,
    /// The rows of the grid that show.
    pub rows: std::ops::Range<usize>,
    /// Backgrounds of the last column go on to here.
    pub right: f32,
}

pub fn paint(p: &Painter, k: &mut Look, th: &Theme, g: &Grid, at: &Place) {
    let c = k.cell;
    let y_of = |y: usize| at.at.y + (y - at.rows.start) as f32 * c.y;
    for y in at.rows.clone().filter(|y| *y < g.h) {
        let row = &g.cells[y * g.w..(y + 1) * g.w];
        backs(p, row, pos2(at.at.x, y_of(y)), c, at.right);
    }
    for y in at.rows.clone().filter(|y| *y < g.h) {
        let row = &g.cells[y * g.w..(y + 1) * g.w];
        letters(p, k, th, row, pos2(at.at.x, y_of(y)));
    }
}

fn backs(p: &Painter, row: &[Cell], at: Pos2, c: Vec2, right: f32) {
    let mut from = 0;
    while from < row.len() {
        let bg = row[from].style.bg;
        let n = row[from..].iter().take_while(|x| x.style.bg == bg).count();
        if let Some(bg) = bg {
            let end = if from + n == row.len() { right } else { at.x + (from + n) as f32 * c.x };
            let r = Rect::from_min_max(pos2(at.x + from as f32 * c.x, at.y), pos2(end, at.y + c.y));
            p.rect_filled(r, 0.0, bg);
        }
        from += n;
    }
}

fn letters(p: &Painter, k: &mut Look, th: &Theme, row: &[Cell], at: Pos2) {
    let c = k.cell;
    let mut job = LayoutJob::default();
    let mut from = 0;
    let flush = |job: &mut LayoutJob, from: usize| {
        if job.text.trim_end().is_empty() {
            return *job = LayoutJob::default();
        }
        job.wrap.max_width = f32::INFINITY;
        job.break_on_newline = false;
        let done = p.layout_job(std::mem::take(job));
        p.galley(pos2(at.x + from as f32 * c.x, at.y), done, Color32::PLACEHOLDER);
    };
    for (x, cell) in row.iter().enumerate() {
        let st = cell.style;
        let fg: Color32 = st.fg.unwrap_or(th.text).into();
        let own = Rect::from_min_size(pos2(at.x + x as f32 * c.x, at.y), c);
        if st.attrs & (UNDERLINE | UNDERCURL | STRIKE) != 0 {
            under(p, own, st, fg);
        }
        if cell.ch == TAIL {
            continue;
        }
        let shape = cell.extra.is_none() && drawn(p, own, cell.ch, fg);
        if !shape && cell.extra.is_none() && k.is_plain(p, cell.ch) {
            if job.text.is_empty() {
                from = x;
            }
            let format = TextFormat {
                font_id: k.font(st.attrs & BOLD != 0),
                extra_letter_spacing: k.space,
                line_height: Some(c.y),
                color: fg,
                italics: st.attrs & ITALIC != 0,
                ..Default::default()
            };
            job.append(cell.ch.encode_utf8(&mut [0; 4]), 0.0, format);
            continue;
        }
        flush(&mut job, from);
        if !shape {
            glyph(p, k, cell, own, fg);
        }
    }
    flush(&mut job, from);
}

/// One character in the middle of its cells.
pub fn glyph(p: &Painter, k: &Look, cell: &Cell, r: Rect, fg: Color32) {
    let mut s = cell.ch.to_string();
    s += cell.extra.as_deref().unwrap_or("");
    if s.trim().is_empty() {
        return;
    }
    let r = Rect::from_min_size(r.min, vec2(r.width() * grid::width(&s) as f32, r.height()));
    p.text(r.center(), Align2::CENTER_CENTER, s, k.font(cell.style.attrs & BOLD != 0), fg);
}

fn under(p: &Painter, r: Rect, st: Style, fg: Color32) {
    let c = st.sp.map_or(fg, Into::into);
    if st.attrs & STRIKE != 0 {
        p.hline(r.x_range(), r.center().y, Stroke::new(1.0, c));
    }
    let y = r.max.y - 3.0;
    if st.attrs & UNDERCURL != 0 {
        let step = r.width() / 4.0;
        let at = |i: usize| pos2(r.min.x + i as f32 * step, y + [0.0, 1.5, 0.0, -1.5, 0.0][i]);
        p.add(Shape::line((0..5).map(at).collect(), Stroke::new(1.2, c)));
    } else if st.attrs & UNDERLINE != 0 {
        p.hline(r.x_range(), y, Stroke::new(1.0, c));
    }
}

/// Draws lines, blocks and dots. False for every other character.
fn drawn(p: &Painter, r: Rect, ch: char, fg: Color32) -> bool {
    if !matches!(ch, '─'..='╿' | '▀'..='▐' | '▔' | '▕' | '●') {
        return false;
    }
    let part = |x0: f32, y0: f32, x1: f32, y1: f32| {
        let at = |x: f32, y: f32| pos2(r.min.x + x * r.width(), r.min.y + y * r.height());
        p.rect_filled(Rect::from_min_max(at(x0, y0), at(x1, y1)), 0.0, fg);
    };
    let m = r.center();
    // The sides a line goes to: up, down, left, right.
    let line = |to: [bool; 4]| {
        let st = Stroke::new(1.3, fg);
        if to[0] || to[1] {
            p.vline(m.x, if to[0] { r.min.y } else { m.y }..=if to[1] { r.max.y } else { m.y }, st);
        }
        if to[2] || to[3] {
            p.hline(if to[2] { r.min.x } else { m.x }..=if to[3] { r.max.x } else { m.x }, m.y, st);
        }
    };
    let bend = |down: bool, right: bool| {
        let (x, y) = (if right { r.max.x } else { r.min.x }, if down { r.max.y } else { r.min.y });
        let curve = (0..=8).map(|i| {
            let t = i as f32 / 8.0;
            let (a, b, c) = ((1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t), t * t);
            pos2(m.x * (a + b) + x * c, y * a + m.y * (b + c))
        });
        p.add(Shape::line(curve.collect(), Stroke::new(1.3, fg)));
    };
    match ch {
        '●' => drop(p.circle_filled(m, (r.width() * 0.36).min(r.height() * 0.2), fg)),
        '─' | '━' => line([false, false, true, true]),
        '│' | '┃' => line([true, true, false, false]),
        '┌' => line([false, true, false, true]),
        '┐' => line([false, true, true, false]),
        '└' => line([true, false, false, true]),
        '┘' => line([true, false, true, false]),
        '├' => line([true, true, false, true]),
        '┤' => line([true, true, true, false]),
        '┬' => line([false, true, true, true]),
        '┴' => line([true, false, true, true]),
        '┼' => line([true; 4]),
        '╭' => bend(true, true),
        '╮' => bend(true, false),
        '╯' => bend(false, false),
        '╰' => bend(false, true),
        '▀' => part(0.0, 0.0, 1.0, 0.5),
        '▔' => part(0.0, 0.0, 1.0, 0.1),
        '█' => part(0.0, 0.0, 1.0, 1.0),
        '▁'..='▇' => part(0.0, 1.0 - (ch as u32 - '▀' as u32) as f32 / 8.0, 1.0, 1.0),
        '▉'..='▏' => part(0.0, 0.0, 1.0 - (ch as u32 - '█' as u32) as f32 / 8.0, 1.0),
        '▐' => part(0.5, 0.0, 1.0, 1.0),
        '▕' => part(0.875, 0.0, 1.0, 1.0),
        _ => return false,
    }
    true
}

/// Draws text and gives the place after it.
pub fn label(p: &Painter, at: Pos2, s: &str, f: FontId, c: Color32) -> f32 {
    p.text(at, Align2::LEFT_CENTER, s, f, c).max.x
}

/// Draws text that ends at a place and gives where it starts.
pub fn label_end(p: &Painter, at: Pos2, s: &str, f: FontId, c: Color32) -> f32 {
    p.text(at, Align2::RIGHT_CENTER, s, f, c).min.x
}

/// The arrow of a folder or a commit.
pub fn arrow(p: &Painter, at: Pos2, open: bool, c: Color32) {
    let s = 3.0;
    let pts = if open {
        [vec2(-s, -s * 0.5), vec2(0.0, s * 0.5), vec2(s, -s * 0.5)]
    } else {
        [vec2(-s * 0.5, -s), vec2(s * 0.5, 0.0), vec2(-s * 0.5, s)]
    };
    p.add(Shape::line(pts.map(|v| at + v).to_vec(), Stroke::new(1.4, c)));
}
