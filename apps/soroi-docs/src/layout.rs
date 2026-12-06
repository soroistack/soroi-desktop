//! Lays a doc out on pages, with the web app's numbers (96 dpi, 1 inch margins, 11 pt Arial at
//! 1.45 line height), so a document breaks into pages at about the same places in both apps.
//! Units are egui points, which match CSS pixels.

use std::sync::Arc;

use eframe::egui::{self, Color32, FontId, Galley, Stroke, TextFormat, text::LayoutJob, vec2};
use serde_json::Value;

use crate::doc::{Align, Block, Doc, Kind, Para, Style};
use crate::fonts::{self, MONO, font_id, font_of};

pub const PX_PER_PT: f32 = 4.0 / 3.0;
pub const PX_PER_MM: f32 = 96.0 / 25.4;
pub const MARGIN_MM: f32 = 25.4;
pub const PAGE_GAP: f32 = 24.0;
pub const BASE_PT: f32 = 11.0;
pub const FONT_SIZES: [f32; 13] = [8.0, 9.0, 10.0, 11.0, 12.0, 14.0, 16.0, 18.0, 20.0, 24.0, 28.0, 36.0, 48.0];

pub const INK: Color32 = Color32::from_rgb(0x1b, 0x1d, 0x22);
pub const MUTED: Color32 = Color32::from_rgb(0x5b, 0x5e, 0x66);
pub const LINE: Color32 = Color32::from_rgba_premultiplied(0x05, 0x05, 0x06, 0x2e);
pub const LINK: Color32 = Color32::from_rgb(0x24, 0x57, 0xc5);
pub const CODE_BG: Color32 = Color32::from_rgb(0xf2, 0xf2, 0xf2);
pub const TH_BG: Color32 = Color32::from_rgb(0xf5, 0xf5, 0xf5);
pub const DEFAULT_HIGHLIGHT: Color32 = Color32::from_rgb(0xff, 0xf5, 0x9d);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PageSize {
    #[default]
    A4,
    Letter,
}

impl PageSize {
    pub fn key(self) -> &'static str {
        match self {
            PageSize::A4 => "a4",
            PageSize::Letter => "letter",
        }
    }

    pub fn from_key(s: &str) -> Option<PageSize> {
        match s {
            "a4" => Some(PageSize::A4),
            "letter" => Some(PageSize::Letter),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            PageSize::A4 => "A4",
            PageSize::Letter => "Letter",
        }
    }

    pub fn mm(self) -> (f32, f32) {
        match self {
            PageSize::A4 => (210.0, 297.0),
            PageSize::Letter => (215.9, 279.4),
        }
    }

    /// Width, height and margin in points, rounded like the web.
    pub fn px(self) -> (f32, f32, f32) {
        let (w, h) = self.mm();
        ((w * PX_PER_MM).round(), (h * PX_PER_MM).round(), (MARGIN_MM * PX_PER_MM).round())
    }
}

/// Points from a CSS size like "12pt" or "16px".
pub fn points_of(size: Option<&str>) -> Option<f32> {
    let s = size?.trim();
    if let Some(v) = s.strip_suffix("pt") {
        return v.trim().parse().ok();
    }
    let v: f32 = s.strip_suffix("px")?.trim().parse().ok()?;
    Some((v * 0.75 * 2.0).round() / 2.0)
}

