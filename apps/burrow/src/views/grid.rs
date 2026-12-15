use std::path::PathBuf;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, Id, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2,
    text::{LayoutJob, TextWrapping},
    vec2,
};

use super::files::{Act, item_menu, rename_edit};
use crate::app::App;
use crate::format;
use crate::fs::Entry;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, font};
use crate::thumbs::{Thumb, Thumbs};

const MIN_CELL: f32 = 150.0;
const GAP: f32 = 10.0;
const PAD: f32 = 8.0;
const NAME_H: f32 = 34.0;
const META_H: f32 = 16.0;

/// The folder as a grid: images show small, text files their first lines, the rest a big icon.
#[allow(clippy::too_many_arguments)]
pub(super) fn show(ui: &mut Ui, t: &Theme, app: &mut App, body: Rect, acts: &mut Vec<Act>, place_paths: &[PathBuf], in_trash: bool, picking: bool) {
    let inner = body.shrink2(vec2(10.0, 0.0));
    let cols = (((inner.width() + GAP) / (MIN_CELL + GAP)).floor() as usize).max(1);
    let cell_w = (inner.width() - GAP * (cols - 1) as f32) / cols as f32;
    let thumb_h = ((cell_w - PAD * 2.0) * 0.8).round();
    let cell_h = PAD + thumb_h + 6.0 + NAME_H + META_H + PAD;
    let row_h = cell_h + GAP;
    app.table.cols = cols;
    app.table.line_h = row_h;

    let mut scroll = ScrollArea::vertical().id_salt(("grid", app.dir.clone())).auto_shrink([false, false]);
    if app.table.scroll_to_cursor {
        app.table.scroll_to_cursor = false;
        if let Some(i) = app.sel.cursor.as_ref().and_then(|n| app.table.rows.iter().position(|&i| app.listing.entries.get(i).is_some_and(|e| &e.name == n))) {
            let top = (i / cols) as f32 * row_h;
            let off = app.table.offset;
            if top < off {
                scroll = scroll.vertical_scroll_offset(top);
            } else if top + row_h > off + body.height() {
                scroll = scroll.vertical_scroll_offset(top + row_h - body.height());
            }
        }
    }
    let ctx = ui.ctx().clone();
    let thumbs = app.thumbs.get_or_insert_with(|| Thumbs::new(&ctx));
    thumbs.poll(&ctx);
    let rows = &app.table.rows;
    let entries = &app.listing.entries;
    let sel = &app.sel;
    let rename = &mut app.rename;
    let cut: Vec<PathBuf> = app.clip.as_ref().filter(|c| c.cut).map(|c| c.paths.clone()).unwrap_or_default();
    let out = ui
        .scope_builder(UiBuilder::new().max_rect(inner), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            scroll.show_rows(ui, row_h, rows.len().div_ceil(cols), |ui, range| {
                for line in range {
                    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::hover());
                    for col in 0..cols {
                        let Some(e) = rows.get(line * cols + col).and_then(|&i| entries.get(i)) else { break };
                        let cell = Rect::from_min_size(pos2(row.min.x + col as f32 * (cell_w + GAP), row.min.y), vec2(cell_w, cell_h));
                        let resp = ui.interact(cell, Id::unique(("cell", &e.path)), Sense::click());
                        let on = sel.names.contains(&e.name);
                        let is_cursor = sel.cursor.as_deref() == Some(e.name.as_str());
                        let renaming = rename.as_ref().is_some_and(|r| r.old == e.name);
                        let look = Look { on, cursor: is_cursor, hover: resp.hovered(), cut: cut.contains(&e.path), renaming };
                        paint(ui, t, cell, thumb_h, e, thumbs.get(e), look);
                        if renaming && let Some(rn) = rename.as_mut() {
                            let top = cell.min.y + PAD + thumb_h + 6.0;
                            rename_edit(ui, t, Rect::from_min_size(pos2(cell.min.x + 6.0, top), vec2(cell_w - 12.0, 26.0)), rn, acts);
                        }
                        if resp.double_clicked() {
                            acts.push(Act::Open(e.clone()));
                        } else if resp.clicked() {
                            acts.push(Act::Click(e.name.clone(), ui.input(|i| i.modifiers)));
                        }
                        if resp.secondary_clicked() {
                            acts.push(Act::SelectIfNot(e.name.clone()));
                        }
                        resp.context_menu(|ui| item_menu(ui, t, acts, e, place_paths, in_trash, picking));
                    }
                }
            })
        })
        .inner;
    app.table.offset = out.state.clamped_offset().y;
}

