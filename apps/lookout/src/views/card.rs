use std::collections::VecDeque;

use eframe::egui::{Align2, Color32, CornerRadius, Id, Mesh, Painter, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};

use crate::app::HISTORY;
use crate::sampler::Snapshot;
use crate::theme::parts;
use crate::theme::{Theme, W, layout};

pub const HEIGHT: f32 = 124.0;
pub const NARROW_HEIGHT: f32 = 92.0;
const PAD: f32 = 16.0;

pub struct Stat<'a> {
    pub head: &'a str,
    pub corner: String,
    pub value: String,
    pub value_color: Color32,
    pub sub: String,
    /// How full the resource is, from 0 to 1. The card fills to it.
    pub level: f32,
}

/// Name and a corner note on top, a big value with a note under it. The card fills from the left to the level.
pub fn stat(p: &Painter, t: &Theme, r: Rect, s: &Stat) {
    p.rect_filled(r, CornerRadius::same(RADIUS), t.surface);
    fill(p, r, s.level, s.value_color);
    head(p, t, r, s.head, &s.corner);
    let width = r.width() - 2.0 * PAD;
    let size = if parts::text_size(p, &s.value, W::MonoMedium, 22.0).x <= width + 8.0 { 22.0 } else { 17.0 };
    let v = parts::text(p, pos2(r.min.x + PAD, r.min.y + 52.0), Align2::LEFT_CENTER, &s.value, W::MonoMedium, size, s.value_color);
    let sub = layout::cut(p, &s.sub, W::Medium, 11.0, t.muted, width);
    p.galley(pos2(r.min.x + PAD, v.max.y + 9.0 - sub.size().y / 2.0), sub, t.muted);
}

/// CPU card: total usage on the left, one bar per core on the right, the history behind them.
/// Hovering a core bar shows its number and usage.
pub fn cpu(ui: &Ui, t: &Theme, r: Rect, s: &Snapshot, history: &VecDeque<f32>) {
    let p = ui.painter();
    p.rect_filled(r, CornerRadius::same(RADIUS), t.surface);
    area(p, r, history, 100.0, t.iris);
    let cores = s.cores.len();
    head(p, t, r, "CPU", &format!("{cores} cores · {:.2} GHz", s.freq_mhz as f32 / 1000.0));
    let value_c = t.load(s.cpu_total / 100.0);
    let v = parts::text(p, pos2(r.min.x + PAD, r.min.y + 52.0), Align2::LEFT_CENTER, &format!("{:.0}%", s.cpu_total), W::MonoMedium, 22.0, value_c);
    parts::text(p, pos2(r.min.x + PAD, v.max.y + 9.0), Align2::LEFT_CENTER, "all cores", W::Medium, 11.0, t.muted);

    let area = Rect::from_min_max(pos2(r.min.x + PAD + if r.width() < 300.0 { 70.0 } else { 110.0 }, r.min.y + 38.0), pos2(r.max.x - PAD, r.min.y + 82.0));
    // The thinnest bar is 2 px. The gaps shrink first, and the bars go when even that does not fit.
    let fits = |gap: &f32| (2.0 + gap) * cores as f32 - gap <= area.width();
    let gap = if cores > 32 { [2.0, 1.0] } else { [4.0, 1.0] }.into_iter().find(fits);
    if cores > 0
        && area.width() > 40.0
        && let Some(gap) = gap
    {
        let bar_w = ((area.width() - gap * (cores - 1) as f32) / cores as f32).clamp(2.0, 18.0);
        let total = bar_w * cores as f32 + gap * (cores - 1) as f32;
        let mut x = area.max.x - total;
        let radius = CornerRadius::same((bar_w / 2.0).min(3.0) as u8);
        for (i, usage) in s.cores.iter().enumerate() {
            let bar = Rect::from_min_size(pos2(x, area.min.y), vec2(bar_w, area.height()));
            p.rect_filled(bar, radius, t.hl_low.lerp_to_gamma(t.overlay, 0.6));
            let f = (usage / 100.0).clamp(0.0, 1.0);
            if f > 0.01 {
                let h = (bar.height() * f).max(bar_w.min(4.0));
                let fill = Rect::from_min_max(pos2(bar.min.x, bar.max.y - h), bar.max);
                p.rect_filled(fill, radius, t.load(f));
            }
            let hit = ui.interact(bar.expand2(vec2(gap / 2.0, 4.0)), Id::unique(("core", i)), Sense::hover());
            hit.on_hover_text(format!("CPU {i}: {usage:.0}%"));
            x += bar_w + gap;
        }
    }
}

const RADIUS: u8 = 10;

/// The last 3 minutes as a soft area behind the card text. The top of the card is `max`.
fn area(p: &Painter, r: Rect, series: &VecDeque<f32>, max: f32, color: Color32) {
    // The inset keeps the square fill inside the rounded corners.
    let inner = r.shrink(3.0);
    let n = series.len().min(HISTORY);
    if n < 2 {
        return;
    }
    // The newest value sits at the right edge, so the time scale stays fixed while the history fills up.
    let step = inner.width() / (HISTORY - 1) as f32;
    let x0 = inner.right() - step * (n - 1) as f32;
    let pts: Vec<_> = series
        .iter()
        .skip(series.len() - n)
        .enumerate()
        .map(|(i, v)| pos2(x0 + step * i as f32, inner.bottom() - (v / max).clamp(0.0, 1.0) * inner.height()))
        .collect();
    let mut mesh = Mesh::default();
    for pt in &pts {
        mesh.colored_vertex(*pt, Theme::tint(color, 0.24));
        mesh.colored_vertex(pos2(pt.x, inner.bottom()), Theme::tint(color, 0.03));
    }
    for i in 0..(pts.len() as u32 - 1) {
        let a = i * 2;
        mesh.add_triangle(a, a + 1, a + 2);
        mesh.add_triangle(a + 1, a + 3, a + 2);
    }
    p.add(Shape::mesh(mesh));
    p.add(Shape::line(pts, Stroke::new(1.0, Theme::tint(color, 0.3))));
}

/// The card fills from the left up to `frac`, like an htop meter.
fn fill(p: &Painter, r: Rect, frac: f32, color: Color32) {
    let w = r.width() * frac.clamp(0.0, 1.0);
    if w < 0.5 {
        return;
    }
    let right = if r.width() - w < RADIUS as f32 { RADIUS } else { 0 };
    let corners = CornerRadius { nw: RADIUS, sw: RADIUS, ne: right, se: right };
    p.rect_filled(Rect::from_min_max(r.min, pos2(r.min.x + w, r.max.y)), corners, Theme::tint(color, 0.2));
}

fn head(p: &Painter, t: &Theme, r: Rect, name: &str, corner: &str) {
    let top = r.min.y + 20.0;
    let n = parts::text(p, pos2(r.min.x + PAD, top), Align2::LEFT_CENTER, name, W::SemiBold, 13.0, t.text);
    if n.max.x + 12.0 + parts::text_size(p, corner, W::MonoMedium, 11.0).x <= r.max.x - PAD {
        parts::text(p, pos2(r.max.x - PAD, top), Align2::RIGHT_CENTER, corner, W::MonoMedium, 11.0, t.muted);
    }
}
