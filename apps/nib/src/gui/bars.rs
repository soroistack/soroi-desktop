//! What stands around the text: tabs, the status bar, notes, the next keys and the start page.

use eframe::egui::{Align2, Color32, Painter, Rect, pos2, vec2};
use soroi_desktop_theme::{W, font, layout};

use super::text::{label, label_end};
use super::{App, Hit};
use crate::buffer::Role;
use crate::editor::{Level, Mode};
use crate::grid::text_width;
use crate::key::pretty;
use crate::paint::severity;
use crate::text::to_vis;

pub const TABS: f32 = 34.0;
pub const STATUS: f32 = 28.0;

impl App {
    pub fn tabs(&mut self, p: &Painter, r: Rect) {
        let th = self.ed.theme.ui;
        p.rect_filled(r, 0.0, th.surface);
        let mut x = r.min.x + 6.0;
        for (i, t) in self.ed.tabs.iter().enumerate() {
            let b = &self.ed.bufs[&self.ed.wins[&t.focus].buf];
            let name = if b.is_blank() { "Start".into() } else { b.name() };
            let on = i == self.ed.tab;
            let f = font(if on { W::Medium } else { W::Regular }, 13.0);
            let g = p.layout_no_wrap(name, f, if on { th.text } else { th.subtle });
            let own = Rect::from_min_size(pos2(x, r.min.y + 4.0), vec2(g.size().x + 24.0, r.height() - 8.0));
            if on {
                p.rect_filled(own, 6.0, th.hl_med);
            }
            p.galley(own.center() - g.size() / 2.0, g, th.text);
            self.hits.push((own, Hit::Tab(i)));
            x = own.max.x + 4.0;
        }
    }

