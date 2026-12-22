use eframe::egui::text::{LayoutJob, TextFormat, TextWrapping};
use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Id, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

use super::card;
use crate::app::{App, Drag};
use crate::hypr::model::{Monitor, hz_label};
use crate::layout::{self, R, Setup};
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, font};

/// Maps logical pixels into the card. Built from the draft, so it holds still while a screen drags.
struct View {
    origin: Pos2,
    zoom: f32,
}

impl View {
    fn fit(area: Rect, rects: &[R]) -> View {
        let min_x = rects.iter().map(|r| r.x).min().unwrap_or(0) as f32;
        let min_y = rects.iter().map(|r| r.y).min().unwrap_or(0) as f32;
        let max_x = rects.iter().map(R::right).max().unwrap_or(1) as f32;
        let max_y = rects.iter().map(R::bottom).max().unwrap_or(1) as f32;
        let (bw, bh) = ((max_x - min_x).max(1.0), (max_y - min_y).max(1.0));
        let zoom = (area.width() * 0.84 / bw).min(area.height() * 0.80 / bh);
        let center = vec2((min_x + max_x) / 2.0, (min_y + max_y) / 2.0) * zoom;
        View { origin: area.center() - center, zoom }
    }

    fn screen(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.origin + vec2(x, y) * self.zoom, vec2(w, h) * self.zoom)
    }

    fn logical(&self, p: Pos2) -> (f32, f32) {
        let v = (p - self.origin) / self.zoom;
        (v.x, v.y)
    }
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    card(ui, t, rect);
    let p = ui.painter_at(rect);
    let head_y = rect.min.y + 22.0;
    parts::text(&p, pos2(rect.min.x + 18.0, head_y), Align2::LEFT_CENTER, "Arrangement", W::SemiBold, 13.0, t.text);
    let hint = parts::text(&p, pos2(rect.max.x - 18.0, head_y), Align2::RIGHT_CENTER, "move", W::Medium, 11.0, t.muted);
    let kbd_w = parts::kbd_size(&p, "Ctrl ← →").x;
    let k = parts::kbd(&p, t, pos2(hint.min.x - 6.0 - kbd_w, head_y), "Ctrl ← →");
    parts::text(&p, pos2(k.min.x - 8.0, head_y), Align2::RIGHT_CENTER, "Drag a screen to place it, or", W::Medium, 11.0, t.muted);

    let mut area = Rect::from_min_max(pos2(rect.min.x + 16.0, rect.min.y + 44.0), pos2(rect.max.x - 16.0, rect.max.y - 14.0));
    let Some(snap) = &app.snap else {
        parts::text(&p, area.center(), Align2::CENTER_CENTER, &format!("Reading {}", crate::screens::current().name()), W::Medium, 13.0, t.muted);
        return;
    };
    if let Some(e) = &snap.error {
        parts::text(&p, area.center() - vec2(0.0, 12.0), Align2::CENTER_CENTER, &format!("Cannot reach {}", crate::screens::current().name()), W::SemiBold, 14.0, t.text);
        parts::text(&p, area.center() + vec2(0.0, 12.0), Align2::CENTER_CENTER, e, W::Medium, 12.0, t.muted);
        return;
    }
    let off: Vec<String> = app.draft.iter().filter(|(_, s)| !s.placed()).map(|(n, _)| n.clone()).collect();
    if !off.is_empty() {
        let strip = Rect::from_min_max(pos2(area.min.x, area.max.y - 30.0), area.max);
        area.max.y = strip.min.y - 8.0;
        off_strip(ui, t, app, strip, &off);
    }
    let placed: Vec<(String, Setup)> = app.draft.iter().filter(|(_, s)| s.placed()).cloned().collect();
    if placed.is_empty() {
        parts::text(&p, area.center(), Align2::CENTER_CENTER, "Every screen is off", W::Medium, 13.0, t.muted);
        return;
    }
    let rects: Vec<R> = placed.iter().map(|(_, s)| s.rect()).collect();
    let view = View::fit(area, &rects);
    let order = layout::row_order(&app.draft);
    let ctx = ui.ctx().clone();
    let base_id = Id::unique("canvas");

    // The selected and dragged screens draw last, so they sit on top.
    let mut draw: Vec<usize> = (0..placed.len()).collect();
    let rank = |n: &str| (app.drag.as_ref().is_some_and(|d| d.name == n) as u8) * 2 + (app.selected.as_deref() == Some(n)) as u8;
    draw.sort_by_key(|&i| rank(&placed[i].0));

    let mut drop: Option<(String, (i32, i32))> = None;
    let mut select: Option<String> = None;
    for i in draw {
        let (name, setup) = &placed[i];
        let r = setup.rect();
        let id = base_id.with(name);
        let hit = view.screen(r.x as f32, r.y as f32, r.w as f32, r.h as f32);
        let resp = ui.interact(hit, id, Sense::click_and_drag()).on_hover_cursor(CursorIcon::Grab);
        if resp.drag_started()
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let (lx, ly) = view.logical(pos);
            app.drag = Some(Drag { name: name.clone(), grab: (lx - r.x as f32, ly - r.y as f32), at: (r.x, r.y), snap: (r.x, r.y) });
            select = Some(name.clone());
        }
        let dragging = app.drag.as_ref().is_some_and(|d| &d.name == name);
        if dragging && resp.dragged() {
            ctx.set_cursor_icon(CursorIcon::Grabbing);
            if let (Some(pos), Some(d)) = (resp.interact_pointer_pos(), app.drag.as_mut()) {
                let (lx, ly) = view.logical(pos);
                let at = ((lx - d.grab.0).round() as i32, (ly - d.grab.1).round() as i32);
                let others: Vec<R> = placed.iter().filter(|(n, _)| n != name).map(|(_, s)| s.rect()).collect();
                d.at = at;
                d.snap = layout::snap(r.w, r.h, at, &others, (16.0 / view.zoom) as i32);
            }
        }
        if dragging && resp.drag_stopped() {
            if let Some(d) = app.drag.take() {
                drop = Some((name.clone(), d.snap));
            }
        } else if resp.clicked() {
            select = Some(name.clone());
        }

        // Positions glide in logical pixels, so resizing the window never animates.
        let dragged_at = app.drag.as_ref().filter(|d| &d.name == name).map(|d| d.at);
        let (tx, ty) = dragged_at.unwrap_or((r.x, r.y));
        let time = if dragged_at.is_some() { 0.0 } else { 0.18 };
        let x = ctx.animate_value_with_time(id.with("x"), tx as f32, time);
        let y = ctx.animate_value_with_time(id.with("y"), ty as f32, time);
        let w = ctx.animate_value_with_time(id.with("w"), r.w as f32, 0.18);
        let h = ctx.animate_value_with_time(id.with("h"), r.h as f32, 0.18);
        let (x, y) = if dragged_at.is_some() { (tx as f32, ty as f32) } else { (x, y) };

        if let Some(d) = app.drag.as_ref().filter(|d| &d.name == name) {
            let ghost = view.screen(d.snap.0 as f32, d.snap.1 as f32, r.w as f32, r.h as f32);
            ui.painter().rect(ghost, CornerRadius::same(8), Theme::tint(t.iris, 0.10), Stroke::new(1.5, t.iris), StrokeKind::Inside);
        }
        let Some(m) = app.monitor(name) else { continue };
        let screen = view.screen(x, y, w, h);
        let index = order.iter().position(|n| n == name).map_or(0, |i| i + 1);
        let mirrors: Vec<String> = app
            .draft
            .iter()
            .filter(|(_, s)| s.on && s.mirror.as_deref() == Some(name.as_str()))
            .filter_map(|(n, _)| app.monitor(n).map(Monitor::label))
            .collect();
        let look = Look {
            selected: app.selected.as_deref() == Some(name.as_str()),
            hover: resp.hovered(),
            dragging,
            changed: app.changed(name),
        };
        tile(&ui.painter_at(rect), t, screen, m, setup, index, &mirrors, look);
    }
    if let Some((name, (x, y))) = drop {
        app.change(&name, |s| {
            s.x = x;
            s.y = y;
        });
    }
    if let Some(n) = select {
        app.selected = Some(n);
    }
    if app.drag.is_some() {
        ctx.request_repaint();
    }
}