/// A CSS colour: `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()` or a few names.
pub fn color_of(css: &str) -> Option<Color32> {
    let s = css.trim().to_ascii_lowercase();
    if let Some(hex) = s.strip_prefix('#') {
        let n = |i: usize, len: usize| u8::from_str_radix(&hex[i..i + len], 16).ok();
        return match hex.len() {
            3 => Some(Color32::from_rgb(n(0, 1)? * 17, n(1, 1)? * 17, n(2, 1)? * 17)),
            6 => Some(Color32::from_rgb(n(0, 2)?, n(2, 2)?, n(4, 2)?)),
            8 => Some(Color32::from_rgba_unmultiplied(n(0, 2)?, n(2, 2)?, n(4, 2)?, n(6, 2)?)),
            _ => None,
        };
    }
    if let Some(inner) = s.strip_prefix("rgba(").or_else(|| s.strip_prefix("rgb(")).and_then(|r| r.strip_suffix(')')) {
        let parts: Vec<f32> = inner.split([',', ' ', '/']).filter(|p| !p.is_empty()).filter_map(|p| p.trim().parse().ok()).collect();
        let a = parts.get(3).map_or(255, |a| (a * 255.0) as u8);
        return Some(Color32::from_rgba_unmultiplied(*parts.first()? as u8, *parts.get(1)? as u8, *parts.get(2)? as u8, a));
    }
    match s.as_str() {
        "black" => Some(Color32::BLACK),
        "white" => Some(Color32::WHITE),
        "red" => Some(Color32::from_rgb(255, 0, 0)),
        "green" => Some(Color32::from_rgb(0, 128, 0)),
        "blue" => Some(Color32::from_rgb(0, 0, 255)),
        "yellow" => Some(Color32::from_rgb(255, 255, 0)),
        "gray" | "grey" => Some(Color32::from_rgb(128, 128, 128)),
        _ => None,
    }
}

/// The block's own font size in points, and its line height factor.
pub fn block_font(kind: &Kind) -> (f32, f32) {
    match kind {
        Kind::Heading(1) => (20.0, 1.25),
        Kind::Heading(2) => (16.0, 1.25),
        Kind::Heading(3) => (13.5, 1.25),
        Kind::Heading(_) => (12.0, 1.25),
        Kind::Code { .. } => (9.5, 1.55),
        _ => (BASE_PT, 1.45),
    }
}

/// What a run looks like: font, size in points, and the egui format.
pub fn format_of(kind: &Kind, st: &Style) -> TextFormat {
    let (base_pt, factor) = block_font(kind);
    let code_block = matches!(kind, Kind::Code { .. });
    let heading_bold = matches!(kind, Kind::Heading(3 | 4));
    let font = if code_block || st.code { MONO } else { font_of(st.font.as_deref()) };
    let pt = if code_block { base_pt } else { points_of(st.size.as_deref()).unwrap_or(if st.code { base_pt * 0.9 } else { base_pt }) };
    let px = pt * PX_PER_PT;
    let bold = st.bold || heading_bold;
    let face = fonts::faces().get(font, bold, st.italic);
    let mut color = st.color.as_deref().and_then(color_of).unwrap_or(match kind {
        Kind::Heading(4) | Kind::Quote => MUTED,
        _ => INK,
    });
    if st.link.is_some() && st.color.is_none() {
        color = LINK;
    }
    let background = match &st.highlight {
        Some(h) => color_of(h).unwrap_or(DEFAULT_HIGHLIGHT),
        None if st.code => Color32::from_rgb(0xf0, 0xf0, 0xf0),
        None => Color32::TRANSPARENT,
    };
    let line = Stroke::new((px / 14.0).max(1.0), color);
    TextFormat {
        font_id: font_id(font, bold, st.italic, px),
        line_height: Some((base_pt * PX_PER_PT * factor).max(px * factor)),
        color,
        background,
        italics: st.italic && face.fake_italic,
        underline: if st.underline || st.link.is_some() { line } else { Stroke::NONE },
        strikethrough: if st.strike { line } else { Stroke::NONE },
        valign: egui::Align::BOTTOM,
        ..Default::default()
    }
}

pub fn job_of(p: &Para, width: f32, typing: Option<&Style>) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    job.halign = match p.align {
        Some(Align::Center) => egui::Align::Center,
        Some(Align::Right) => egui::Align::RIGHT,
        _ => egui::Align::LEFT,
    };
    job.justify = p.align == Some(Align::Justify);
    if p.text.is_empty() {
        let st = typing.cloned().unwrap_or_default();
        job.append("", 0.0, format_of(&p.kind, &st));
        // An empty line is as tall as a line of its text.
        job.first_row_min_height = format_of(&p.kind, &st).line_height.unwrap_or(0.0);
    }
    for (run, st) in p.runs() {
        job.append(run, 0.0, format_of(&p.kind, st));
    }
    job
}