#[derive(Clone, Copy)]
struct Look {
    on: bool,
    cursor: bool,
    hover: bool,
    cut: bool,
    renaming: bool,
}

fn paint(ui: &Ui, t: &Theme, cell: Rect, thumb_h: f32, e: &Entry, thumb: Option<&Thumb>, look: Look) {
    let p = ui.painter();
    let radius = CornerRadius::same(8);
    if look.on {
        p.rect_filled(cell, radius, Theme::tint(t.iris, 0.16));
    } else if look.hover {
        p.rect_filled(cell, radius, t.overlay);
    }
    if look.cursor {
        let st = if look.on { Stroke::new(1.5, t.iris) } else { Stroke::new(1.0, t.hl_high) };
        p.rect_stroke(cell, radius, st, StrokeKind::Inside);
    }
    let fade = if look.cut { 0.45 } else { 1.0 };
    let tr = Rect::from_min_size(cell.min + vec2(PAD, PAD), vec2(cell.width() - PAD * 2.0, thumb_h));
    match thumb {
        // The whole image fits, so nothing is cut off while you look for it.
        Some(Thumb::Image(tex)) => {
            let s = tex.size_vec2();
            let k = (tr.width() / s.x).min(tr.height() / s.y);
            let img = Rect::from_center_size(tr.center(), s * k);
            egui::Image::new((tex.id(), img.size())).corner_radius(CornerRadius::same(4)).tint(Color32::WHITE.gamma_multiply(fade)).paint_at(ui, img);
        }
        Some(Thumb::Text(lines)) => {
            p.rect(tr, CornerRadius::same(6), t.base, Stroke::new(1.0, t.hl_low), StrokeKind::Inside);
            let clip = p.with_clip_rect(tr.shrink(7.0));
            let mut y = tr.min.y + 7.0;
            for l in lines {
                if y + 11.5 > tr.max.y - 7.0 {
                    break;
                }
                clip.text(pos2(tr.min.x + 8.0, y), Align2::LEFT_TOP, l, font(W::Mono, 9.0), t.subtle.gamma_multiply(fade));
                y += 11.5;
            }
        }
        None => {
            let s = thumb_h * 0.62;
            super::big_glyph(p, t, Rect::from_center_size(tr.center(), vec2(s, s)), Some(e));
        }
    }
    let name_top = tr.max.y + 6.0;
    let mut meta_y = name_top + 38.0;
    if !look.renaming {
        let c = if e.broken {
            t.love
        } else if look.on {
            t.iris
        } else if e.hidden() {
            t.subtle
        } else {
            t.text
        };
        let mut job = LayoutJob::single_section(e.name.clone(), egui::TextFormat { font_id: font(W::SemiBold, 12.5), color: c.gamma_multiply(fade), ..Default::default() });
        job.wrap = TextWrapping { max_width: cell.width() - 14.0, max_rows: 2, break_anywhere: true, overflow_character: Some('\u{2026}') };
        job.halign = egui::Align::Center;
        let g = p.layout_job(job);
        meta_y = name_top + 2.0 + g.size().y + 9.0;
        p.galley(pos2(cell.center().x, name_top + 2.0), g, c);
    }
    let meta = if e.dir { e.items.map(|n| format::count(n, "item", "items")).unwrap_or_default() } else { format::size(e.size) };
    let meta_c = t.muted.gamma_multiply(fade);
    let r = parts::text(p, pos2(cell.center().x, meta_y), Align2::CENTER_CENTER, &meta, W::Medium, 11.0, meta_c);
    if e.link {
        parts::icon(p, pos2(r.max.x + 10.0, r.center().y), Icon::Link, 10.0, meta_c);
    }
}
