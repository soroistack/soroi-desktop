//! Turns one pane's grid into quads: backgrounds, glyphs, lines, the cursor and pictures.

use std::collections::HashMap;
use std::ops::{Range, RangeInclusive};
use std::sync::Arc;

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::cell::{Flags, Hyperlink};
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor};

use crate::atlas::Atlas;
use crate::colors::{self, Palette};
use crate::font::{Face, Fonts};
use crate::graphics;
use crate::pane::{Pane, is_hidden_mark};
use crate::render::{Batch, Frame, ImageUpload, Inst, KIND_COLOR, KIND_IMAGE, KIND_MASK, rgba};
use crate::sprites;

#[derive(Default)]
pub struct Builder {
    bg: Vec<Inst>,
    below: Vec<(u64, Inst)>,
    text: Vec<Inst>,
    over: Vec<Inst>,
    above: Vec<(u64, Inst)>,
    images: HashMap<u64, ImageUpload>,
}

impl Builder {
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: [u8; 3], a: f32) {
        self.bg.push(Inst::rect(x, y, w, h, c, a));
    }

    pub fn finish(self, atlas: &mut Atlas) -> Frame {
        let mut instances = self.bg;
        let mut batches = Vec::new();
        let push_images =
            |instances: &mut Vec<Inst>, batches: &mut Vec<Batch>, list: Vec<(u64, Inst)>| {
                for (id, inst) in list {
                    let start = instances.len() as u32;
                    instances.push(inst);
                    batches.push(Batch {
                        start,
                        end: start + 1,
                        image: Some(id),
                    });
                }
            };
        batches.push(Batch {
            start: 0,
            end: instances.len() as u32,
            image: None,
        });
        push_images(&mut instances, &mut batches, self.below);
        let start = instances.len() as u32;
        instances.extend(self.text);
        instances.extend(self.over);
        batches.push(Batch {
            start,
            end: instances.len() as u32,
            image: None,
        });
        push_images(&mut instances, &mut batches, self.above);
        batches.retain(|b| b.end > b.start);
        Frame {
            instances,
            batches,
            uploads: std::mem::take(&mut atlas.uploads),
            images: self.images.into_values().collect(),
            generation: atlas.generation,
        }
    }
}

pub struct Look<'a> {
    pub pal: &'a Palette,
    /// Pane background, a little brighter for the focused pane when there are several.
    pub bg: [u8; 3],
    pub opacity: f32,
    pub focused: bool,
    pub cursor_on: bool,
    pub cursor_default: CursorShape,
    pub hover: Option<(usize, usize)>,
    /// A detected link under the pointer: row and columns.
    pub link: Option<(usize, Range<usize>)>,
    pub matches: &'a [RangeInclusive<Point>],
    pub current: Option<&'a RangeInclusive<Point>>,
    pub search_bg: [u8; 3],
    pub current_bg: [u8; 3],
    pub match_fg: [u8; 3],
    /// Pixels per point, for line widths.
    pub ppp: f32,
}

#[derive(Clone)]
struct SCell {
    c: char,
    zw: Option<Vec<char>>,
    fg: [u8; 3],
    bg: Option<[u8; 3]>,
    ul: [u8; 3],
    flags: Flags,
    link: Option<Hyperlink>,
}