/// Where a galley sits in its box. egui lays right-aligned rows out left of x = 0 and centred rows
/// around it, so the galley goes that far in.
pub fn anchor(g: &Galley) -> f32 {
    let w = g.job.wrap.max_width;
    if !w.is_finite() {
        return 0.0;
    }
    match g.job.halign {
        egui::Align::Center => w / 2.0,
        egui::Align::Max => w,
        egui::Align::Min => 0.0,
    }
}

/// One laid-out block, in column coordinates: x from the left margin, y from the top of the
/// first page's text column, with page gaps included.
pub struct Placed {
    pub block: usize,
    pub y: f32,
    pub height: f32,
    pub x: f32,
    pub width: f32,
    pub look: Look,
}

pub enum Look {
    Text { galley: Arc<Galley>, marker: Option<(String, FontId, Color32)>, quote: bool, code: bool },
    PageBreak,
    Rule,
    Table(Vec<CellBox>),
    Image { src: String, alt: String },
    Unknown(Arc<Galley>),
}

pub struct CellBox {
    pub rect: egui::Rect,
    pub header: bool,
    pub galleys: Vec<(f32, Arc<Galley>)>,
}

pub struct Layout {
    pub placed: Vec<Placed>,
    pub pages: usize,
    pub size: PageSize,
}

impl Layout {
    pub fn page_px(&self) -> (f32, f32, f32) {
        self.size.px()
    }

    pub fn stride(&self) -> f32 {
        self.size.px().1 + PAGE_GAP
    }

    pub fn find(&self, block: usize) -> Option<&Placed> {
        self.placed.iter().find(|p| p.block == block)
    }
}

/// The web's `layoutPages`: blocks with a natural top and bottom (no gaps) get the gaps that move
/// them onto the next page.
#[derive(Clone, Copy, Debug)]
pub struct Unit {
    pub top: f32,
    pub bottom: f32,
    pub page_break: bool,
    pub keep_with_next: bool,
}

pub fn layout_pages(units: &[Unit], content_h: f32, stride: f32) -> (Vec<(usize, f32)>, usize) {
    let mut gaps = Vec::new();
    let mut added = 0.0;
    let mut break_page: Option<f32> = None;
    let mut end = 0.0;
    for (i, u) in units.iter().enumerate() {
        let top = u.top + added;
        let next = units.get(i + 1);
        let keeps = u.keep_with_next && !u.page_break && next.is_some_and(|n| !n.page_break && n.bottom - u.top <= content_h);
        let bottom = if keeps { next.unwrap().bottom } else { u.bottom } + added;
        let page = (top / stride).floor();
        let page_start = page * stride;
        let overflows = bottom > page_start + content_h + 0.5 && top > page_start + 0.5;
        let target = match break_page {
            Some(b) => ((b + 1.0) * stride).max(page_start),
            None if overflows => (page + 1.0) * stride,
            None => top,
        };
        if target > top {
            let h = (target - top).round();
            gaps.push((i, h));
            added += h;
        }
        break_page = u.page_break.then(|| ((u.top + added) / stride).floor());
        end = u.bottom + added;
    }
    let pages = if units.is_empty() {
        1
    } else {
        (((end - 1.0_f32).max(0.0)) / stride).floor() as usize + 1 + usize::from(break_page.is_some())
    };
    (gaps, pages)
}

fn em(kind: &Kind) -> f32 {
    block_font(kind).0 * PX_PER_PT
}

/// The gap above block `i` in the flow, like the web's CSS margins.
fn margin_above(blocks: &[Block], i: usize) -> f32 {
    if i == 0 {
        return 0.0;
    }
    let prev = blocks[i - 1].para().map(|p| &p.kind);
    match &blocks[i] {
        Block::Para(p) => match (&p.kind, prev) {
            (Kind::Item { .. }, Some(Kind::Item { .. })) => 0.2 * BASE_PT * PX_PER_PT,
            (Kind::Quote, Some(Kind::Quote)) => 0.0,
            (Kind::Heading(_), _) => 1.1 * em(&p.kind),
            (k, _) => 0.6 * em(k),
        },
        _ => 0.6 * BASE_PT * PX_PER_PT,
    }
}

