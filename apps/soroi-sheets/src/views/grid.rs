//! The cell grid. Paints only the rows and columns in view, with headers that stay on screen.

use eframe::egui::text::{CCursor, CCursorRange, LayoutJob};
use eframe::egui::text_edit::TextEditState;
use eframe::egui::{
    self, Align2, Color32, CursorIcon, Frame, Id, Pos2, Rect, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, TextFormat, Ui, pos2, vec2,
};

use crate::app::{App, CELL_EDIT, Drag, Mode, Resize, Source};
use crate::formula::address::{MAX_COLS, MAX_ROWS, col_name, key, key_col};
use crate::formula::format::{Align, format_number_as};
use crate::formula::values::{Value, display};
use crate::model::MIN_COL_W;
use crate::sel::{self, Pos, Selection};
use crate::theme::parts::fill_color;
use crate::theme::{Theme, W, font};

pub const ROW_H: f32 = 26.0;
pub const HEAD_W: f32 = 48.0;
pub const HEAD_H: f32 = 26.0;

pub fn cursor_to_end(ctx: &egui::Context, id: Id, text: &str) {
    let mut st = TextEditState::load(ctx, id).unwrap_or_default();
    st.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(text.chars().count()))));
    st.store(ctx, id);
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Cell(Pos),
    Row(u32),
    Col(u32),
    Corner,
    ColEdge(u32),
}

enum Act {
    Select(Pos, bool),
    SetSel(Selection),
    Pick(Pos, bool),
    Refocus,
    Commit,
    Edit,
    Width(u32, f32),
}

/// Left edges of columns 0..=count, with the column being resized at its preview width.
fn edges(widths: &std::collections::BTreeMap<u32, f32>, count: u32, resize: Option<Resize>) -> Vec<f32> {
    let mut out = Vec::with_capacity(count as usize + 1);
    let mut x = 0.0;
    for c in 0..count {
        out.push(x);
        x += match resize {
            Some(r) if r.col == c => r.width,
            _ => widths.get(&c).copied().unwrap_or(crate::model::DEFAULT_COL_W),
        };
    }
    out.push(x);
    out
}