struct Look {
    selected: bool,
    hover: bool,
    dragging: bool,
    changed: bool,
}

#[allow(clippy::too_many_arguments)]
fn tile(p: &Painter, t: &Theme, r: Rect, m: &Monitor, s: &Setup, index: usize, mirrors: &[String], look: Look) {
    let fill = if look.selected { t.overlay.lerp_to_gamma(t.iris, 0.12) } else { t.overlay };
    let fill = if look.dragging { fill.gamma_multiply(0.92) } else { fill };
    let stroke = if look.selected || look.dragging {
        Stroke::new(2.0, t.iris)
    } else if look.hover {
        Stroke::new(1.0, t.hl_high)
    } else {
        Stroke::new(1.0, t.hl_med)
    };
    if look.dragging {
        p.add(t.shadow().as_shape(r, CornerRadius::same(8)));
    }
    p.rect(r, CornerRadius::same(8), fill, stroke, StrokeKind::Inside);
    let p = p.with_clip_rect(r.shrink(2.0));
    let inner = r.shrink2(vec2(12.0, 10.0));
    let num_size = (r.height() * 0.30).clamp(14.0, 44.0);
    let num_c = if look.selected { t.iris } else { t.hl_high };
    if r.height() > 46.0 && r.width() > 46.0 {
        parts::text(&p, r.center(), Align2::CENTER_CENTER, &index.to_string(), W::Bold, num_size, num_c);
    }
    if r.height() <= 80.0 || r.width() <= 90.0 {
        return;
    }
    let corner = pos2(inner.max.x - 2.0, inner.min.y + 8.0);
    let flag = match (look.changed, m.focused && !m.disabled) {
        (true, _) => Some(("Changed", t.gold)),
        (false, true) => Some(("Pointer", t.foam)),
        _ => None,
    };
    let mut name_w = inner.width();
    if let Some((word, c)) = flag.filter(|_| r.width() > 210.0) {
        name_w = badge(&p, t, corner, word, c).min.x - 14.0 - inner.min.x;
    } else if let Some((_, c)) = flag {
        p.circle_filled(corner - vec2(2.0, 0.0), 3.0, c);
        name_w -= 14.0;
    }
    let name = fit(&p, inner.left_top(), &m.label(), W::SemiBold, 12.5, t.text, name_w);
    fit(&p, pos2(inner.min.x, name.max.y + 3.0), &m.name, W::Mono, 11.0, t.muted, inner.width());
    let mode = format!("{}x{} @ {}", s.mode.w, s.mode.h, hz_label(s.mode.hz));
    let mut bottom = inner.max.y;
    if r.height() > 120.0 {
        if !mirrors.is_empty() {
            let msg = format!("Mirrored on {}", mirrors.join(", "));
            let rr = fit(&p, pos2(inner.min.x, bottom - 14.0), &msg, W::Medium, 11.0, t.subtle, inner.width());
            bottom = rr.min.y - 3.0;
        }
        fit(&p, pos2(inner.min.x, bottom - 14.0), &mode, W::Mono, 11.0, t.subtle, inner.width());
    }
    if let Some(ws) = &m.workspace
        && r.width() > 220.0
    {
        let label = format!("WS {ws}");
        let w = parts::text_size(&p, &label, W::MonoMedium, 11.0).x + 16.0;
        parts::tag(&p, t, pos2(inner.max.x - w, inner.max.y - 10.0), &label, t.foam, true);
    }
}