/// The text of a list marker: bullets by depth, numbers counted per list and depth.
fn markers(blocks: &[Block]) -> Vec<Option<String>> {
    let mut out = vec![None; blocks.len()];
    let mut counts: Vec<u32> = Vec::new();
    for (i, b) in blocks.iter().enumerate() {
        let Some(Kind::Item { ordered, depth, start }) = b.para().map(|p| &p.kind) else {
            counts.clear();
            continue;
        };
        let d = *depth as usize;
        counts.truncate(d + 1);
        // A switch between bullets and numbers at the same depth starts a new list.
        let same_list = i > 0 && matches!(blocks[i - 1].para().map(|p| &p.kind), Some(Kind::Item { ordered: o, depth: pd, .. }) if *pd as usize > d || *o == *ordered);
        if counts.len() <= d || !same_list {
            counts.resize(d + 1, 0);
            counts[d] = start.saturating_sub(1);
        }
        counts[d] += 1;
        out[i] = Some(if *ordered {
            format!("{}.", counts[d])
        } else if d == 0 {
            "•".into()
        } else {
            "◦".into()
        });
    }
    out
}

pub trait Measure {
    fn galley(&self, job: LayoutJob) -> Arc<Galley>;
    /// The natural size of an image, when it is loaded.
    fn image_size(&self, src: &str) -> Option<egui::Vec2>;
}

impl Measure for (&egui::Context, &crate::images::Images) {
    fn galley(&self, job: LayoutJob) -> Arc<Galley> {
        self.0.fonts_mut(|f| f.layout_job(job))
    }
    fn image_size(&self, src: &str) -> Option<egui::Vec2> {
        self.1.size(src)
    }
}

fn table_look(node: &Value, width: f32, m: &dyn Measure) -> (Vec<CellBox>, f32) {
    let rows = node["content"].as_array().map(Vec::as_slice).unwrap_or_default();
    let cols = rows.iter().map(|r| r["content"].as_array().map_or(0, |c| c.iter().map(|c| c["attrs"]["colspan"].as_u64().unwrap_or(1) as usize).sum())).max().unwrap_or(1).max(1);
    let col_w = width / cols as f32;
    let (pad_x, pad_y) = (0.5 * BASE_PT * PX_PER_PT, 0.3 * BASE_PT * PX_PER_PT);
    let mut cells = Vec::new();
    let mut y = 0.0;
    for r in rows {
        let mut x = 0.0;
        let mut row_h: f32 = 0.0;
        let start = cells.len();
        for c in r["content"].as_array().map(Vec::as_slice).unwrap_or_default() {
            let span = c["attrs"]["colspan"].as_u64().unwrap_or(1).max(1) as f32;
            let w = col_w * span;
            let header = c["type"] == "tableHeader";
            let mut gy = pad_y;
            let mut galleys = Vec::new();
            for (k, para) in crate::doc::json::cell_paras(c).into_iter().enumerate() {
                let mut para = para;
                if header {
                    para.restyle(0, usize::MAX, &|s| s.bold = true);
                }
                if k > 0 {
                    gy += 0.3 * BASE_PT * PX_PER_PT;
                }
                let g = m.galley(job_of(&para, w - 2.0 * pad_x, None));
                let h = g.size().y;
                galleys.push((gy, g));
                gy += h;
            }
            row_h = row_h.max(gy + pad_y);
            cells.push(CellBox { rect: egui::Rect::from_min_size(egui::pos2(x, y), vec2(w, 0.0)), header, galleys });
            x += w;
        }
        for c in &mut cells[start..] {
            c.rect.set_height(row_h);
        }
        y += row_h;
    }
    (cells, y)
}