    pub fn status(&mut self, p: &Painter, r: Rect) {
        let t = self.ed.theme;
        let (th, y) = (t.ui, r.center().y);
        p.rect_filled(r, 0.0, th.surface);
        let small = font(W::Regular, 13.0);
        let mono = font(W::Mono, 12.5);
        let ink = |c: crate::color::Rgb| th.readable(c.into(), th.surface);
        let mut end = r.max.x - 12.0;

        // The right side, from the edge inwards.
        let c = self.ed.cur();
        let count = self.ed.search_count();
        let b = self.ed.buf();
        let vis = to_vis(self.ed.line(), c.col, b.width_of_tab()) + 1;
        let fresh = self.ed.is_fresh();
        if !fresh && self.ed.mode != Mode::Terminal {
            let place = format!("{}:{vis}", c.line + 1);
            label_end(p, pos2(end, y), &place, mono.clone(), th.subtle);
            end -= 54.0f32.max(p.layout_no_wrap(place, mono.clone(), th.subtle).size().x + 14.0);
        }
        if let Some(repo) = self.ed.repo.as_ref().filter(|_| r.width() > 640.0) {
            let head = layout::cut(p, &repo.head, W::Regular, 13.0, th.subtle, 220.0);
            end -= head.size().x;
            p.galley(pos2(end, y - head.size().y / 2.0), head, th.subtle);
            end = label_end(p, pos2(end - 4.0, y), "\u{e725}", font(W::Mono, 13.0), th.muted) - 14.0;
        }
        let (mut add, mut del) = (0, 0);
        for h in &b.hunks {
            (add, del) = (add + h.new.len(), del + h.old.len());
        }
        let mut sev = [0; 5];
        b.diagnostics().for_each(|d| sev[(d.severity as usize).min(4)] += 1);
        let mut parts: Vec<(String, Color32)> = Vec::new();
        for (n, sign, c) in [(del, '-', t.love), (add, '+', t.foam)] {
            if n > 0 {
                parts.push((format!("{sign}{n}"), ink(c)));
            }
        }
        for s in (1..5).rev().filter(|s| sev[*s] > 0) {
            parts.push((format!("● {}", sev[s]), ink(severity(&t, s as u8).1)));
        }
        if let Some(s) = count {
            parts.push((s, ink(t.gold)));
        }
        if let Some((c, _)) = &self.ed.recording {
            parts.push((format!("records @{c}"), ink(t.love)));
        }
        if let Some(s) = self.ed.lsp.progress.values().next().filter(|_| r.width() > 900.0) {
            parts.push((crate::grid::fit(s, 48), th.muted));
        }
        if !self.ed.pending.is_empty() {
            parts.push((pretty(&self.ed.pending), th.text));
        }
        for (s, c) in parts {
            end = label_end(p, pos2(end, y), &s, small.clone(), c) - 12.0;
        }

        // The left side.
        let mut x = r.min.x + 12.0;
        let go = match (self.ed.diff().is_some(), self.ed.changed) {
            (true, _) => "Back to files".into(),
            (_, n) if n == 0 || fresh || r.width() < 640.0 => String::new(),
            (_, 1) => "Review 1 file".into(),
            (_, n) => format!("Review {n} files"),
        };
        if !go.is_empty() {
            let g = p.layout_no_wrap(go, font(W::Medium, 13.0), th.text);
            let keys = p.layout_no_wrap(pretty(&crate::key::parse_keys("<leader>gv")), mono.clone(), th.subtle);
            let own = Rect::from_min_size(
                pos2(r.min.x + 4.0, r.min.y + 3.0),
                vec2(g.size().x + keys.size().x + 26.0, r.height() - 6.0),
            );
            let over = self.pointer.is_some_and(|m| own.contains(m));
            p.rect_filled(own, 6.0, if over { th.hl_high } else { th.hl_med });
            let at = own.min.x + 9.0;
            let wide = g.size().x;
            p.galley(pos2(at, y - g.size().y / 2.0), g, th.text);
            p.galley(pos2(at + wide + 8.0, y - keys.size().y / 2.0), keys, th.subtle);
            if self.ed.picker.is_none() && self.ed.cmdline.is_none() && self.ed.confirm.is_none() {
                self.hits.push((own, Hit::Review));
            }
            x = own.max.x + 12.0;
        }
        let (mode, col) = self.ed.mode_name();
        let x = label(p, pos2(x, y), mode, font(W::SemiBold, 13.0), ink(col)) + 14.0;
        let room = (end - x).max(10.0);
        if let Some(c) = self.ed.cmdline.as_ref().filter(|c| matches!(c.kind, '/' | '?')) {
            let sign = if c.kind == '/' { "Find" } else { "Find back" };
            let x = label(p, pos2(x, y), sign, small.clone(), th.muted) + 8.0;
            let own = Rect::from_min_max(pos2(x, r.min.y), pos2(end, r.max.y));
            return super::boxes::field(p, own, &c.text, (!c.all).then_some(c.at), "", font(W::Mono, 13.0), &th);
        }
        if let Some((s, level)) = &self.ed.message {
            let c = match level {
                Level::Info => th.text,
                Level::Warn => ink(t.gold),
                Level::Error => ink(t.love),
            };
            let one = layout::cut(p, s.lines().next().unwrap_or(""), W::Medium, 13.0, c, room);
            if s.lines().count() < 2 && !one.elided {
                p.galley(pos2(x, y - one.size().y / 2.0), one, c);
                return;
            }
            self.long_message(p, r, s, c);
        }
        if fresh {
            return;
        }
        let name = match self.ed.reviewed_file().filter(|_| self.ed.diff().is_some()) {
            Some((_, path, _)) => path.display().to_string(),
            None => b.path.as_deref().map_or_else(|| b.name(), |p| self.ed.short_path(p)),
        };
        let split = name.rsplit_once('/').filter(|_| b.role != Role::Terminal);
        let (dir, file) = split.unwrap_or(("", name.as_str()));
        let file = layout::cut(p, file, W::Medium, 13.0, th.text, room);
        let wide = file.size().x;
        p.galley(pos2(x, y - file.size().y / 2.0), file, th.text);
        let mut x = x + wide + 8.0;
        if b.modified() {
            p.circle_filled(pos2(x + 1.0, y), 3.0, ink(t.gold));
            x += 12.0;
        }
        if !dir.is_empty() && end - x > 40.0 {
            let g = layout::cut(p, dir, W::Regular, 13.0, th.muted, end - x);
            p.galley(pos2(x, y - g.size().y / 2.0), g, th.muted);
        }
    }

    /// A message that needs more room than the bar has. It stays until the next key.
    fn long_message(&self, p: &Painter, bar: Rect, s: &str, c: Color32) {
        let th = &self.ed.theme.ui;
        let g = p.layout(s.to_string(), font(W::Mono, self.look.size - 1.0), c, bar.width() - 48.0);
        let h = g.size().y.min(bar.min.y * 0.5) + 20.0;
        let r =
            Rect::from_min_max(pos2(bar.min.x + 12.0, bar.min.y - h - 8.0), pos2(bar.max.x - 12.0, bar.min.y - 8.0));
        super::boxes::frame(p, th, r);
        p.with_clip_rect(r.shrink(6.0)).galley(r.min + vec2(12.0, 10.0), g, c);
    }

    /// Short notes above the bar, at the right.
    pub fn notes(&self, p: &Painter) {
        let th = &self.ed.theme.ui;
        let mut y = self.area.max.y - 12.0;
        for (s, _) in self.ed.notes.iter().rev().take(5) {
            let g = p.layout(s.clone(), font(W::Regular, 13.0), th.text, 380.0);
            let size = g.size() + vec2(24.0, 14.0);
            let r = Rect::from_min_size(pos2(self.area.max.x - 12.0 - size.x, y - size.y), size);
            super::boxes::frame(p, th, r);
            p.galley(r.min + vec2(12.0, 7.0), g, th.text);
            y = r.min.y - 6.0;
        }
    }

