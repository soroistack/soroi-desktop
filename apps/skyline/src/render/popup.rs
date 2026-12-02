//! Tooltips and tray menus. Both draw on their own popup surface below the bar.

use tiny_skia::Pixmap;

use super::Painter;
use super::paint::{fill, rounded, stroke};
use super::text::{Face, Line};
use crate::model::{Menu, MenuEntry};

const PAD: f32 = 12.0;
const RADIUS: f32 = 10.0;
const LINE_H: f32 = 21.0;
const ROW_H: f32 = 28.0;
const HEAD_H: f32 = 24.0;
const SEP_H: f32 = 9.0;
const PX: f32 = 13.0;
const MIN_MENU_W: f32 = 190.0;
const MAX_W: f32 = 520.0;

/// A menu row a click can hit, in logical pixels from the popup's top.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub y0: f32,
    pub y1: f32,
    pub id: i32,
    pub enabled: bool,
}

impl Painter {
    /// Logical size of a tooltip with these lines.
    pub fn tooltip_size(&self, lines: &[String]) -> (u32, u32) {
        let z = self.zoom;
        let w = lines.iter().map(|l| self.tip_line(l, z).0.width).fold(0.0, f32::max);
        let w = (w + PAD * 2.0 * z).min(MAX_W * z).ceil();
        let h = ((lines.len() as f32 * LINE_H + PAD * 2.0 - 4.0) * z).ceil();
        (w as u32, h as u32)
    }

    fn tip_line(&self, l: &str, s: f32) -> (Line, bool) {
        match l.strip_prefix('#') {
            Some(head) => (Line::fit(&self.fonts, Face::Bold, PX * s, head.trim(), (MAX_W - PAD * 2.0) * s), true),
            None => (Line::fit_with(&self.fonts, Face::Medium, PX * s, l, (MAX_W - PAD * 2.0) * s, true), false),
        }
    }

    /// Lines that start with `#` are headings. A line that starts with `~` is dimmed.
    pub fn tooltip(&self, lines: &[String], scale: f32) -> Pixmap {
        let s = scale * self.zoom;
        let (w, h) = self.tooltip_size(lines);
        let mut pm = Pixmap::new((w as f32 * scale) as u32, (h as f32 * scale) as u32).expect("tooltip size");
        self.frame(&mut pm, s);
        let c = &self.colors;
        for (i, raw) in lines.iter().enumerate() {
            let (dim, text) = match raw.strip_prefix('~') {
                Some(t) => (true, t),
                None => (false, raw.as_str()),
            };
            let (line, head) = self.tip_line(text, s);
            let color = if head {
                c.text
            } else if dim {
                c.muted
            } else {
                c.subtle
            };
            let top = (PAD - 2.0 + i as f32 * LINE_H) * s;
            line.draw(&mut pm, PAD * s, (top + LINE_H * s * 0.68).round(), color);
        }
        pm
    }

    fn frame(&self, pm: &mut Pixmap, s: f32) {
        let c = &self.colors;
        let (w, h) = (pm.width() as f32, pm.height() as f32);
        if let Some(p) = rounded(0.5 * s, 0.5 * s, w - s, h - s, RADIUS * s) {
            fill(pm, &p, c.pill);
            stroke(pm, &p, 1.0 * s, c.divider);
        }
    }

    fn entry_label(&self, label: &str, s: f32) -> Line {
        Line::fit(&self.fonts, Face::Medium, PX * s, label, (MAX_W - 60.0) * s)
    }

    /// Logical size of a menu and its clickable rows. Measures here are unscaled until the end.
    pub fn menu_layout(&self, menu: &Menu) -> ((u32, u32), Vec<Row>) {
        let mut y = 6.0;
        let mut w: f32 = MIN_MENU_W;
        let mut rows = Vec::new();
        for e in &menu.entries {
            match e {
                MenuEntry::Item { id, label, enabled, depth, check } => {
                    let indent = *depth as f32 * 12.0 + if check.is_some() { 22.0 } else { 0.0 };
                    w = w.max(self.entry_label(label, 1.0).width + indent + 2.0 * PAD + 8.0);
                    rows.push(Row { y0: y, y1: y + ROW_H, id: *id, enabled: *enabled });
                    y += ROW_H;
                }
                MenuEntry::Heading { label, depth } => {
                    w = w.max(self.entry_label(label, 1.0).width + *depth as f32 * 12.0 + 2.0 * PAD + 8.0);
                    y += HEAD_H;
                }
                MenuEntry::Separator => y += SEP_H,
            }
        }
        let z = self.zoom;
        let rows = rows.into_iter().map(|r| Row { y0: r.y0 * z, y1: r.y1 * z, ..r }).collect();
        (((w.min(MAX_W) * z).ceil() as u32, ((y + 6.0) * z).ceil() as u32), rows)
    }

    pub fn menu(&self, menu: &Menu, hover: Option<i32>, scale: f32) -> Pixmap {
        let s = scale * self.zoom;
        let ((w, h), _) = self.menu_layout(menu);
        let mut pm = Pixmap::new((w as f32 * scale) as u32, (h as f32 * scale) as u32).expect("menu size");
        let w = w as f32 / self.zoom;
        self.frame(&mut pm, s);
        let c = &self.colors;
        let mut y = 6.0;
        for e in &menu.entries {
            match e {
                MenuEntry::Item { id, label, enabled, check, depth } => {
                    if hover == Some(*id)
                        && *enabled
                        && let Some(p) = rounded(5.0 * s, y * s, (w - 10.0) * s, ROW_H * s, 7.0 * s)
                    {
                        fill(&mut pm, &p, c.hover);
                    }
                    let mut x = PAD + *depth as f32 * 12.0;
                    let cy = (y + ROW_H / 2.0) * s;
                    if let Some(on) = check {
                        let box_s = 12.0 * s;
                        if let Some(p) = rounded(x * s, cy - box_s / 2.0, box_s, box_s, 3.5 * s) {
                            if *on {
                                fill(&mut pm, &p, c.iris);
                            } else {
                                stroke(&mut pm, &p, 1.2 * s, c.muted);
                            }
                        }
                        x += 22.0;
                    }
                    let line = self.entry_label(label, s);
                    let col = if *enabled { c.text } else { c.muted };
                    line.draw(&mut pm, x * s, (cy + line.ascent * 0.36).round(), col);
                    y += ROW_H;
                }
                MenuEntry::Heading { label, depth } => {
                    let line = Line::fit(&self.fonts, Face::Bold, 11.5 * s, label, (MAX_W - 40.0) * s);
                    let x = PAD + *depth as f32 * 12.0;
                    line.draw(&mut pm, x * s, ((y + HEAD_H * 0.7) * s).round(), c.muted);
                    y += HEAD_H;
                }
                MenuEntry::Separator => {
                    if let Some(p) = rounded(PAD * s, (y + SEP_H / 2.0) * s, (w - PAD * 2.0) * s, 1.0 * s, 0.5 * s) {
                        fill(&mut pm, &p, c.divider);
                    }
                    y += SEP_H;
                }
            }
        }
        pm
    }
}