/// Text from its top left, cut with an ellipsis at `max_w`.
fn fit(p: &Painter, top_left: Pos2, s: &str, w: W, size: f32, c: Color32, max_w: f32) -> Rect {
    let mut job = LayoutJob::single_section(s.to_string(), TextFormat { font_id: font(w, size), color: c, ..Default::default() });
    job.wrap = TextWrapping::truncate_at_width(max_w.max(12.0));
    let g = p.layout_job(job);
    let r = Rect::from_min_size(top_left, g.size());
    p.galley(top_left, g, c);
    r
}

/// A dot and a word, right aligned at `right_center`.
fn badge(p: &Painter, t: &Theme, right_center: Pos2, s: &str, c: Color32) -> Rect {
    let r = parts::text(p, right_center, Align2::RIGHT_CENTER, s, W::Medium, 11.0, t.readable(c, t.overlay));
    let dot = pos2(r.min.x - 8.0, r.center().y);
    p.circle_filled(dot, 3.0, c);
    Rect::from_min_max(pos2(dot.x - 3.0, r.min.y), r.max)
}

/// Screens that are off or mirror another one, as chips under the layout. A click selects one.
fn off_strip(ui: &mut Ui, t: &Theme, app: &mut App, strip: Rect, names: &[String]) {
    let p = ui.painter_at(strip);
    let mut x = strip.min.x;
    if strip.width() >= 600.0 {
        let at = pos2(strip.min.x + 2.0, strip.center().y);
        x = parts::text(&p, at, Align2::LEFT_CENTER, "Not in the layout", W::Medium, 11.0, t.muted).max.x + 12.0;
    }
    for n in names {
        let Some(m) = app.monitor(n) else { continue };
        let s = app.setup(n).cloned();
        let mirror = s.as_ref().and_then(|s| s.mirror.clone()).filter(|_| s.as_ref().is_some_and(|s| s.on));
        let label = match &mirror {
            Some(target) => format!("{} mirrors {target}", m.label()),
            None => format!("{} is off", m.label()),
        };
        let ic = if mirror.is_some() { Icon::Mirror } else if m.internal() { Icon::Laptop } else { Icon::Monitor };
        let w = parts::text_size(&p, &label, W::Medium, 12.0).x + 40.0;
        let r = Rect::from_min_size(pos2(x, strip.center().y - 14.0), Vec2::new(w, 28.0));
        if r.max.x > strip.max.x {
            break;
        }
        let resp = ui.interact(r, Id::unique("off-chip").with(n), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let on = app.selected.as_deref() == Some(n.as_str());
        let fill = if on { Theme::tint(t.iris, 0.16) } else if resp.hovered() { t.hl_med } else { t.overlay };
        p.rect(r, CornerRadius::same(7), fill, Stroke::new(1.0, if on { t.iris } else { t.hl_med }), StrokeKind::Inside);
        parts::icon(&p, pos2(r.min.x + 16.0, r.center().y), ic, 13.0, if on { t.iris } else { t.subtle });
        parts::text(&p, pos2(r.min.x + 30.0, r.center().y), Align2::LEFT_CENTER, &label, W::Medium, 12.0, t.text);
        if resp.clicked() {
            app.selected = Some(n.clone());
        }
        x = r.max.x + 8.0;
    }
}
