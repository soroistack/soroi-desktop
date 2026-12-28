use eframe::egui::{Align2, CornerRadius, Layout, Rect, ScrollArea, Ui, pos2, vec2};

use super::{at, kind_color};
use crate::app::{App, FileKey, Focus, can_split};
use crate::diff::{Diff, LineKind};
use crate::format::split_path;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font};

const HEAD_H: f32 = 44.0;
const LINE_H: f32 = 20.0;
const HUNK_H: f32 = 38.0;
const SIZE: f32 = 12.5;
/// Longer lines are cut. A minified file has lines of a million letters.
const MAX_LINE: usize = 1000;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let area = ui.max_rect();
    let Some(o) = &app.open else { return };
    let change = match &o.key {
        FileKey::Work { path, .. } => app.repo.as_ref().and_then(|r| r.state.changes.iter().find(|c| c.path == *path)),
        FileKey::Commit(_) => None,
    };
    let (kind, staged) = match &o.key {
        FileKey::Commit(f) => (Some(f.kind), None),
        FileKey::Work { staged, .. } => {
            (change.and_then(|c| if *staged { c.staged } else { c.unstaged }), Some(*staged))
        }
    };
    let head = Rect::from_min_size(area.min, vec2(area.width(), HEAD_H));
    let p = ui.painter().clone();
    let y = head.center().y;
    let mut x = head.min.x + 20.0;
    if let Some(k) = kind {
        let (c, letter) = kind_color(t, k);
        let c = t.readable(c, t.base);
        x = parts::text(&p, pos2(x, y), Align2::LEFT_CENTER, letter, W::MonoMedium, 13.0, c).max.x + 10.0;
    }
    let path = o.key.path().to_string();
    let (name, dir) = split_path(&path);
    let nr = parts::cut(&p, pos2(x, y), name, W::SemiBold, 14.0, t.text, head.max.x - 180.0 - x);
    if head.max.x - 190.0 - nr.max.x > 40.0 {
        let room = head.max.x - 190.0 - nr.max.x;
        parts::cut(&p, pos2(nr.max.x + 9.0, y), dir, W::Medium, 12.5, t.muted, room);
    }
    let (mut close, mut toggle, mut hunk) = (false, false, None);
    let buttons = Rect::from_min_max(pos2(head.max.x - 180.0, head.min.y), pos2(head.max.x - 14.0, head.max.y));
    at(ui, buttons, "diff-head", |ui| {
        ui.with_layout(Layout::right_to_left(eframe::egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            close = parts::icon_button(ui, t, Icon::X, 28.0).on_hover_text("Back to the graph (Esc)").clicked();
            if let Some(s) = staged {
                let (label, ic) = if s { ("Unstage file", Icon::Minus) } else { ("Stage file", Icon::Plus) };
                toggle = parts::button(ui, t, label, Btn::Secondary, Some(ic), None).clicked();
            }
        });
    });
    let body = Rect::from_min_max(pos2(area.min.x, head.max.y), area.max);
    match &o.diff {
        None => {}
        Some(Err(e)) => note(ui, t, body, e),
        Some(Ok(d)) => {
            if let Some(n) = &d.note {
                note(ui, t, body, n);
            } else {
                let split = staged.filter(|s| can_split(d, change, *s));
                let cur = (app.focus == Focus::Files && d.hunks.len() > 1).then_some(o.hunk);
                let look = Look { split, cur, reveal: o.reveal.then_some(o.hunk), page: o.page };
                at(ui, body, ("diff", &path, staged), |ui| hunk = lines(ui, t, d, &look));
            }
        }
    }
    if let Some(o) = &mut app.open {
        o.reveal = false;
        o.page = 0.0;
    }
    if close {
        app.open = None;
        app.focus = Focus::Graph;
    } else if toggle {
        app.toggle_file(&path, staged == Some(true));
    } else if let Some(i) = hunk {
        app.toggle_hunk(i);
    }
}

fn note(ui: &Ui, t: &Theme, body: Rect, s: &str) {
    let p = ui.painter();
    let g = parts::wrapped(p, s, W::Medium, 13.0, t.muted, body.width() - 80.0, 8);
    p.galley(body.center() - g.size() / 2.0 - vec2(0.0, 30.0), g, t.muted);
}

struct Look {
    /// Hunks can be staged one by one: false stages, true unstages.
    split: Option<bool>,
    /// The hunk the keys act on.
    cur: Option<usize>,
    reveal: Option<usize>,
    page: f32,
}

