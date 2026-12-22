//! Draws the document as white pages on the desk, and turns clicks and drags into positions.

use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, EventFilter, Galley, Id, Pos2, Rect, ScrollArea, Sense,
    Stroke, Ui, emath::TSTransform, pos2, text::CCursor, vec2,
};

use super::{Editor, Outcome};
use crate::doc::edit::Pos;
use crate::doc::Block;
use crate::images::{Images, State};
use crate::layout::{self, BASE_PT, INK, LINE, Look, MUTED, PX_PER_PT, TH_BG};
use crate::model::Document;
use crate::theme::Theme;

const DESK_PAD: f32 = 32.0;
/// The desk and the page margin around the text in a window narrower than the page.
const TIGHT_PAD: f32 = 8.0;
const TIGHT_MARGIN: f32 = 16.0;
const SELECTION: Color32 = Color32::from_rgba_premultiplied(0x1b, 0x24, 0x08, 0x47);

pub fn editor_id(doc_id: &str) -> Id {
    Id::unique(("docs-editor", doc_id))
}

fn code_pad() -> f32 {
    0.7 * 9.5 * PX_PER_PT
}

/// Where a text block's galley starts, relative to the text column.
fn galley_offset(pl: &layout::Placed) -> egui::Vec2 {
    match &pl.look {
        Look::Text { code, galley, .. } => vec2(pl.x + layout::anchor(galley), pl.y + if *code { code_pad() } else { 0.0 }),
        _ => vec2(pl.x, pl.y),
    }
}

fn text_of(pl: &layout::Placed) -> Option<&Arc<Galley>> {
    match &pl.look {
        Look::Text { galley, .. } => Some(galley),
        _ => None,
    }
}

impl Editor {
    /// The document position under a point in screen coordinates.
    pub fn pos_at(&self, p: Pos2) -> Option<Pos> {
        let layout = self.layout.as_ref()?;
        let local = p - self.origin;
        let mut best: Option<(f32, &layout::Placed)> = None;
        for pl in layout.placed.iter().filter(|pl| text_of(pl).is_some()) {
            let (top, bottom) = (pl.y, pl.y + pl.height);
            let dist = if local.y < top { top - local.y } else if local.y > bottom { local.y - bottom } else { 0.0 };
            if best.is_none_or(|(d, _)| dist < d) {
                best = Some((dist, pl));
            }
        }
        let (_, pl) = best?;
        let g = text_of(pl)?;
        let c = g.cursor_from_pos(local - galley_offset(pl));
        Some(Pos::new(pl.block, c.index.0))
    }

    /// The caret's rectangle on screen.
    pub fn caret_rect(&self, at: Pos) -> Option<Rect> {
        let pl = self.layout.as_ref()?.find(at.block)?;
        let g = text_of(pl)?;
        Some(g.pos_from_cursor(CCursor::new(at.ch)).translate(self.origin.to_vec2() + galley_offset(pl)))
    }
}

/// Paints the selection inside one galley, from character `from` to `to`.
fn paint_selection(p: &egui::Painter, g: &Galley, at: Pos2, from: usize, to: usize) {
    let mut start = 0;
    for row in &g.rows {
        let glyphs = row.row.glyphs.len();
        let n = glyphs + usize::from(row.ends_with_newline);
        let (a, b) = (from.max(start), to.min(start + glyphs));
        let empty_row = glyphs == 0 && from <= start && to > start;
        if a < b || empty_row {
            let r = row.rect();
            let x = |i: usize| row.row.glyphs.get(i - start).map_or(r.max.x, |gl| row.pos.x + gl.pos.x);
            let x0 = x(a);
            let x1 = if to > start + glyphs { r.max.x + 4.0 } else { x(b) };
            p.rect_filled(Rect::from_min_max(pos2(at.x + x0, at.y + r.min.y), pos2(at.x + x1.max(x0 + 2.0), at.y + r.max.y)), 0.0, SELECTION);
        }
        start += n;
    }
}

