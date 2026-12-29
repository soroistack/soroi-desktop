//! The boxes over the text: the palette, the search windows, questions, documentation and completion.

use eframe::egui::text::{LayoutJob, TextFormat, TextWrapping};
use eframe::egui::{Align2, Color32, CornerRadius, FontId, Painter, Rect, pos2, vec2};
use soroi_desktop_theme::{Theme as UiTheme, W, font, layout};

use super::text::{self, Place, label, label_end};
use super::{App, Hit};
use crate::color::Theme;
use crate::command::CmdLine;
use crate::editor::Float;
use crate::grid::{Grid, Rect as Cells, text_width};
use crate::paint::{Line, put_line, severity};
use crate::palette::What;
use crate::ui::{Rich, wrap_rich};

const INPUT: f32 = 46.0;
const ROW: f32 = 30.0;

/// The colour of a box over the text.
pub fn fill(th: &UiTheme) -> Color32 {
    if th.dark { th.overlay } else { th.surface }
}

pub fn frame(p: &Painter, th: &UiTheme, r: Rect) {
    p.add(th.shadow().as_shape(r, 10.0));
    p.rect_filled(r, 10.0, fill(th));
}

/// A line of text with a cursor in it. A long one shows the part around the cursor. Without one all of it is selected.
pub fn field(p: &Painter, r: Rect, s: &str, at: Option<usize>, hint: &str, f: FontId, th: &UiTheme) {
    let p = p.with_clip_rect(r.intersect(p.clip_rect()));
    let y = r.center().y;
    let before = p.layout_no_wrap(s[..at.unwrap_or(s.len())].into(), f.clone(), th.text).size().x;
    let left = (before - r.width() + 8.0).max(0.0);
    if s.is_empty() {
        label(&p, pos2(r.min.x + 5.0, y), hint, f.clone(), th.muted);
    }
    let x = r.min.x + before - left;
    let (top, bottom) = (y - f.size * 0.7, y + f.size * 0.7);
    if at.is_none() {
        p.rect_filled(Rect::from_min_max(pos2(r.min.x - left, top), pos2(x, bottom)), 2.0, th.hl_high);
    }
    label(&p, pos2(r.min.x - left, y), s, f, th.text);
    if at.is_some() {
        p.rect_filled(Rect::from_min_max(pos2(x, top), pos2(x + 2.0, bottom)), 0.0, th.iris);
    }
}

/// Text whose marked characters have another colour. Bytes before `lead` are quiet.
fn marked(
    p: &Painter,
    s: &str,
    marks: &[u32],
    lead: usize,
    f: FontId,
    c: [Color32; 3],
    width: f32,
) -> std::sync::Arc<eframe::egui::Galley> {
    let mut job = LayoutJob { wrap: TextWrapping::truncate_at_width(width.max(10.0)), ..Default::default() };
    let colour = |(n, (i, _)): (usize, (usize, char))| {
        let hot = marks.binary_search(&(n as u32)).is_ok();
        if hot {
            c[2]
        } else if i < lead {
            c[1]
        } else {
            c[0]
        }
    };
    // Neighbours of one colour go in together, which is much less work to lay out.
    let mut from = 0;
    let colours: Vec<(usize, Color32)> = s.char_indices().enumerate().map(|x| (x.1.0, colour(x))).collect();
    for part in colours.chunk_by(|a, b| a.1 == b.1) {
        let to = from + part.len();
        let end = colours.get(to).map_or(s.len(), |x| x.0);
        job.append(&s[part[0].0..end], 0.0, TextFormat::simple(f.clone(), part[0].1));
        from = to;
    }
    p.layout_job(job)
}