/// The patch. Returns the hunk whose button was clicked.
fn lines(ui: &mut Ui, t: &Theme, d: &Diff, look: &Look) -> Option<usize> {
    let mut clicked = None;
    let char_w = ui.fonts_mut(|f| f.glyph_width(&font(W::Mono, SIZE), '0'));
    let digits = d.lines.iter().map(|l| l.old.max(l.new)).max().unwrap_or(0).to_string().len().max(2) as f32;
    let gutter = digits * char_w * 2.0 + 34.0;
    let longest = d.lines.iter().map(|l| l.text.len().min(MAX_LINE)).max().unwrap_or(0) as f32;
    // Every hunk before a line makes the rows after it start lower.
    let hunks_before = |i: usize| d.hunks.partition_point(|h| h.line < i);
    let top_of = |i: usize| i as f32 * LINE_H + hunks_before(i) as f32 * (HUNK_H - LINE_H);
    let n = d.lines.len();
    let view_w = ui.max_rect().width();
    let foot = if d.cut { 44.0 } else { 14.0 };
    ScrollArea::both().auto_shrink([false, false]).show_viewport(ui, |ui, view| {
        ui.set_width((gutter + longest * char_w + 40.0).max(view_w));
        ui.set_height(top_of(n) + foot);
        let origin = ui.max_rect().min;
        let clip = ui.clip_rect();
        if let Some(h) = look.reveal.and_then(|i| d.hunks.get(i)) {
            let y = origin.y + top_of(h.line);
            let r = Rect::from_min_size(pos2(clip.min.x, y), vec2(1.0, clip.height() - 40.0));
            ui.scroll_to_rect(r, Some(eframe::egui::Align::Min));
        }
        if look.page != 0.0 {
            ui.scroll_with_delta(vec2(0.0, -look.page * clip.height()));
        }
        // The first row that reaches into view.
        let (mut lo, mut hi) = (0, n);
        while lo < hi {
            let mid = (lo + hi) / 2;
            if top_of(mid + 1) <= view.min.y { lo = mid + 1 } else { hi = mid }
        }
        let p = ui.painter().clone();
        let mut numbers = Vec::new();
        for (i, l) in d.lines.iter().enumerate().skip(lo) {
            let y = origin.y + top_of(i);
            if y > clip.max.y {
                break;
            }
            if let LineKind::Hunk(h) = l.kind {
                let r = Rect::from_min_max(pos2(clip.min.x, y + 6.0), pos2(clip.max.x, y + HUNK_H - 4.0));
                let on = look.cur == Some(h);
                let fill = if on { t.base.lerp_to_gamma(t.iris, 0.16) } else { t.surface };
                p.rect_filled(r, CornerRadius::ZERO, fill);
                let place = format!("Line {}", l.new.max(1));
                let left = pos2(clip.min.x + 20.0, r.center().y);
                let c = if on { t.text } else { t.subtle };
                let pr = parts::text(&p, left, Align2::LEFT_CENTER, &place, W::SemiBold, 12.0, c);
                let room = clip.max.x - pr.max.x - 150.0;
                parts::cut(&p, pos2(pr.max.x + 12.0, left.y), &l.text, W::Mono, 12.0, t.muted, room);
                if let Some(undo) = look.split {
                    let label = if undo { "Unstage hunk" } else { "Stage hunk" };
                    let w = parts::text_size(&p, label, W::SemiBold, 12.0).x + 24.0;
                    let b = Rect::from_min_size(pos2(clip.max.x - w - 14.0, r.min.y), vec2(w, r.height()));
                    let resp = ui.interact(b, ui.scope_id().with(("hunk", h)), eframe::egui::Sense::click());
                    super::row_fill(ui, t, b.shrink2(vec2(0.0, 2.0)), &resp, false);
                    let c = t.readable(t.iris, t.surface);
                    parts::text(&p, b.center(), Align2::CENTER_CENTER, label, W::SemiBold, 12.0, c);
                    if resp.on_hover_cursor(eframe::egui::CursorIcon::PointingHand).clicked() {
                        clicked = Some(h);
                    }
                }
                continue;
            }
            let row = Rect::from_min_max(pos2(clip.min.x, y), pos2(clip.max.x, y + LINE_H));
            let (tint, sign) = match l.kind {
                LineKind::Added => (Some(t.foam), "+"),
                LineKind::Removed => (Some(t.love), "-"),
                _ => (None, ""),
            };
            let fill = tint.map_or(t.base, |c| t.base.lerp_to_gamma(c, 0.13));
            if tint.is_some() {
                p.rect_filled(row, CornerRadius::ZERO, fill);
            }
            let cy = row.center().y;
            let c = if l.kind == LineKind::Note { t.muted } else { t.text };
            let end = l.text.char_indices().nth(MAX_LINE).map_or(l.text.len(), |x| x.0);
            let at = pos2(origin.x + gutter, cy);
            parts::text(&p, at, Align2::LEFT_CENTER, &l.text[..end], W::Mono, SIZE, c);
            numbers.push((cy, fill, l, tint, sign));
        }
        // The numbers stay in place when the text scrolls sideways, so they go on top of it.
        for (cy, fill, l, tint, sign) in numbers {
            let x = clip.min.x;
            let bg = Rect::from_min_max(pos2(x, cy - LINE_H / 2.0), pos2(x + gutter - 4.0, cy + LINE_H / 2.0));
            p.rect_filled(bg, CornerRadius::ZERO, fill);
            for (v, right) in [(l.old, 10.0 + digits * char_w), (l.new, 18.0 + digits * char_w * 2.0)] {
                if v > 0 {
                    let at = pos2(x + right, cy);
                    parts::text(&p, at, Align2::RIGHT_CENTER, &v.to_string(), W::Mono, 11.5, t.muted);
                }
            }
            if let Some(c) = tint {
                let at = pos2(x + gutter - 9.0, cy);
                parts::text(&p, at, Align2::CENTER_CENTER, sign, W::MonoMedium, SIZE, t.readable(c, fill));
            }
        }
        if d.cut {
            let at = pos2(clip.min.x + 20.0, origin.y + top_of(n) + 22.0);
            let line = "The file is too large to show whole. This is the first part.";
            parts::text(&p, at, Align2::LEFT_CENTER, line, W::Medium, 12.5, t.gold);
        }
    });
    clicked
}