fn dashed(p: &egui::Painter, a: Pos2, b: Pos2, color: Color32) {
    let mut x = a.x;
    while x < b.x {
        p.line_segment([pos2(x, a.y), pos2((x + 4.0).min(b.x), a.y)], Stroke::new(1.0, color));
        x += 8.0;
    }
}

fn paint_block(p: &egui::Painter, pl: &layout::Placed, origin: Pos2, col_w: f32, images: &Images, selected: bool) {
    let top = origin + vec2(0.0, pl.y);
    match &pl.look {
        Look::Text { galley, marker, quote, code } => {
            if *code {
                p.rect_filled(Rect::from_min_size(top, vec2(col_w, pl.height)), 0.0, layout::CODE_BG);
            }
            if *quote {
                p.rect_filled(Rect::from_min_size(top, vec2(3.0, pl.height)), 0.0, LINE);
            }
            let at = origin + galley_offset(pl);
            if let Some((text, font, color)) = marker
                && let Some(row) = galley.rows.first()
            {
                let r = row.rect();
                p.text(pos2(origin.x + pl.x - 0.45 * BASE_PT * PX_PER_PT, at.y + r.max.y - r.height() * 0.5), Align2::RIGHT_CENTER, text, font.clone(), *color);
            }
            p.galley(at, galley.clone(), INK);
        }
        Look::PageBreak => {
            let y = top.y + pl.height / 2.0;
            let c = if selected { layout::LINK } else { MUTED };
            dashed(p, pos2(top.x, y), pos2(top.x + col_w, y), if selected { c } else { LINE });
            let font = egui::FontId::new(8.0 * PX_PER_PT, egui::FontFamily::Name(crate::fonts::family_name(0, false, false).into()));
            let g = p.layout_no_wrap("PAGE BREAK".into(), font, c);
            let r = Rect::from_center_size(pos2(top.x + col_w / 2.0, y), g.size() + vec2(16.0, 0.0));
            p.rect_filled(r, 0.0, Color32::WHITE);
            p.galley(r.min + vec2(8.0, 0.0), g, c);
        }
        Look::Rule => {
            p.line_segment([top, top + vec2(col_w, 0.0)], Stroke::new(1.0, LINE));
        }
        Look::Table(cells) => {
            for c in cells {
                let r = c.rect.translate(top.to_vec2());
                if c.header {
                    p.rect_filled(r, 0.0, TH_BG);
                }
                p.rect_stroke(r, 0.0, Stroke::new(1.0, LINE), egui::StrokeKind::Middle);
                for (gy, g) in &c.galleys {
                    p.galley(r.min + vec2(0.5 * BASE_PT * PX_PER_PT + layout::anchor(g), *gy), g.clone(), INK);
                }
            }
        }
        Look::Image { src, alt } => {
            let r = Rect::from_min_size(top, vec2(pl.width, pl.height));
            match images.get(src) {
                Some(State::Ready(img)) => {
                    p.image(img.texture.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
                state => {
                    p.rect_filled(r, CornerRadius::same(4), Color32::from_rgb(0xee, 0xee, 0xee));
                    let label = match state {
                        Some(State::Failed(e)) => e.clone(),
                        _ if alt.is_empty() => "Loading image…".into(),
                        _ => alt.clone(),
                    };
                    let font = egui::FontId::new(9.0 * PX_PER_PT, egui::FontFamily::Name(crate::fonts::family_name(0, false, false).into()));
                    p.text(r.center(), Align2::CENTER_CENTER, label, font, MUTED);
                }
            }
        }
        Look::Unknown(g) => {
            p.galley(top, g.clone(), MUTED);
        }
    }
    if selected && !matches!(pl.look, Look::Text { .. } | Look::PageBreak) {
        p.rect_filled(Rect::from_min_size(top, vec2(pl.width.max(col_w.min(pl.width)), pl.height)), 0.0, SELECTION);
    }
}

pub fn show(ui: &mut Ui, t: &Theme, ed: &mut Editor, d: &mut Document, images: &Images, read_only: bool) -> Outcome {
    let ctx = ui.ctx().clone();
    let id = editor_id(&d.id);
    let focused = ctx.memory(|m| m.has_focus(id));
    let mut out = Outcome::default();
    if focused && !read_only {
        ctx.memory_mut(|m| m.set_focus_lock_filter(id, EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: false }));
        out = ed.keys(&ctx, d);
    }
    // An empty paragraph under the cursor is as tall as the text about to be typed.
    let typing = d.doc.para(ed.cursor.block).filter(|p| p.is_empty()).map(|_| ed.typing_style(d));
    let lay = layout::build(&d.doc, d.page_size, &(&ctx, images), typing.as_ref().map(|s| (ed.cursor.block, s)));
    let (page_w, page_h, margin) = lay.page_px();
    let stride = lay.stride();
    let col_w = page_w - 2.0 * margin;
    let pages = lay.pages.max(1);
    ed.layout = Some(lay);

    let full = ui.max_rect();
    ui.painter().rect_filled(full, 0.0, t.base);
    // A narrow window first shows smaller page margins, then a smaller page. The lines break as on paper.
    let tight = full.width() < page_w + 2.0 * DESK_PAD;
    let pad = if tight { TIGHT_PAD } else { DESK_PAD };
    let side = if tight { ((full.width() - col_w) / 2.0 - pad).clamp(TIGHT_MARGIN, margin) } else { margin };
    let page_w = col_w + 2.0 * side;
    let zoom = (full.width() / (page_w + 2.0 * pad)).min(1.0);
    let total = vec2(page_w + 2.0 * pad, pages as f32 * stride - layout::PAGE_GAP + 2.0 * pad) * zoom;
    // The drawing and the mouse work in page coordinates. This takes them to the screen.
    let to_screen = TSTransform::from_scaling(zoom);
    let to_page = to_screen.inverse();
    let follow = std::mem::take(&mut ed.follow);
    ScrollArea::both().id_salt(("doc-scroll", &d.id)).auto_shrink([false, false]).show(ui, |ui| {
        let avail = ui.available_width();
        let (area, _) = ui.allocate_exact_size(vec2(total.x.max(avail), total.y), Sense::hover());
        // egui drops focus from an id that no widget registers, so the pages use the editor id.
        let resp = ui.interact(area, id, Sense::click_and_drag());
        let area = to_page * area;
        let clip = to_page * ui.clip_rect();
        let left = area.center().x - page_w / 2.0;
        let page0 = pos2(left, area.min.y + pad);
        ed.origin = page0 + vec2(side, margin);
        let mut p = ui.painter().clone();
        p.set_clip_rect(clip);
        let first_shape = p.add(egui::Shape::Noop);
        let shadow = egui::epaint::Shadow { offset: [0, 2], blur: 14, spread: 0, color: Color32::from_black_alpha(if t.dark { 110 } else { 38 }) };
        let font9 = egui::FontId::new(9.0 * PX_PER_PT, egui::FontFamily::Name(crate::fonts::family_name(0, false, false).into()));
        for i in 0..pages {
            let r = Rect::from_min_size(page0 + vec2(0.0, i as f32 * stride), vec2(page_w, page_h));
            if !clip.intersects(r) {
                continue;
            }
            p.add(shadow.as_shape(r, CornerRadius::ZERO));
            p.rect_filled(r, 0.0, Color32::WHITE);
            if pages > 1 {
                p.text(pos2(r.max.x - side, r.max.y - margin / 2.0), Align2::RIGHT_CENTER, format!("{}", i + 1), font9.clone(), MUTED);
            }
        }

        let (a, b) = ed.range();
        let lay = ed.layout.as_ref().unwrap();
        for pl in &lay.placed {
            let screen = Rect::from_min_size(ed.origin + vec2(0.0, pl.y), vec2(col_w, pl.height));
            if !clip.expand(40.0).intersects(screen) {
                continue;
            }
            let selected = ed.has_selection() && pl.block >= a.block && pl.block <= b.block;
            if selected && let Some(g) = text_of(pl) {
                let from = if pl.block == a.block { a.ch } else { 0 };
                let to = if pl.block == b.block { b.ch } else { usize::MAX };
                paint_selection(&p, g, ed.origin + galley_offset(pl), from, to);
            }
            paint_block(&p, pl, ed.origin, col_w, images, selected && !matches!(pl.look, Look::Text { .. }) && !(pl.block == a.block || pl.block == b.block));
        }

        // Caret.
        let caret = ed.caret_rect(ed.cursor);
        let has_focus = ctx.memory(|m| m.has_focus(id));
        if let Some(c) = caret {
            if has_focus && !read_only {
                let on = (ed.blink.elapsed().as_millis() / 530).is_multiple_of(2);
                if on {
                    p.line_segment([c.center_top(), c.center_bottom()], Stroke::new(1.5, INK));
                }
                ctx.request_repaint_after(Duration::from_millis(530));
                ctx.output_mut(|o| o.ime = Some(egui::output::IMEOutput { rect: to_screen * area, cursor_rect: to_screen * c, purpose: Default::default(), should_interrupt_composition: false }));
            }
            if follow {
                ui.scroll_to_rect(to_screen * c.expand2(vec2(40.0, 60.0)), None);
            }
        }
        if zoom < 1.0 {
            let last_shape = p.add(egui::Shape::Noop);
            ctx.graphics_mut(|g| g.entry(p.layer_id()).transform_range(first_shape, last_shape, to_screen));
        }

        // Mouse.
        let pointer = ctx.input(|i| i.pointer.interact_pos()).map(|pt| to_page * pt);
        let pressed = ctx.input(|i| i.pointer.primary_pressed());
        let down = ctx.input(|i| i.pointer.primary_down());
        let mods = ctx.input(|i| i.modifiers);
        if resp.hovered() {
            let over_link = pointer.and_then(|pt| ed.pos_at(pt)).and_then(|pos| d.doc.para(pos.block).map(|pa| pa.style_at(pos.ch + 1).link.is_some()));
            ctx.set_cursor_icon(if mods.command && over_link == Some(true) { CursorIcon::PointingHand } else { CursorIcon::Text });
        }
        if pressed && resp.hovered() && let Some(pt) = pointer {
            ctx.memory_mut(|m| m.request_focus(id));
            if let Some(pos) = ed.pos_at(pt) {
                if mods.command
                    && let Some(href) = d.doc.para(pos.block).and_then(|pa| pa.style_at(pos.ch + 1).href())
                {
                    out.open_url = Some(href);
                } else {
                    ed.moved(pos, mods.shift);
                    ed.dragging = true;
                }
            }
        }
        if ed.dragging {
            if down {
                if let Some(pos) = pointer.and_then(|pt| ed.pos_at(pt)) {
                    ed.cursor = pos;
                }
                // Dragging past the visible part scrolls.
                if let Some(pt) = pointer
                    && (pt.y < clip.min.y + 20.0 || pt.y > clip.max.y - 20.0)
                {
                    ui.scroll_to_rect(to_screen * Rect::from_center_size(pt, vec2(10.0, 10.0)), None);
                    ctx.request_repaint();
                }
            } else {
                ed.dragging = false;
            }
        }
        if resp.triple_clicked() {
            let at = ed.cursor;
            ed.anchor = Pos::new(at.block, 0);
            ed.cursor = Pos::new(at.block, d.doc.len_of(at.block));
        } else if resp.double_clicked() {
            let (wa, wb) = d.doc.word_at(ed.cursor);
            ed.anchor = wa;
            ed.cursor = wb;
        }
    });
    if ed.want_focus {
        ed.want_focus = false;
        ctx.memory_mut(|m| m.request_focus(id));
    }
    // A table or image at the cursor's spot is skipped: the cursor stays in paragraphs.
    if !matches!(d.doc.blocks.get(ed.cursor.block), Some(Block::Para(_))) {
        ed.cursor = d.doc.clamp(ed.cursor);
        ed.anchor = d.doc.clamp(ed.anchor);
    }
    out
}