fn mid(p: &Painter, x: f32, y: f32, g: std::sync::Arc<eframe::egui::Galley>) {
    p.galley(pos2(x, y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
}

impl App {
    fn centered(&self, want: f32, h: f32) -> Rect {
        let a = self.area;
        let w = want.min(a.width() - 32.0);
        Rect::from_min_size(pos2(a.center().x - w / 2.0, a.min.y + (a.height() * 0.12).min(110.0)), vec2(w, h))
    }

    pub fn command_box(&mut self, p: &Painter) {
        let Some(c) = self.ed.cmdline.take() else { return };
        match c.kind {
            '/' | '?' => {}
            ':' => self.palette(p, &c),
            _ => self.prompt_box(p, &c),
        }
        self.ed.cmdline = Some(c);
    }

    fn prompt_box(&self, p: &Painter, c: &CmdLine) {
        let th = &self.ed.theme.ui;
        let r = self.cursor.map_or_else(|| self.centered(560.0, 78.0), |at| self.near(at, 560.0, 78.0));
        frame(p, th, r);
        label(p, pos2(r.min.x + 16.0, r.min.y + 21.0), &c.label, font(W::Medium, 12.5), th.subtle);
        let own = Rect::from_min_max(pos2(r.min.x + 16.0, r.min.y + 34.0), pos2(r.max.x - 16.0, r.max.y - 8.0));
        field(p, own, &c.text, (!c.all).then_some(c.at), "", font(W::Regular, 15.0), th);
    }

    fn palette(&mut self, p: &Painter, c: &CmdLine) {
        let th = self.ed.theme.ui;
        // The text shows what a typed command would do, so the box stays small then.
        let most = if c.preview.is_some() { 1 } else { ((self.area.height() * 0.6 / ROW) as usize).clamp(1, 11) };
        let n = c.rows.len().min(most);
        let top = c.top.min(c.row).max((c.row + 1).saturating_sub(most));
        let r = self.centered(620.0, INPUT + n as f32 * ROW + if n > 0 { 8.0 } else { 0.0 });
        frame(p, &th, r);
        let y = r.min.y + INPUT / 2.0;
        let mut own = Rect::from_min_max(pos2(r.min.x + 16.0, r.min.y), pos2(r.max.x - 16.0, r.min.y + INPUT));
        let label_text = match (c.label.as_str(), c.lines.is_empty()) {
            ("", false) => "Selected lines",
            (l, _) => l,
        };
        if !label_text.is_empty() {
            own.max.x = label_end(p, pos2(own.max.x, y), label_text, font(W::Regular, 12.5), th.subtle) - 12.0;
        }
        field(p, own, &c.text, (!c.all).then_some(c.at), "What do you want to do?", font(W::Regular, 15.0), &th);
        for (k, row) in c.rows.iter().enumerate().skip(top).take(n) {
            let y0 = r.min.y + INPUT + 4.0 + (k - top) as f32 * ROW;
            let own = Rect::from_min_size(pos2(r.min.x + 5.0, y0), vec2(r.width() - 10.0, ROW));
            if k == c.row {
                p.rect_filled(own, 6.0, th.hl_med);
            }
            let y = own.center().y;
            let note = th.readable(if k == c.row { th.subtle } else { th.muted }, fill(&th));
            let f = if row.what == What::Typed { font(W::Regular, 12.5) } else { font(W::Mono, 12.0) };
            let end = label_end(p, pos2(own.max.x - 11.0, y), &row.note, f, note) - 14.0;
            let code = !matches!(row.what, What::Command(_));
            let f = if code { font(W::Mono, 13.0) } else { font(W::Regular, 14.0) };
            let ink = [th.text, th.text, th.readable(th.rose, fill(&th))];
            mid(p, own.min.x + 11.0, y, marked(p, &row.text, &row.marks, 0, f, ink, end - own.min.x - 11.0));
            self.hits.push((own, Hit::Row(k)));
        }
    }

    pub fn confirm_box(&mut self, p: &Painter) {
        let Some(c) = &self.ed.confirm else { return };
        let th = self.ed.theme.ui;
        let g = p.layout(c.text.clone(), font(W::Medium, 14.0), th.text, 460.0);
        let key = font(W::MonoMedium, 13.0);
        let does = font(W::Regular, 13.0);
        let answers: Vec<_> = c
            .answers
            .iter()
            .map(|(k, s)| {
                (
                    *k,
                    p.layout_no_wrap(k.to_string(), key.clone(), th.iris),
                    p.layout_no_wrap(s.to_string(), does.clone(), th.text),
                )
            })
            .collect();
        let wide: f32 = answers.iter().map(|a| a.1.size().x + a.2.size().x + 34.0).sum();
        let size = vec2(g.size().x.max(wide - 8.0) + 32.0, g.size().y + 62.0);
        let a = self.area;
        let r = Rect::from_min_size(pos2(a.center().x - size.x / 2.0, a.max.y - size.y - 16.0), size);
        frame(p, &th, r);
        let y = r.min.y + 12.0 + g.size().y + 23.0;
        p.galley(r.min + vec2(16.0, 12.0), g, th.text);
        let mut x = r.min.x + 16.0;
        for (k, key, does) in answers {
            let own = Rect::from_min_size(pos2(x, y - 14.0), vec2(key.size().x + does.size().x + 26.0, 28.0));
            p.rect_filled(own, 6.0, if self.pointer.is_some_and(|m| own.contains(m)) { th.hl_high } else { th.hl_med });
            let kw = key.size().x;
            mid(p, x + 9.0, y, key);
            mid(p, x + 17.0 + kw, y, does);
            self.hits.push((own, Hit::Answer(k)));
            x = own.max.x + 8.0;
        }
    }

    pub fn picker_box(&mut self, p: &Painter) {
        let Some(mut k) = self.ed.picker.take() else { return };
        let (t, th, a) = (self.ed.theme, self.ed.theme.ui, self.area);
        let wide = k.has_preview() && a.width() > 860.0;
        let r = if k.small {
            let n = k.items.len().clamp(1, ((a.height() * 0.6 / ROW) as usize).max(1));
            self.centered(620.0, INPUT + n as f32 * ROW + 8.0)
        } else {
            let size = vec2((a.width() * 0.86).min(if wide { 1500.0 } else { 760.0 }), a.height() * 0.84);
            Rect::from_center_size(a.center(), size)
        };
        frame(p, &th, r);
        let split = if wide { r.min.x + (r.width() * 0.44).round() } else { r.max.x };
        // The question.
        let y = r.min.y + INPUT / 2.0;
        let count = if k.loading { format!("{}…", k.hits.len()) } else { k.hits.len().to_string() };
        let end = label_end(p, pos2(split - 16.0, y), &count, font(W::Regular, 12.5), th.muted) - 12.0;
        let own = Rect::from_min_max(pos2(r.min.x + 16.0, r.min.y), pos2(end, r.min.y + INPUT));
        field(p, own, &k.query, (!k.all).then_some(k.at), &k.title, font(W::Regular, 15.0), &th);
        // The rows, best first.
        let list = Rect::from_min_max(pos2(r.min.x + 5.0, r.min.y + INPUT + 4.0), pos2(split - 5.0, r.max.y - 4.0));
        let most = ((list.height() / ROW + 0.01) as usize).max(1);
        k.sel = k.sel.min(k.hits.len().saturating_sub(1));
        k.top = k.top.min(k.sel).max((k.sel + 1).saturating_sub(most));
        let rows: Vec<u32> = k.hits.iter().skip(k.top).take(most).copied().collect();
        for (n, i) in rows.into_iter().enumerate() {
            let own = Rect::from_min_size(pos2(list.min.x, list.min.y + n as f32 * ROW), vec2(list.width(), ROW));
            let y = own.center().y;
            let marks = k.marks(i);
            if k.top + n == k.sel {
                p.rect_filled(own, 6.0, if k.normal { th.hl_high } else { th.hl_med });
            }
            if k.marked.contains(&i) {
                p.rect_filled(Rect::from_min_size(own.min + vec2(2.0, 8.0), vec2(3.0, ROW - 16.0)), 1.5, th.iris);
            }
            let it = &k.items[i as usize];
            let mut x = own.min.x + 11.0;
            if it.severity > 0 {
                p.circle_filled(pos2(x + 4.0, y), 3.5, severity(&t, it.severity).1);
                x += 16.0;
            }
            if let Some(path) = &it.path {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                let (icon, c) = crate::icons::file_icon(&name).unwrap_or(("\u{f15b}", t.muted));
                p.text(
                    pos2(x + 7.0, y),
                    Align2::CENTER_CENTER,
                    icon,
                    font(W::Mono, 14.0),
                    th.readable(c.into(), fill(&th)),
                );
                x += 22.0;
            }
            let mut end = own.max.x - 11.0;
            if !it.note.is_empty() {
                let g = layout::cut(p, &it.note, W::Regular, 12.5, th.muted, own.width() * 0.5);
                end -= g.size().x;
                mid(p, end, y, g);
                end -= 12.0;
            }
            // The folder of a file is quiet, and so is the place of a found line.
            let file = it.path.is_some() && it.lead == 0 && it.at.is_none();
            let lead = if file { it.text.rfind('/').map_or(0, |n| n + 1) } else { it.lead };
            let f = if it.lead > 0 { font(W::Mono, 12.5) } else { font(W::Regular, 14.0) };
            let ink = [th.text, th.subtle, th.readable(th.rose, fill(&th))];
            mid(p, x, y, marked(p, &it.text, &marks, lead, f, ink, end - x));
            self.hits.push((own, Hit::Row(k.top + n)));
        }
        if k.hits.is_empty() && !k.loading && !k.query.is_empty() {
            label(
                p,
                pos2(list.min.x + 11.0, list.min.y + ROW / 2.0),
                "Nothing found",
                font(W::Regular, 14.0),
                th.muted,
            );
        }
        if wide {
            let back = Rect::from_min_max(pos2(split, r.min.y), r.max);
            p.rect_filled(back, CornerRadius { nw: 0, sw: 0, ne: 10, se: 10 }, th.surface);
            let look = Rect::from_min_max(pos2(split + 14.0, r.min.y + 10.0), pos2(r.max.x - 1.0, r.max.y - 8.0));
            if let Some(v) = &mut k.preview {
                self.preview(p, look, v);
            }
        }
        self.ed.picker = Some(k);
    }

    /// The file of the chosen row.
    fn preview(&mut self, p: &Painter, r: Rect, v: &mut crate::picker::Preview) {
        let (th, c) = (self.ed.theme, self.look.cell);
        label(p, pos2(r.min.x, r.min.y + 12.0), &v.name(), font(W::Medium, 13.0), th.ui.subtle);
        let r = Rect::from_min_max(pos2(r.min.x, r.min.y + 28.0), r.max);
        let (w, h) = ((r.width() / c.x) as usize, (r.height() / c.y) as usize);
        let from = v.top.min(v.text.last());
        let lines = from..(from + h).min(v.text.len());
        if lines.is_empty() {
            return;
        }
        let syn = v.syntax.as_mut().map(|s| s.rows(&v.text, 0, lines.clone()));
        let mut g = Grid::new(w, h);
        for n in lines {
            let mut l = Line { text: v.text.line(n), base: self.ed.page(), tab: 4, ..Line::default() };
            if v.line == Some(n) {
                l.base = l.base.on(th.hl_med);
            }
            if let Some(row) = syn.as_ref().and_then(|s| s.get(n - from)) {
                l.spans = row.iter().filter_map(|(r, c)| Some((r.clone(), th.capture(c)?))).collect();
            }
            put_line(&mut g, Cells::new(0, n - from, w, 1), &l, &th);
        }
        let clip = p.with_clip_rect(r);
        text::paint(&clip, &mut self.look, &th, &g, &Place { at: r.min, rows: 0..h, right: r.max.x });
    }

    /// The place of a box at the cursor: below it when there is room, else above.
    fn near(&self, at: Rect, w: f32, h: f32) -> Rect {
        let a = self.area;
        let (below, above) = (a.max.y - at.max.y - 10.0, at.min.y - a.min.y - 10.0);
        let x = at.min.x.min(a.max.x - w - 8.0).max(a.min.x + 8.0);
        if h <= below || below >= above {
            Rect::from_min_size(pos2(x, at.max.y + 4.0), vec2(w, h.min(below)))
        } else {
            let h = h.min(above);
            Rect::from_min_size(pos2(x, at.min.y - 4.0 - h), vec2(w, h))
        }
    }

    /// Rows of text in a box.
    fn rich_box(&mut self, p: &Painter, r: Rect, title: &str, rows: &[Rich]) {
        let (th, c) = (self.ed.theme, self.look.cell);
        frame(p, &th.ui, r);
        let mut at = r.min + vec2(14.0, 9.0);
        if !title.is_empty() {
            label(p, at + vec2(0.0, 9.0), title, font(W::SemiBold, 13.0), th.ui.subtle);
            at.y += 24.0;
        }
        let (w, h) = (((r.max.x - 10.0 - at.x) / c.x) as usize, ((r.max.y - 7.0 - at.y) / c.y).round() as usize);
        let mut g = Grid::new(w, h.min(rows.len()));
        for (n, (s, spans)) in rows.iter().take(h).enumerate() {
            let l = Line { text: s, base: self.ed.page(), spans: spans.clone(), tab: 4, ..Line::default() };
            put_line(&mut g, Cells::new(0, n, w, 1), &l, &th);
        }
        let place = Place { at, rows: 0..g.h, right: r.max.x };
        text::paint(&p.with_clip_rect(r), &mut self.look, &th, &g, &place);
    }

    pub fn float(&mut self, p: &Painter) {
        let (Some(at), Some(f)) = (self.cursor, self.ed.float.take()) else { return };
        let c = self.look.cell;
        let max = (((self.area.width() - 60.0) / c.x) as usize).clamp(10, 84);
        let rows = if f.markdown {
            let text: Vec<&str> = f.lines.iter().map(|l| l.0.as_str()).collect();
            self.ed.markdown(&text.join("\n"), max)
        } else {
            let v: Vec<Rich> = f.lines.iter().map(|(s, st)| (s.clone(), vec![(0..s.len(), *st)])).collect();
            wrap_rich(&v, max)
        };
        let head = if f.title.is_empty() { 0.0 } else { 24.0 };
        let w = rows.iter().map(|r| text_width(&r.0)).max().unwrap_or(0).max(text_width(&f.title) + 2);
        let h = (rows.len() as f32 * c.y).min(self.area.height() * 0.6);
        let r = self.near(at, (w + 1) as f32 * c.x + 28.0, h + head + 18.0);
        let fits = ((r.height() - head - 16.0) / c.y).round() as usize;
        let top = f.top.min(rows.len().saturating_sub(fits));
        self.rich_box(p, r, &f.title, &rows[top..]);
        self.ed.float = Some(Float { top, ..f });
    }

    pub fn completion(&mut self, p: &Painter) {
        let (t, th, c) = (self.ed.theme, self.ed.theme.ui, self.look.cell);
        let Some(at) = self.cursor else { return };
        let Some(m) = self.ed.completion.as_mut().filter(|m| !m.shown.is_empty()) else { return };
        let most = 12;
        m.at = m.at.min(m.shown.len() - 1);
        m.top = m.top.min(m.at).max((m.at + 1).saturating_sub(most));
        let (sel, scroll) = (m.at, m.scroll);
        let back = crate::text::to_vis(self.ed.line(), self.ed.cur().col, self.ed.buf().width_of_tab());
        let Some(m) = &self.ed.completion else { return };
        let start = crate::text::to_vis(self.ed.line(), m.start.col, self.ed.buf().width_of_tab());
        let rows: Vec<(usize, &crate::complete::Item)> =
            m.shown.iter().enumerate().skip(m.top).take(most).map(|(i, n)| (i, &m.items[*n])).collect();
        let cells = |f: &dyn Fn(&crate::complete::Item) -> usize, most: usize| {
            rows.iter().map(|r| f(r.1)).max().unwrap_or(0).min(most) as f32 * c.x
        };
        let (lw, dw) = (cells(&|i| text_width(&i.label), 44).max(80.0), cells(&|i| text_width(&i.detail), 32));
        let kw = cells(&|i| i.kind.len(), 14) * 0.85;
        let step = c.y + 2.0;
        let from = at.translate(vec2(-(back.saturating_sub(start) as f32) * c.x - 13.0, 0.0));
        let wide = lw + kw + dw + 26.0 + if dw > 0.0 { 24.0 } else { 14.0 };
        let r = self.near(from, wide, rows.len() as f32 * step + 8.0);
        frame(p, &th, r);
        let clip = p.with_clip_rect(r);
        for (n, (i, it)) in rows.iter().enumerate() {
            let own =
                Rect::from_min_size(pos2(r.min.x + 4.0, r.min.y + 4.0 + n as f32 * step), vec2(r.width() - 8.0, step));
            if *i == sel {
                clip.rect_filled(own, 5.0, th.hl_med);
            }
            let (x, y) = (own.min.x + 9.0, own.center().y);
            let mono = font(W::Mono, self.look.size);
            mid(&clip, x, y, marked(p, &it.label, &[], 0, mono, [th.text; 3], lw + 4.0));
            let g = layout::cut(p, &it.detail, W::Mono, self.look.size - 1.5, th.muted, dw + 4.0);
            mid(&clip, x + lw + 12.0, y, g);
            let c = th.readable(kind_colour(&t, it.kind).into(), fill(&th));
            label_end(&clip, pos2(own.max.x - 9.0, y), it.kind, font(W::Regular, self.look.small() - 1.0), c);
        }
        let Some(docs) = m.items[m.shown[sel]].docs.clone().filter(|d| !d.trim().is_empty()) else { return };
        let (right, left) = (self.area.max.x - r.max.x - 14.0, r.min.x - self.area.min.x - 14.0);
        let room = right.max(left).min(560.0);
        if room < 220.0 {
            return;
        }
        let rows = self.ed.markdown(&docs, ((room - 28.0) / c.x) as usize - 1);
        let w = (rows.iter().map(|r| text_width(&r.0)).max().unwrap_or(0) + 1) as f32 * c.x + 28.0;
        let n = rows.len().min(16);
        let h = n as f32 * c.y + 18.0;
        let top = r.min.y.min(self.area.max.y - h - 8.0).max(self.area.min.y);
        let x = if right >= room { r.max.x + 6.0 } else { r.min.x - 6.0 - w };
        let first = scroll.min(rows.len() - n);
        if let Some(m) = &mut self.ed.completion {
            m.scroll = first;
        }
        self.rich_box(p, Rect::from_min_size(pos2(x, top), vec2(w, h)), "", &rows[first..]);
    }
}

fn kind_colour(th: &Theme, kind: &str) -> crate::color::Rgb {
    match kind {
        "Function" | "Method" | "Constructor" => th.rose,
        "Class" | "Interface" | "Struct" | "Enum" | "TypeParameter" | "Module" => th.foam,
        "Snippet" | "Text" | "Constant" | "EnumMember" => th.gold,
        "Keyword" => th.pine,
        _ => th.iris,
    }
}
