//! The windows of a tab: text, terminals, the file tree and the files of a diff.

use eframe::egui::{Align2, Color32, CursorIcon, Id, Painter, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use soroi_desktop_theme::{Theme as UiTheme, W, font, layout};

use super::App;
use super::text::{self, Place, arrow, label, label_end};
use crate::buffer::Role;
use crate::grid::{self, Shape};
use crate::window::WinId;

/// How a window moves to its new top.
#[derive(Default)]
pub struct Glide {
    buf: usize,
    top: usize,
    /// The rows it still has to go.
    left: f32,
}

const PAD: f32 = 10.0;

impl App {
    /// The place of a window on the screen. Windows at the edge take what the cells leave over.
    pub fn window_rect(&self, id: WinId) -> Rect {
        let (r, c, a) = (self.ed.wins[&id].rect, self.look.cell, self.area);
        let end = |cells: usize, all: usize, at: f32, edge: f32, size: f32| {
            if cells >= all { edge } else { at + cells as f32 * size }
        };
        Rect::from_min_max(
            pos2(a.min.x + r.x as f32 * c.x, a.min.y + r.y as f32 * c.y),
            pos2(
                end(r.right(), self.ed.size.0, a.min.x, a.max.x, c.x),
                end(r.bottom(), self.ed.size.1, a.min.y, a.max.y, c.y),
            ),
        )
    }

    pub fn windows(&mut self, ui: &mut Ui) {
        let wins = self.ed.tabs[self.ed.tab].windows();
        self.glide.retain(|w, _| wins.contains(w));
        self.cursor = None;
        for id in &wins {
            let r = self.window_rect(*id);
            match self.ed.bufs[&self.ed.wins[id].buf].role {
                role @ (Role::Tree | Role::DiffFiles) => self.panel(ui, *id, r, role),
                _ => self.pane(ui, *id, r),
            }
        }
        self.borders(ui, &wins);
    }

    /// The rows a window is away from its place, and less with every frame.
    fn glide(&mut self, ui: &Ui, id: WinId) -> f32 {
        let w = &self.ed.wins[&id];
        let top = match (w.side, self.ed.diff()) {
            (Some(_), Some(d)) => d.top,
            _ => w.top,
        };
        let (buf, h) = (w.buf, w.rect.h);
        let g = self.glide.entry(id).or_default();
        if g.buf != buf || self.ed.terminal_live(id) {
            *g = Glide { buf, top, left: 0.0 };
        } else if g.top != top {
            let far = top.abs_diff(g.top);
            let lines = if top > g.top { g.top..top } else { top..g.top };
            let last = self.ed.bufs[&buf].text.len();
            let rows: usize = if far > h {
                0
            } else if w.side.is_some() || !w.wrap {
                far
            } else {
                lines.filter(|l| *l < last).map(|l| self.ed.rows_of(w, l)).sum()
            };
            let by = if top > g.top { rows as f32 } else { -(rows as f32) };
            // A jump over more than a window does not glide.
            g.left = if rows == 0 || rows > h { 0.0 } else { (g.left + by).clamp(-(h as f32), h as f32) };
            g.top = top;
        }
        if g.left != 0.0 {
            let dt = ui.input(|i| i.stable_dt).min(0.05);
            g.left *= (-dt / 0.035).exp();
            if g.left.abs() * self.look.cell.y < 0.5 {
                g.left = 0.0;
            }
            ui.request_repaint();
        }
        g.left
    }

    fn pane(&mut self, ui: &mut Ui, id: WinId, r: Rect) {
        let p = ui.painter_at(r);
        let th = self.ed.theme;
        let off = self.glide(ui, id);
        let (above, below) = (off.max(0.0).ceil() as usize, (-off).max(0.0).ceil() as usize);
        // One row more fills what the cells leave over at the bottom.
        let pane = self.ed.pane(id, above, below + 1);
        let c = self.look.cell;
        let y0 = self.look.snap(r.min.y + (off - pane.lead as f32) * c.y);
        if let Some((y, n)) = pane.line.filter(|_| id == self.ed.win_id()) {
            let strip = Rect::from_min_size(pos2(r.min.x, y0 + y as f32 * c.y), vec2(r.width(), n as f32 * c.y));
            p.rect_filled(strip, 0.0, th.ui.hl_low);
        }
        text::paint(
            &p,
            &mut self.look,
            &th,
            &pane.grid,
            &Place { at: pos2(r.min.x, y0), rows: 0..pane.grid.h, right: r.max.x },
        );
        let Some((x, y)) = pane.cursor else { return };
        let at = Rect::from_min_size(pos2(r.min.x + x as f32 * c.x, y0 + y as f32 * c.y), c);
        self.cursor = Some(at);
        if self.ed.cmdline.is_some() || self.ed.picker.is_some() {
            return;
        }
        let cell = &pane.grid.cells[y * pane.grid.w + x];
        let mut s = cell.ch.to_string();
        s += cell.extra.as_deref().unwrap_or("");
        let whole = Rect::from_min_size(at.min, vec2(c.x * grid::width(&s) as f32, c.y));
        let col = th.ui.text;
        if !self.ed.focused {
            p.rect_stroke(whole, 1.0, Stroke::new(1.0, th.ui.subtle), StrokeKind::Inside);
            return;
        }
        match self.ed.cursor_shape() {
            Shape::Block => {
                p.rect_filled(whole, 1.0, col);
                text::glyph(&p, &self.look, cell, at, th.ui.base);
            }
            Shape::Bar => drop(p.rect_filled(Rect::from_min_size(at.min, vec2(2.0, c.y)), 0.0, th.ui.foam)),
            Shape::Underline => {
                p.rect_filled(Rect::from_min_max(pos2(whole.min.x, whole.max.y - 3.0), whole.max), 0.0, col);
            }
        }
    }

    /// The file tree, the changed files or the commits.
    fn panel(&mut self, ui: &mut Ui, id: WinId, r: Rect, role: Role) {
        let off = self.glide(ui, id);
        let (th, c) = (self.ed.theme.ui, self.look.cell);
        let w = &self.ed.wins[&id];
        let (top, cur, me) = (w.top, w.cur.line, id == self.ed.win_id());
        let side = r.max.x < self.area.max.x - 1.0;
        let back = if side { Rect::from_min_max(r.min, pos2(r.max.x + c.x, r.max.y)) } else { r };
        let p = ui.painter_at(back);
        p.rect_filled(back, 0.0, th.surface);
        let first = top.saturating_sub(off.max(0.0).ceil() as usize);
        let rows = self.ed.panel_rows(role);
        for (i, row) in rows.iter().enumerate().skip(first) {
            let y = r.min.y + (i as f32 - top as f32 + off) * c.y;
            if y > r.max.y {
                break;
            }
            let at = Rect::from_min_size(pos2(back.min.x, y), vec2(back.width(), c.y));
            if i == cur {
                let fill = if me { th.hl_med } else { th.hl_med.gamma_multiply(0.55) };
                p.rect_filled(at.shrink2(vec2(4.0, 0.0)), 5.0, fill);
            }
            self.panel_row(&p, &th, at.shrink2(vec2(PAD, 0.0)), row, role);
        }
    }

    fn panel_row(&self, p: &Painter, th: &UiTheme, r: Rect, row: &crate::panel::Row, role: Role) {
        let size = self.look.size + 1.0;
        let mid = r.center().y;
        let mut end = r.max.x;
        for (s, c) in row.right.iter().rev() {
            let c = th.readable((*c).into(), th.surface);
            end = label_end(p, pos2(end, mid), s, font(W::Regular, size - 1.0), c) - 7.0;
        }
        let mut x = r.min.x + row.depth as f32 * 14.0;
        if let Some(open) = row.open {
            arrow(p, pos2(x + 4.0, mid), open, th.muted);
        }
        if row.open.is_some() || row.icon.is_some() && role == Role::Tree {
            x += 15.0;
        }
        if let Some((icon, c)) = row.icon {
            p.text(
                pos2(x + 7.0, mid),
                Align2::CENTER_CENTER,
                icon,
                font(W::Mono, size),
                th.readable(c.into(), th.surface),
            );
            x += 20.0;
        }
        if !row.hash.is_empty() {
            x = label(p, pos2(x, mid), &row.hash, font(W::Mono, size - 1.0), th.gold) + 10.0;
        }
        let weight = if row.strong { W::SemiBold } else { W::Regular };
        let g = layout::cut(p, &row.name, weight, size, row.colour.into(), (end - x).max(10.0));
        let wide = g.size();
        p.galley(pos2(x, mid - wide.y / 2.0), g, Color32::PLACEHOLDER);
        x += wide.x + 8.0;
        if !row.note.is_empty() && end - x > 24.0 {
            let g = layout::cut(p, &row.note, W::Regular, size - 1.0, th.muted, end - x);
            p.galley(pos2(x, mid - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        }
    }

    /// The lines between windows. The mouse moves them.
    fn borders(&mut self, ui: &mut Ui, wins: &[WinId]) {
        let (th, c, a) = (self.ed.theme.ui, self.look.cell, self.area);
        let p = ui.painter_at(a);
        for id in wins {
            let r = self.window_rect(*id);
            let w = &self.ed.wins[id];
            let b = &self.ed.bufs[&w.buf];
            let panel = matches!(b.role, Role::Tree | Role::DiffFiles);
            if r.max.x < a.max.x - 1.0 {
                let x = self.look.snap(r.max.x + c.x / 2.0);
                if !panel {
                    let gap = Rect::from_min_max(r.right_top(), pos2(r.max.x + c.x, r.max.y));
                    p.rect_filled(gap, 0.0, th.overlay);
                }
                let grab = Rect::from_x_y_ranges(x - 4.0..=x + 4.0, r.y_range());
                self.drag_border(ui, *id, true, grab);
            }
            if r.max.y < a.max.y - 1.0 {
                let y = self.look.snap(r.max.y + c.y / 2.0);
                let gap = Rect::from_min_max(r.left_bottom(), pos2(r.max.x + c.x, r.max.y + c.y));
                p.rect_filled(gap, 0.0, th.overlay);
                let grab = Rect::from_x_y_ranges(r.x_range(), y - 4.0..=y + 4.0);
                self.drag_border(ui, *id, false, grab);
            }
        }
        for id in wins {
            let r = self.window_rect(*id);
            let b = &self.ed.bufs[&self.ed.wins[id].buf];
            if r.min.y > a.min.y + 1.0 && matches!(b.role, Role::List | Role::Scratch | Role::Terminal) {
                let g = p.layout_no_wrap(b.title.clone(), font(W::Medium, self.look.small() - 1.0), th.subtle);
                let y = r.min.y - c.y / 2.0;
                let at = pos2(r.min.x + 12.0, y - g.size().y / 2.0);
                p.galley(at, g, th.subtle);
            }
        }
    }

    fn drag_border(&mut self, ui: &mut Ui, id: WinId, across: bool, grab: Rect) {
        let icon = if across { CursorIcon::ResizeHorizontal } else { CursorIcon::ResizeVertical };
        let d = ui.interact(grab, Id::unique(("nib-border", id, across)), Sense::drag()).on_hover_and_drag_cursor(icon);
        let Some(at) = d.interact_pointer_pos().filter(|_| d.dragged()) else { return };
        let (r, c) = (self.window_rect(id), self.look.cell);
        let by = if across { (at.x - r.max.x - c.x / 2.0) / c.x } else { (at.y - r.max.y - c.y / 2.0) / c.y };
        if by.abs() >= 0.6 {
            self.ed.move_border(id, across, by.round() as i32);
        }
    }
}