    /// The keys that can come next.
    pub fn key_help(&self, p: &Painter) {
        let late = self.ed.pending_since.elapsed().as_millis() as u64 >= crate::ui::KEY_HELP_MS;
        if self.ed.pending.is_empty() || !late {
            return;
        }
        let rows = self.ed.next_keys();
        if rows.is_empty() {
            return;
        }
        let (th, a) = (&self.ed.theme.ui, self.area);
        let (key, text) = (font(W::MonoMedium, 13.0), font(W::Regular, 13.0));
        let shown = |k: &str| pretty(&crate::key::parse_keys(k));
        let keys: Vec<String> = rows.iter().map(|r| shown(&r.0)).collect();
        let kw = keys.iter().map(|k| text_width(k)).max().unwrap_or(1) as f32 * 8.0;
        let dw = rows.iter().map(|r| text_width(&r.1)).max().unwrap_or(1).clamp(12, 36) as f32 * 7.0;
        let (each, step) = (kw + dw + 32.0, 24.0);
        let wide = a.width() - 24.0;
        let columns = (((wide - 24.0) / each) as usize).max(1);
        let most = ((a.height() * 0.6) / step) as usize;
        let high = rows.len().div_ceil(columns).min(most.max(1));
        let used = rows.len().div_ceil(high).min(columns) as f32 * each + 24.0;
        let size = vec2(used.min(wide), high as f32 * step + 20.0);
        let r = Rect::from_min_size(pos2(a.center().x - size.x / 2.0, a.max.y - size.y - 12.0), size);
        super::boxes::frame(p, th, r);
        for (i, ((_, does, more), k)) in rows.iter().zip(&keys).enumerate().take(high * columns) {
            let x = r.min.x + 16.0 + (i / high) as f32 * each;
            let y = r.min.y + 10.0 + ((i % high) as f32 + 0.5) * step;
            p.text(pos2(x + kw, y), Align2::RIGHT_CENTER, k, key.clone(), th.readable(th.iris, super::boxes::fill(th)));
            let c = if *more { th.subtle } else { th.text };
            let does = if *more { format!("{does}…") } else { does.clone() };
            let g = layout::cut(p, &does, W::Regular, text.size, c, dw + 8.0);
            p.galley(pos2(x + kw + 12.0, y - g.size().y / 2.0), g, c);
        }
    }

    /// What to do first, when no file is open.
    pub fn start_page(&mut self, p: &Painter) {
        let (th, a) = (self.ed.theme.ui, self.area);
        let mut rows: Vec<(String, &'static str)> = vec![
            ("Open file".into(), "<leader>sf"),
            ("Recent files".into(), "<leader>s."),
            ("Search text".into(), "<leader>sg"),
            ("File tree".into(), "\\"),
            ("Another project".into(), "<leader>sp"),
            ("All commands".into(), ":"),
        ];
        let project = self.ed.has_project();
        if !project {
            rows = vec![
                ("Open project".into(), "<leader>sp"),
                ("Recent files".into(), "<leader>s."),
                ("All commands".into(), ":"),
            ];
        }
        match self.ed.changed {
            0 => {}
            1 => rows.insert(0, ("Review 1 changed file".into(), "<leader>gv")),
            n => rows.insert(0, (format!("Review {n} changed files"), "<leader>gv")),
        }
        let (w, step) = (360.0f32.min(a.width() - 40.0), 34.0);
        let top = (a.center().y - (rows.len() as f32 * step + 70.0) / 2.0).max(a.min.y + 20.0);
        let x = a.center().x - w / 2.0;
        let folder = self.ed.cwd.file_name().unwrap_or_default().to_string_lossy();
        let name = if project { folder.into_owned() } else { "Nib".into() };
        let g = layout::cut(p, &name, W::Bold, 24.0, th.text, w);
        p.galley(pos2(x, top), g, th.text);
        let sub = match &self.ed.repo {
            Some(r) => r.head.clone(),
            None if !project => "No project is open".into(),
            None => crate::settings::tilde(&self.ed.cwd),
        };
        let g = layout::cut(p, &sub, W::Regular, 13.0, th.subtle, w);
        p.galley(pos2(x, top + 33.0), g, th.subtle);
        for (i, (does, keys)) in rows.into_iter().enumerate() {
            let r = Rect::from_min_size(pos2(x - 12.0, top + 70.0 + i as f32 * step), vec2(w + 24.0, step));
            if self.pointer.is_some_and(|m| r.contains(m)) {
                p.rect_filled(r, 7.0, th.hl_low);
            }
            let main = i == 0 && self.ed.changed > 0;
            let (c, f) = if main { (th.text, W::SemiBold) } else { (th.text, W::Regular) };
            label(p, pos2(x, r.center().y), &does, font(f, 14.0), c);
            let shown = pretty(&crate::key::parse_keys(keys));
            label_end(p, pos2(x + w, r.center().y), &shown, font(W::Mono, 12.5), th.muted);
            self.hits.push((r, Hit::Keys(keys)));
        }
    }
}