/// Lays the doc out. `typing` is the style for an empty paragraph under the cursor.
pub fn build(doc: &Doc, size: PageSize, m: &dyn Measure, typing: Option<(usize, &Style)>) -> Layout {
    let (_, page_h, margin) = size.px();
    let width = size.px().0 - 2.0 * margin;
    let content_h = page_h - 2.0 * margin;
    let marks = markers(&doc.blocks);
    let mut placed = Vec::with_capacity(doc.blocks.len());
    let mut y = 0.0;
    for (i, b) in doc.blocks.iter().enumerate() {
        y += margin_above(&doc.blocks, i);
        let (x, w, height, look) = match b {
            Block::Para(p) => {
                let em_base = BASE_PT * PX_PER_PT;
                let (x, inner_w, pad) = match &p.kind {
                    Kind::Item { depth, .. } => {
                        let x = 1.6 * em_base * (*depth as f32 + 1.0);
                        (x, width - x, 0.0)
                    }
                    Kind::Quote => (3.0 + em_base, width - 3.0 - em_base, 0.0),
                    Kind::Code { .. } => {
                        let e = em(&p.kind);
                        (0.9 * e, width - 1.8 * e, 0.7 * e)
                    }
                    _ => (0.0, width, 0.0),
                };
                let typed = typing.filter(|(b, _)| *b == i).map(|(_, s)| s);
                let galley = m.galley(job_of(p, inner_w, typed));
                let marker = marks[i].clone().map(|t| {
                    let st = p.spans.first().map(|s| s.style.clone()).unwrap_or_default();
                    let f = format_of(&p.kind, &Style { bold: st.bold, size: st.size.clone(), font: st.font.clone(), ..Style::default() });
                    (t, f.font_id, INK)
                });
                let code = matches!(p.kind, Kind::Code { .. });
                let h = galley.size().y.max(1.0) + 2.0 * pad;
                (x, inner_w, h, Look::Text { galley, marker, quote: p.kind == Kind::Quote, code })
            }
            Block::PageBreak => (0.0, width, 1.5 * BASE_PT * PX_PER_PT, Look::PageBreak),
            Block::Rule => (0.0, width, 1.0, Look::Rule),
            Block::Other(v) => match v["type"].as_str() {
                Some("table") => {
                    let (cells, h) = table_look(v, width, m);
                    (0.0, width, h, Look::Table(cells))
                }
                Some("image") => {
                    let src = v["attrs"]["src"].as_str().unwrap_or("").to_string();
                    let natural = m.image_size(&src);
                    let want_w = v["attrs"]["width"].as_f64().map(|w| w as f32).or(natural.map(|n| n.x)).unwrap_or(width);
                    let w = want_w.min(width);
                    let h = match (v["attrs"]["height"].as_f64(), natural) {
                        (_, Some(n)) if n.x > 0.0 => w * n.y / n.x,
                        (Some(h), _) => h as f32 * w / want_w.max(1.0),
                        _ => 160.0,
                    };
                    let alt = v["attrs"]["alt"].as_str().unwrap_or("").to_string();
                    (0.0, w, h, Look::Image { src, alt })
                }
                _ => {
                    let text = crate::doc::json::node_text(v);
                    let mut p = Para::plain(Kind::Paragraph, if text.is_empty() { "(content this app cannot show)" } else { &text });
                    p.restyle(0, usize::MAX, &|s| s.italic = true);
                    let g = m.galley(job_of(&p, width, None));
                    let h = g.size().y;
                    (0.0, width, h, Look::Unknown(g))
                }
            },
        };
        placed.push(Placed { block: i, y, height, x, width: w, look });
        y += height;
    }
    // Lists and quotes move to the next page as a whole, like the web's top-level nodes.
    let mut units: Vec<Unit> = Vec::new();
    let mut unit_of = Vec::with_capacity(placed.len());
    for (i, pl) in placed.iter().enumerate() {
        let kind = doc.blocks[i].para().map(|p| &p.kind);
        let prev = i.checked_sub(1).and_then(|j| doc.blocks[j].para()).map(|p| &p.kind);
        let joins = matches!((kind, prev), (Some(Kind::Item { .. }), Some(Kind::Item { .. })) | (Some(Kind::Quote), Some(Kind::Quote)));
        if joins {
            let u = units.last_mut().unwrap();
            u.bottom = pl.y + pl.height;
        } else {
            units.push(Unit {
                top: pl.y,
                bottom: pl.y + pl.height,
                page_break: matches!(doc.blocks[i], Block::PageBreak),
                keep_with_next: matches!(kind, Some(Kind::Heading(_))),
            });
        }
        unit_of.push(units.len() - 1);
    }
    let (gaps, pages) = layout_pages(&units, content_h, page_h + PAGE_GAP);
    let mut shift = vec![0.0; units.len()];
    let mut added = 0.0;
    let mut g = gaps.iter().peekable();
    for (u, s) in shift.iter_mut().enumerate() {
        while let Some((_, h)) = g.next_if(|(gi, _)| *gi == u) {
            added += h;
        }
        *s = added;
    }
    for (pl, u) in placed.iter_mut().zip(unit_of) {
        pl.y += shift[u];
    }
    Layout { placed, pages, size }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(top: f32, bottom: f32) -> Unit {
        Unit { top, bottom, page_break: false, keep_with_next: false }
    }

    #[test]
    fn moves_a_block_that_does_not_fit_to_the_next_page() {
        let (gaps, pages) = layout_pages(&[unit(0.0, 900.0), unit(910.0, 960.0)], 931.0, 1147.0);
        assert_eq!(gaps, vec![(1, 237.0)]);
        assert_eq!(pages, 2);
    }

    #[test]
    fn a_page_break_starts_the_next_block_on_a_new_page() {
        let units = [unit(0.0, 20.0), Unit { page_break: true, ..unit(30.0, 50.0) }, unit(60.0, 80.0)];
        let (gaps, pages) = layout_pages(&units, 931.0, 1147.0);
        assert_eq!(gaps, vec![(2, 1087.0)]);
        assert_eq!(pages, 2);
    }

    #[test]
    fn a_heading_moves_with_the_block_after_it() {
        let units = [unit(0.0, 880.0), Unit { keep_with_next: true, ..unit(890.0, 920.0) }, unit(930.0, 1000.0)];
        let (gaps, _) = layout_pages(&units, 931.0, 1147.0);
        assert_eq!(gaps, vec![(1, 257.0)]);
    }

    #[test]
    fn a_tall_block_at_the_top_of_a_page_stays() {
        let (gaps, pages) = layout_pages(&[unit(0.0, 2000.0)], 931.0, 1147.0);
        assert!(gaps.is_empty());
        assert_eq!(pages, 2);
    }

    #[test]
    fn reads_css_sizes_and_colours() {
        assert_eq!(points_of(Some("12pt")), Some(12.0));
        assert_eq!(points_of(Some("16px")), Some(12.0));
        assert_eq!(points_of(Some("big")), None);
        assert_eq!(color_of("#c00000"), Some(Color32::from_rgb(0xc0, 0, 0)));
        assert_eq!(color_of("#fff"), Some(Color32::WHITE));
        assert_eq!(color_of("rgb(1, 2, 3)"), Some(Color32::from_rgb(1, 2, 3)));
        assert_eq!(PageSize::A4.px(), (794.0, 1123.0, 96.0));
    }

    #[test]
    fn numbers_lists_per_depth() {
        let item = |ordered, depth| Block::Para(Para::new(Kind::Item { ordered, depth, start: 1 }));
        let blocks = vec![item(true, 0), item(true, 1), item(true, 1), item(true, 0), Block::Para(Para::new(Kind::Paragraph)), item(true, 0), item(false, 0)];
        let m: Vec<_> = markers(&blocks).into_iter().map(|m| m.unwrap_or_default()).collect();
        assert_eq!(m, ["1.", "1.", "2.", "2.", "", "1.", "•"]);
    }
}