/// Draws a pane. `origin` is the top left of the grid in window pixels; `area` the pane's rect.
pub fn draw(
    b: &mut Builder,
    fonts: &mut Fonts,
    atlas: &mut Atlas,
    pane: &Pane,
    origin: [f32; 2],
    area: [f32; 4],
    look: &Look,
) {
    let cell = fonts.cell;
    let (cw, ch) = (cell.w as f32, cell.h as f32);

    let t = pane.term.lock();
    let content = t.renderable_content();
    let off = content.display_offset as i32;
    let cols = t.columns();
    let rows = t.screen_lines();
    let over = content.colors;
    let sel = content.selection;
    let cur = content.cursor;
    let default_bg = look.pal.at(NamedColor::Background as usize, over);
    // The margin follows a background that the program sets with OSC 11, like Kitty.
    let margin = if look.bg == look.pal.bg() {
        default_bg
    } else {
        look.bg
    };
    b.rect(
        area[0],
        area[1],
        area[2] - area[0],
        area[3] - area[1],
        margin,
        look.opacity,
    );
    let mut cells: Vec<SCell> = vec![
        SCell {
            c: ' ',
            zw: None,
            fg: [0; 3],
            bg: None,
            ul: [0; 3],
            flags: Flags::empty(),
            link: None
        };
        rows * cols
    ];
    let mut marks: Vec<(i32, usize, u32)> = Vec::new();
    for ind in content.display_iter {
        let row = ind.point.line.0 + off;
        if row < 0 || row as usize >= rows || ind.point.column.0 >= cols {
            continue;
        }
        let c = ind.cell;
        let flags = c.flags;
        let mut fg = c.fg;
        if flags.intersects(Flags::DIM | Flags::DIM_BOLD) {
            fg = colors::dim(fg);
        }
        let mut fgc = look.pal.resolve(fg, over);
        let mut bgc = look.pal.resolve(c.bg, over);
        let mut bg_set = !matches!(c.bg, Color::Named(NamedColor::Background));
        if flags.contains(Flags::INVERSE) {
            std::mem::swap(&mut fgc, &mut bgc);
            bg_set = true;
        }
        if flags.contains(Flags::HIDDEN) {
            fgc = bgc;
        }
        let in_match = look.matches.iter().any(|m| m.contains(&ind.point));
        if look.current.is_some_and(|m| m.contains(&ind.point)) {
            bgc = look.current_bg;
            fgc = look.match_fg;
            bg_set = true;
        } else if in_match {
            bgc = look.search_bg;
            fgc = look.match_fg;
            bg_set = true;
        } else if sel.is_some_and(|s| s.contains(ind.point)) {
            bgc = look.pal.sel_bg;
            fgc = look.pal.sel_fg.unwrap_or(fgc);
            bg_set = true;
        }
        let zw = c.zerowidth().map(|z| {
            for ch in z {
                if graphics::is_mark(*ch) {
                    marks.push((row, ind.point.column.0, *ch as u32 - graphics::MARK_BASE));
                }
            }
            z.iter()
                .copied()
                .filter(|ch| !is_hidden_mark(*ch))
                .collect::<Vec<char>>()
        });
        let ul = c
            .underline_color()
            .map(|u| look.pal.resolve(u, over))
            .unwrap_or(fgc);
        cells[row as usize * cols + ind.point.column.0] = SCell {
            c: c.c,
            zw: zw.filter(|z| !z.is_empty()),
            fg: fgc,
            bg: (bg_set && bgc != default_bg || bg_set && in_match).then_some(bgc),
            ul,
            flags,
            link: c.hyperlink(),
        };
    }
    // Pictures that start above the view can still reach into it.
    let shared = pane.shared.lock().ok();
    let has_images = shared
        .as_ref()
        .is_some_and(|s| !s.graphics.placements.is_empty());
    if has_images {
        let top = -off;
        for l in (top - 100).max(t.topmost_line().0)..top {
            for col in 0..cols {
                if let Some(z) = t.grid()[Line(l)][Column(col)].zerowidth() {
                    for chr in z {
                        if graphics::is_mark(*chr) {
                            marks.push((l + off, col, *chr as u32 - graphics::MARK_BASE));
                        }
                    }
                }
            }
        }
    }
    let cursor_row = cur.point.line.0 + off;
    let cursor_shape = match cur.shape {
        CursorShape::Hidden => None,
        s if !look.focused => Some(if s == CursorShape::Block {
            CursorShape::HollowBlock
        } else {
            s
        }),
        s => Some(s),
    };
    let _ = look.cursor_default;
    let cursor_at = (cursor_row >= 0
        && (cursor_row as usize) < rows
        && look.cursor_on
        && cursor_shape.is_some())
    .then_some((
        cursor_row as usize,
        cur.point.column.0.min(cols.saturating_sub(1)),
    ));
    let cursor_wide =
        cursor_at.is_some_and(|(r, c)| cells[r * cols + c].flags.contains(Flags::WIDE_CHAR));
    let cursor_color = look.pal.cursor();
    if let (Some((r, c)), Some(CursorShape::Block)) = (cursor_at, cursor_shape) {
        let cl = &mut cells[r * cols + c];
        cl.bg = Some(cursor_color);
        cl.fg = look.pal.cursor_text.unwrap_or(default_bg);
    }
    drop(t);

    // The hovered hyperlink, to underline all of its cells.
    let hover_link = look
        .hover
        .and_then(|(r, c)| cells.get(r * cols + c).and_then(|s| s.link.clone()));

    let [ox, oy] = origin;
    let mut text = String::new();
    let mut col_of: Vec<u16> = Vec::new();
    let mut faces: Vec<(Range<usize>, Face)> = Vec::new();
    for r in 0..rows {
        let row = &cells[r * cols..(r + 1) * cols];
        let y = oy + r as f32 * ch;
        // Background runs.
        let mut c0 = 0;
        while c0 < cols {
            let Some(bg) = row[c0].bg else {
                c0 += 1;
                continue;
            };
            let mut c1 = c0 + 1;
            while c1 < cols && row[c1].bg == Some(bg) {
                c1 += 1;
            }
            b.rect(ox + c0 as f32 * cw, y, (c1 - c0) as f32 * cw, ch, bg, 1.0);
            c0 = c1;
        }
        // Text for shaping, and sprites.
        text.clear();
        col_of.clear();
        faces.clear();
        let mut any = false;
        for (c, sc) in row.iter().enumerate() {
            if sc.flags.contains(Flags::WIDE_CHAR_SPACER) {
                continue;
            }
            let face = Face {
                bold: sc.flags.contains(Flags::BOLD),
                italic: sc.flags.contains(Flags::ITALIC),
            };
            let start = text.len();
            let ch_ = if sprites::is_sprite(sc.c) {
                if !sc.flags.contains(Flags::HIDDEN)
                    && let Some(e) = fonts.sprite(atlas, sc.c, look.ppp)
                {
                    b.text.push(glyph(
                        ox + c as f32 * cw,
                        y,
                        e.w as f32,
                        e.h as f32,
                        &e,
                        sc.fg,
                        KIND_MASK,
                    ));
                }
                ' '
            } else if sc.c == '\0' || sc.c == '\t' {
                ' '
            } else {
                sc.c
            };
            if ch_ != ' ' {
                any = true;
            }
            text.push(ch_);
            if let Some(z) = &sc.zw {
                for zc in z {
                    text.push(*zc);
                }
                any = true;
            }
            col_of.resize(text.len(), c as u16);
            if face != Face::default() {
                match faces.last_mut() {
                    Some((rg, f)) if *f == face && rg.end == start => rg.end = text.len(),
                    _ => faces.push((start..text.len(), face)),
                }
            }
        }
        if any {
            let glyphs = fonts.shape_row(&text, &col_of, &faces);
            for g in glyphs.iter() {
                let c = g.col as usize;
                let sc = &row[c];
                if sc.flags.contains(Flags::HIDDEN) {
                    continue;
                }
                let Some(e) = fonts.glyph(atlas, g.key) else {
                    continue;
                };
                let x = ox + c as f32 * cw;
                if e.color {
                    let span = if sc.flags.contains(Flags::WIDE_CHAR) {
                        2.0
                    } else {
                        1.0
                    };
                    let s = ((span * cw) / e.w as f32).min(ch / e.h as f32).min(1.0);
                    let (w, h) = (e.w as f32 * s, e.h as f32 * s);
                    let gx = x + ((span * cw - w) / 2.0).round();
                    let gy = y + ((ch - h) / 2.0).round();
                    b.text.push(glyph(gx, gy, w, h, &e, [255; 3], KIND_COLOR));
                } else {
                    let gx = (x + e.left as f32 + g.dx).round();
                    let gy = (y + cell.baseline - e.top as f32 + g.dy).round();
                    b.text
                        .push(glyph(gx, gy, e.w as f32, e.h as f32, &e, sc.fg, KIND_MASK));
                }
            }
        }
        // Lines under and through text.
        for (c, sc) in row.iter().enumerate() {
            let x = ox + c as f32 * cw;
            let link_hover = hover_link
                .as_ref()
                .is_some_and(|l| sc.link.as_ref() == Some(l))
                || look
                    .link
                    .as_ref()
                    .is_some_and(|(lr, range)| *lr == r && range.contains(&c));
            let f = sc.flags;
            let uy = y + cell.underline;
            let st = cell.stroke;
            if link_hover {
                b.over.push(Inst::rect(x, uy, cw, st, look.pal.url, 1.0));
            } else if f.contains(Flags::UNDERCURL) {
                if let Some(e) = fonts.undercurl(atlas) {
                    let gy = (uy + st / 2.0 - e.h as f32 / 2.0)
                        .round()
                        .min(y + ch - e.h as f32);
                    b.over
                        .push(glyph(x, gy, e.w as f32, e.h as f32, &e, sc.ul, KIND_MASK));
                }
            } else if f.contains(Flags::DOUBLE_UNDERLINE) {
                let y2 = (uy + st * 2.0).min(y + ch - st);
                let y1 = (y2 - st * 2.0).max(y);
                b.over.push(Inst::rect(x, y1, cw, st, sc.ul, 1.0));
                b.over.push(Inst::rect(x, y2, cw, st, sc.ul, 1.0));
            } else if f.contains(Flags::DOTTED_UNDERLINE) {
                let dot = st.max(1.0);
                let mut dx = 0.0;
                while dx + dot <= cw {
                    b.over.push(Inst::rect(x + dx, uy, dot, st, sc.ul, 1.0));
                    dx += dot * 2.0;
                }
            } else if f.contains(Flags::DASHED_UNDERLINE) {
                let dash = (cw * 0.4).round();
                b.over.push(Inst::rect(x, uy, dash, st, sc.ul, 1.0));
                b.over
                    .push(Inst::rect(x + cw / 2.0, uy, dash, st, sc.ul, 1.0));
            } else if f.contains(Flags::UNDERLINE) {
                b.over.push(Inst::rect(x, uy, cw, st, sc.ul, 1.0));
            }
            if f.contains(Flags::STRIKEOUT) {
                b.over
                    .push(Inst::rect(x, y + cell.strike, cw, st, sc.fg, 1.0));
            }
        }
    }

    // The cursor, when it is not a filled block (that one is a cell color above).
    if let (Some((r, c)), Some(shape)) = (cursor_at, cursor_shape) {
        let x = ox + c as f32 * cw;
        let y = oy + r as f32 * ch;
        let w = if cursor_wide { cw * 2.0 } else { cw };
        let t = (1.5 * look.ppp).round().max(1.0);
        match shape {
            CursorShape::Beam => b.over.push(Inst::rect(x, y, t, ch, cursor_color, 1.0)),
            CursorShape::Underline => {
                b.over
                    .push(Inst::rect(x, y + ch - t, w, t, cursor_color, 1.0))
            }
            CursorShape::HollowBlock => {
                let t = look.ppp.round().max(1.0);
                b.over.push(Inst::rect(x, y, w, t, cursor_color, 1.0));
                b.over
                    .push(Inst::rect(x, y + ch - t, w, t, cursor_color, 1.0));
                b.over.push(Inst::rect(x, y, t, ch, cursor_color, 1.0));
                b.over
                    .push(Inst::rect(x + w - t, y, t, ch, cursor_color, 1.0));
            }
            _ => {}
        }
    }

    // Pictures.
    if let Some(sh) = shared {
        for (row, col, slot) in marks {
            let Some(p) = sh.graphics.placements.get(&slot) else {
                continue;
            };
            let Some(img) = sh.graphics.images.get(&p.image) else {
                continue;
            };
            let key = (pane.id << 32) | p.image as u64;
            b.images.entry(key).or_insert_with(|| ImageUpload {
                id: key,
                version: img.version,
                w: img.w,
                h: img.h,
                rgba: Some(Arc::clone(&img.rgba)),
            });
            let (sw, shh) = (p.src[2].max(1) as f32, p.src[3].max(1) as f32);
            let (w, h) = match p.fit {
                (0, 0) => (sw, shh),
                (c, 0) => (c as f32 * cw, c as f32 * cw * shh / sw),
                (0, r) => (r as f32 * ch * sw / shh, r as f32 * ch),
                (c, r) => (c as f32 * cw, r as f32 * ch),
            };
            let x0 = ox + col as f32 * cw + p.off[0] as f32;
            let y0 = oy + row as f32 * ch + p.off[1] as f32;
            let uv = [
                p.src[0] as f32 / img.w as f32,
                p.src[1] as f32 / img.h as f32,
                (p.src[0] + p.src[2]) as f32 / img.w as f32,
                (p.src[1] + p.src[3]) as f32 / img.h as f32,
            ];
            let Some(inst) = clipped(x0, y0, w, h, uv, area) else {
                continue;
            };
            if p.z < 0 {
                b.below.push((key, inst));
            } else {
                b.above.push((key, inst));
            }
        }
    }
}