/// A colored box on every cell or range that the formula being typed points at on this tab.
/// The reference that a click, drag or arrow key is still changing has a dashed border.
fn ref_boxes(p: &egui::Painter, t: &Theme, e: &crate::app::EditState, tab_name: &str, rows: u32, cols: u32, cell_rect: &dyn Fn(u32, u32) -> Rect) {
    let Some(body) = e.text.strip_prefix('=') else { return };
    // Half-typed text, like an open quote, has no boxes until the next key.
    let Ok(tokens) = crate::formula::tokens::tokenize(body) else { return };
    let live_from = sel::live_pick(&e.text, e.picked).map(|pk| e.text[..pk.at].chars().count() - 1);
    let colors = [t.foam, t.gold, t.rose, t.pine, t.love];
    let wanted = tab_name.to_lowercase();
    for (i, tok) in tokens.iter().filter_map(|tk| match &tk.kind { crate::formula::tokens::Kind::Ref(r) => Some((tk.from, r)), _ => None }).enumerate() {
        let (from, r) = tok;
        if r.sheet.as_ref().is_some_and(|s| s.to_lowercase() != wanted) {
            continue;
        }
        let end = r.end.unwrap_or(r.start);
        let (r0, r1) = (r.start.row.unwrap_or(0), end.row.unwrap_or(rows - 1));
        let (top, bottom) = (r0.min(r1), r0.max(r1).min(rows - 1));
        let (left, right) = (r.start.col.min(end.col), r.start.col.max(end.col).min(cols - 1));
        if top >= rows || left >= cols {
            continue;
        }
        let rect = Rect::from_min_max(cell_rect(top, left).min, cell_rect(bottom, right).max);
        let c = colors[i % colors.len()];
        p.rect_filled(rect, 0.0, Theme::tint(c, 0.12));
        let stroke = Stroke::new(2.0, c);
        if live_from == Some(from) {
            let r = rect.shrink(1.0);
            let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
            p.extend(egui::Shape::dashed_line(&pts, stroke, 5.0, 3.0));
        } else {
            p.rect_stroke(rect, 0.0, stroke, StrokeKind::Inside);
        }
    }
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(bi) = app.book_index() else { return };
    let ctx = ui.ctx().clone();
    let App { books, view, .. } = app;
    let Some(v) = view.as_mut() else { return };
    let tab = &books[bi].tabs[v.tab];
    let (er, ec) = tab.extent();
    let rows = (er + 50).max(200).max(v.sel.focus.0 + 50).min(MAX_ROWS);
    let cols = (ec + 5).max(26).max(v.sel.focus.1 + 5).min(MAX_COLS);
    let edges = edges(&tab.col_widths, cols, v.resize);
    let size = vec2(HEAD_W + edges[cols as usize], HEAD_H + rows as f32 * ROW_H);

    if std::mem::take(&mut v.follow) {
        let (row, col) = v.sel.focus;
        let mut o = v.scroll;
        let (top, bottom) = (row as f32 * ROW_H, (row + 1) as f32 * ROW_H);
        let vh = v.viewport.y - HEAD_H;
        if top < o.y {
            o.y = top;
        } else if bottom > o.y + vh {
            o.y = bottom - vh;
        }
        let (left, right) = (edges[col as usize], edges[col as usize + 1]);
        let vw = v.viewport.x - HEAD_W;
        if left < o.x {
            o.x = left;
        } else if right > o.x + vw {
            o.x = (right - vw).min(left);
        }
        if o != v.scroll {
            v.set_scroll = Some(o);
        }
    }

    let mut sa = ScrollArea::both().id_salt(("grid", &v.id, v.tab)).auto_shrink([false, false]).scroll_source(
        egui::scroll_area::ScrollSource { drag: egui::scroll_area::DragScroll::Never, ..Default::default() },
    );
    if let Some(o) = v.set_scroll.take() {
        sa = sa.scroll_offset(o);
    }
    let mut acts = Vec::new();
    let out = sa.show_viewport(ui, |ui, vp| {
        ui.set_min_size(size);
        let origin = ui.max_rect().min;
        let clip = vp.translate(origin.to_vec2());
        let cells_clip = Rect::from_min_max(clip.min + vec2(HEAD_W, HEAD_H), clip.max);
        let p = ui.painter().clone();
        p.rect_filled(clip, 0.0, t.surface);
        let cell_rect = |r: u32, c: u32| {
            Rect::from_min_max(
                origin + vec2(HEAD_W + edges[c as usize], HEAD_H + r as f32 * ROW_H),
                origin + vec2(HEAD_W + edges[c as usize + 1], HEAD_H + (r + 1) as f32 * ROW_H),
            )
        };
        let col_at = |x: f32| (edges.partition_point(|&e| e <= x).max(1) - 1).min(cols as usize - 1) as u32;
        let first_row = (vp.min.y / ROW_H).floor().max(0.0) as u32;
        let last_row = (((vp.max.y - HEAD_H) / ROW_H).ceil().max(0.0) as u32).min(rows - 1);
        let first_col = col_at(vp.min.x);
        let last_col = col_at(vp.max.x - HEAD_W);

        let resp = ui.interact(clip, Id::unique("grid-hit"), Sense::click_and_drag());
        let hit = |pos: Pos2| -> Hit {
            let local = pos - origin;
            let in_head_y = pos.y < clip.min.y + HEAD_H;
            let in_head_x = pos.x < clip.min.x + HEAD_W;
            let cx = local.x - HEAD_W;
            let c = col_at(cx);
            let r = (((local.y - HEAD_H) / ROW_H).floor().max(0.0) as u32).min(rows - 1);
            match (in_head_y, in_head_x) {
                (true, true) => Hit::Corner,
                (true, false) => {
                    if (cx - edges[c as usize + 1]).abs() <= 4.0 {
                        Hit::ColEdge(c)
                    } else if c > 0 && (cx - edges[c as usize]).abs() <= 4.0 {
                        Hit::ColEdge(c - 1)
                    } else {
                        Hit::Col(c)
                    }
                }
                (false, true) => Hit::Row(r),
                (false, false) => Hit::Cell((r, c)),
            }
        };
        let hover = resp.hover_pos().map(hit);
        if matches!(hover, Some(Hit::ColEdge(_))) || v.resize.is_some() {
            ctx.set_cursor_icon(CursorIcon::ResizeHorizontal);
        } else if matches!(hover, Some(Hit::Cell(_))) {
            ctx.set_cursor_icon(CursorIcon::Cell);
        }
        let (pressed, down, released, shift) =
            ui.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.primary_released(), i.modifiers.shift));
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let last_cell = (rows - 1, cols - 1);
        if pressed
            && let Some(pos) = pointer
            && clip.contains(pos)
            && resp.hovered()
        {
            match hit(pos) {
                Hit::ColEdge(c) => {
                    let w = edges[c as usize + 1] - edges[c as usize];
                    v.resize = Some(Resize { col: c, start_x: pos.x, start_w: w, width: w });
                }
                Hit::Cell(cell) => {
                    let picks = v.edit.as_ref().is_some_and(|e| {
                        if shift { sel::live_pick(&e.text, e.picked).is_some() } else { e.pick_at().is_some() && cell != v.sel.anchor }
                    });
                    if picks {
                        acts.push(Act::Pick(cell, shift));
                        v.drag = Some(Drag::Pick);
                    } else {
                        if v.edit.is_some() {
                            acts.push(Act::Commit);
                        }
                        acts.push(Act::Select(cell, shift));
                        v.drag = Some(Drag::Cells);
                    }
                }
                Hit::Row(r) => {
                    acts.push(Act::Commit);
                    let s = if shift {
                        Selection { anchor: (v.sel.anchor.0, 0), focus: (r, last_cell.1) }
                    } else {
                        Selection { anchor: (r, 0), focus: (r, last_cell.1) }
                    };
                    acts.push(Act::SetSel(s));
                    v.drag = Some(Drag::Rows);
                }
                Hit::Col(c) => {
                    acts.push(Act::Commit);
                    let s = if shift {
                        Selection { anchor: (0, v.sel.anchor.1), focus: (last_cell.0, c) }
                    } else {
                        Selection { anchor: (0, c), focus: (last_cell.0, c) }
                    };
                    acts.push(Act::SetSel(s));
                    v.drag = Some(Drag::Cols);
                }
                Hit::Corner => {
                    acts.push(Act::Commit);
                    acts.push(Act::SetSel(Selection { anchor: (0, 0), focus: last_cell }));
                }
            }
        }
        if resp.double_clicked() && matches!(resp.interact_pointer_pos().map(hit), Some(Hit::Cell(_))) && v.edit.is_none() {
            acts.push(Act::Edit);
        }
        if down
            && !pressed
            && let Some(pos) = pointer
        {
            if let Some(r) = &mut v.resize {
                r.width = (r.start_w + pos.x - r.start_x).max(MIN_COL_W);
            } else if v.drag == Some(Drag::Pick) {
                let inside = pos.clamp(cells_clip.min, cells_clip.max - vec2(1.0, 1.0));
                let local = inside - origin;
                let cell = ((((local.y - HEAD_H) / ROW_H).floor().max(0.0) as u32).min(rows - 1), col_at(local.x - HEAD_W));
                let live = v.edit.as_ref().and_then(|e| sel::live_pick(&e.text, e.picked));
                if live.is_some_and(|p| p.focus != cell) {
                    acts.push(Act::Pick(cell, true));
                }
            } else if let Some(d) = v.drag {
                let inside = pos.clamp(cells_clip.min, cells_clip.max - vec2(1.0, 1.0));
                let local = inside - origin;
                let r = (((local.y - HEAD_H) / ROW_H).floor().max(0.0) as u32).min(rows - 1);
                let c = col_at(local.x - HEAD_W);
                let focus = match d {
                    Drag::Pick => v.sel.focus,
                    Drag::Cells => (r, c),
                    Drag::Rows => (r, last_cell.1),
                    Drag::Cols => (last_cell.0, c),
                };
                if focus != v.sel.focus {
                    acts.push(Act::SetSel(Selection { anchor: v.sel.anchor, focus }));
                }
            }
        }
        if released || !down {
            // The editor drops focus when the click ends: give it back.
            if v.drag == Some(Drag::Pick) {
                acts.push(Act::Refocus);
            }
            v.drag = None;
            if let Some(r) = v.resize.take() {
                acts.push(Act::Width(r.col, r.width));
            }
        }

        // Selection fill, grid lines, then values.
        let area = v.sel.area();
        let sel_rect = Rect::from_min_max(
            cell_rect(area.top.max(first_row), area.left.max(first_col)).min,
            cell_rect(area.bottom.min(last_row), area.right.min(last_col)).max,
        );
        let visible_sel = area.bottom >= first_row && area.top <= last_row && area.right >= first_col && area.left <= last_col;
        let multi = area.top != area.bottom || area.left != area.right;
        let grid = p.with_clip_rect(cells_clip);
        for r in first_row..=last_row {
            for (&k, cell) in tab.cells.range(key(r, first_col)..=key(r, last_col)) {
                if let Some(f) = cell.fill {
                    grid.rect_filled(cell_rect(r, key_col(k)), 0.0, fill_color(t, f));
                }
            }
        }
        if visible_sel && multi {
            grid.rect_filled(sel_rect, 0.0, Theme::tint(t.iris, 0.10));
        }
        let line = Stroke::new(1.0, if t.dark { t.hl_med } else { t.hl_low });
        // Lines on pixel centers stay sharp at fractional scales.
        for c in first_col..=last_col + 1 {
            let x = grid.round_to_pixel_center(origin.x + HEAD_W + edges[(c as usize).min(cols as usize)]);
            grid.vline(x, clip.y_range(), line);
        }
        for r in first_row..=last_row + 1 {
            let y = grid.round_to_pixel_center(origin.y + HEAD_H + r as f32 * ROW_H);
            grid.hline(clip.x_range(), y, line);
        }
        for r in first_row..=last_row {
            for (&k, cell) in tab.cells.range(key(r, first_col)..=key(r, last_col)) {
                let c = key_col(k);
                let value = v.values.get(&k).cloned().unwrap_or(Value::Empty);
                let text = match (&value, cell.number_format) {
                    (Value::Num(n), Some(f)) => format_number_as(*n, f),
                    _ => display(&value),
                };
                if text.is_empty() {
                    continue;
                }
                let rect = cell_rect(r, c);
                let natural = match value {
                    Value::Num(_) => Align::Right,
                    Value::Bool(_) => Align::Center,
                    _ => Align::Left,
                };
                let (anchor, x) = match cell.align.unwrap_or(natural) {
                    Align::Right => (Align2::RIGHT_CENTER, rect.max.x - 6.0),
                    Align::Center => (Align2::CENTER_CENTER, rect.center().x),
                    Align::Left => (Align2::LEFT_CENTER, rect.min.x + 6.0),
                };
                let color = if value.is_err() { t.readable(t.love, t.surface) } else { t.text };
                let w = if cell.bold { W::Bold } else { W::Regular };
                let format = TextFormat { font_id: font(w, 13.0), color, italics: cell.italic, ..Default::default() };
                let galley = p.layout_job(LayoutJob::single_section(text, format));
                let at = anchor.anchor_size(pos2(x, rect.center().y), galley.size()).min;
                p.with_clip_rect(rect.shrink(1.0).intersect(cells_clip)).galley(at, galley, color);
            }
        }
        if visible_sel {
            let sp = p.with_clip_rect(cells_clip);
            if multi {
                sp.rect_stroke(sel_rect, 0.0, Stroke::new(1.0, t.iris), StrokeKind::Inside);
            }
            let a = v.sel.anchor;
            sp.rect_stroke(cell_rect(a.0, a.1), 0.0, Stroke::new(2.0, t.iris), StrokeKind::Inside);
        }

        if let Some(e) = &v.edit {
            ref_boxes(&p.with_clip_rect(cells_clip), t, e, &tab.name, rows, cols, &cell_rect);
        }

        // Headers on top of the cells.
        let head_bg = t.base;
        let col_band = Rect::from_min_max(pos2(clip.min.x + HEAD_W, clip.min.y), pos2(clip.max.x, clip.min.y + HEAD_H));
        let row_band = Rect::from_min_max(pos2(clip.min.x, clip.min.y + HEAD_H), pos2(clip.min.x + HEAD_W, clip.max.y));
        p.rect_filled(col_band, 0.0, head_bg);
        p.rect_filled(row_band, 0.0, head_bg);
        let hp = p.with_clip_rect(col_band);
        for c in first_col..=last_col {
            let x0 = origin.x + HEAD_W + edges[c as usize];
            let x1 = origin.x + HEAD_W + edges[c as usize + 1];
            let r = Rect::from_min_max(pos2(x0, col_band.min.y), pos2(x1, col_band.max.y));
            let on = c >= area.left && c <= area.right;
            if on {
                hp.rect_filled(r, 0.0, Theme::tint(t.iris, 0.16));
            }
            hp.line_segment([r.right_top(), r.right_bottom()], line);
            hp.text(r.center(), Align2::CENTER_CENTER, col_name(c), font(if on { W::SemiBold } else { W::Medium }, 11.5), if on { t.text } else { t.subtle });
        }
        let rp = p.with_clip_rect(row_band);
        for r in first_row..=last_row {
            let y0 = origin.y + HEAD_H + r as f32 * ROW_H;
            let rr = Rect::from_min_max(pos2(row_band.min.x, y0), pos2(row_band.max.x, y0 + ROW_H));
            let on = r >= area.top && r <= area.bottom;
            if on {
                rp.rect_filled(rr, 0.0, Theme::tint(t.iris, 0.16));
            }
            rp.line_segment([rr.left_bottom(), rr.right_bottom()], line);
            rp.text(rr.center(), Align2::CENTER_CENTER, (r + 1).to_string(), font(if on { W::SemiBold } else { W::Medium }, 11.5), if on { t.text } else { t.subtle });
        }
        let corner = Rect::from_min_size(clip.min, vec2(HEAD_W, HEAD_H));
        p.rect_filled(corner, 0.0, head_bg);
        p.line_segment([col_band.left_bottom(), col_band.right_bottom()], Stroke::new(1.0, t.hl_med));
        p.line_segment([row_band.right_top() - vec2(0.0, HEAD_H), row_band.right_bottom()], Stroke::new(1.0, t.hl_med));

        // The editor sits over the active cell.
        if let Some(e) = &mut v.edit {
            let a = v.sel.anchor;
            let base = cell_rect(a.0, a.1);
            let text_w = ui.fonts_mut(|f| f.layout_no_wrap(e.text.clone(), font(W::Regular, 13.0), Color32::PLACEHOLDER).size().x);
            let rect = Rect::from_min_size(base.min, vec2(base.width().max(text_w + 16.0), base.height()));
            p.rect_filled(rect, 0.0, t.surface);
            p.rect_stroke(rect, 0.0, Stroke::new(2.0, t.iris), StrokeKind::Inside);
            let edit = ui.put(
                rect.shrink2(vec2(6.0, 2.0)),
                TextEdit::singleline(&mut e.text)
                    .id(Id::unique(CELL_EDIT))
                    .frame(Frame::NONE)
                    .font(font(W::Regular, 13.0))
                    .text_color(t.text)
                    .align(Align2::LEFT_CENTER)
                    .desired_width(rect.width() - 12.0),
            );
            if e.fresh && e.source == Source::Cell {
                edit.request_focus();
                cursor_to_end(&ctx, Id::unique(CELL_EDIT), &e.text);
                e.fresh = false;
            }
            if edit.has_focus() && e.source == Source::Bar {
                e.source = Source::Cell;
            }
        }
    });
    v.scroll = out.state.clamped_offset();
    v.viewport = out.inner_rect.size();

    for act in acts {
        match act {
            Act::Select(pos, extend) => app.select(pos, extend),
            Act::SetSel(s) => {
                if let Some(v) = &mut app.view {
                    v.sel = s;
                }
            }
            Act::Pick(pos, extend) => {
                app.pick_ref(pos, extend);
            }
            Act::Refocus => {
                if let Some(e) = app.view.as_mut().and_then(|v| v.edit.as_mut()) {
                    let id = if e.source == Source::Cell { CELL_EDIT } else { crate::app::BAR_EDIT };
                    ctx.memory_mut(|m| m.request_focus(Id::unique(id)));
                    cursor_to_end(&ctx, Id::unique(id), &e.text);
                    e.fresh = false;
                }
            }
            Act::Commit => app.finish(&ctx, None),
            Act::Edit => app.start_edit(Mode::Edit, None, Source::Cell),
            Act::Width(c, w) => app.set_width(c, w),
        }
    }
}