fn glyph(x: f32, y: f32, w: f32, h: f32, e: &crate::atlas::Entry, c: [u8; 3], kind: u32) -> Inst {
    Inst {
        pos: [x, y],
        size: [w, h],
        uv: [
            e.x as f32,
            e.y as f32,
            (e.x + e.w) as f32,
            (e.y + e.h) as f32,
        ],
        color: rgba(c, 1.0),
        kind,
        _pad: [0; 3],
    }
}

/// A picture quad cut to the pane, with its texture coordinates cut to match.
fn clipped(x: f32, y: f32, w: f32, h: f32, uv: [f32; 4], area: [f32; 4]) -> Option<Inst> {
    let (x0, y0, x1, y1) = (
        x.max(area[0]),
        y.max(area[1]),
        (x + w).min(area[2]),
        (y + h).min(area[3]),
    );
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let fx = |px: f32| uv[0] + (uv[2] - uv[0]) * (px - x) / w;
    let fy = |py: f32| uv[1] + (uv[3] - uv[1]) * (py - y) / h;
    Some(Inst {
        pos: [x0, y0],
        size: [x1 - x0, y1 - y0],
        uv: [fx(x0), fy(y0), fx(x1), fy(y1)],
        color: [1.0; 4],
        kind: KIND_IMAGE,
        _pad: [0; 3],
    })
}
