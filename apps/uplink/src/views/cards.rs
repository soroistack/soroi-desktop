use std::collections::VecDeque;

use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Id, Mesh, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, pos2,
    text::{LayoutJob, TextFormat, TextWrapping},
    vec2,
};

use crate::app::{App, HISTORY};
use crate::format;
use crate::model::{Connectivity, Snapshot};
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, font};

const HEIGHT: f32 = 116.0;
/// Cards narrower than this cut their numbers, so they go in two rows.
const TWO_ROWS: f32 = 720.0;
const PAD: f32 = 16.0;
const RADIUS: u8 = 10;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let w = ui.available_width();
    let gap = 12.0;
    let rects: Vec<Rect> = if w < TWO_ROWS {
        let size = vec2((w - gap) / 2.0, 92.0);
        // A low window keeps its height for the list: the traffic cards go.
        let order: &[(f32, f32)] = if ui.available_height() < 560.0 { &[(0.0, 0.0), (1.0, 0.0)] } else { &[(0.0, 0.0), (0.0, 1.0), (1.0, 1.0), (1.0, 0.0)] };
        let rows = if order.len() == 2 { 1.0 } else { 2.0 };
        let (all, _) = ui.allocate_exact_size(vec2(w, rows * size.y + (rows - 1.0) * gap), Sense::hover());
        order.iter().map(|(x, y)| Rect::from_min_size(all.min + vec2(x * (size.x + gap), y * (size.y + gap)), size)).collect()
    } else {
        let weights = [1.0, 1.25, 1.25, 1.15];
        let unit = (w - gap * 3.0) / weights.iter().sum::<f32>();
        let (row, _) = ui.allocate_exact_size(vec2(w, HEIGHT), Sense::hover());
        let mut x = row.min.x;
        weights
            .iter()
            .map(|k| {
                let r = Rect::from_min_size(pos2(x, row.min.y), vec2(unit * k, HEIGHT));
                x += unit * k + gap;
                r
            })
            .collect()
    };
    let Some(s) = &app.snap else {
        for r in rects {
            ui.painter().rect_filled(r, CornerRadius::same(RADIUS), t.surface);
        }
        return;
    };
    let p = ui.painter().clone();
    internet(&p, t, rects[0], s);
    let peak = |q: &VecDeque<f32>| q.iter().copied().fold(0.0f32, f32::max) as f64;
    if let [_, down, up, _] = rects[..] {
        traffic(&p, t, down, "Download", Icon::Down, s.rx_rate, s.rx_total, peak(&app.hist.rx), &app.hist.rx, t.foam);
        traffic(&p, t, up, "Upload", Icon::Up, s.tx_rate, s.tx_total, peak(&app.hist.tx), &app.hist.tx, t.iris);
    }
    if let Some(ip) = address(ui, &p, t, rects[rects.len() - 1], s) {
        app.copied(ui.ctx(), &ip);
    }
}

fn internet(p: &Painter, t: &Theme, r: Rect, s: &Snapshot) {
    p.rect_filled(r, CornerRadius::same(RADIUS), t.surface);
    let primary = s.primary();
    let (value, color) = if s.error.is_some() {
        ("No manager", t.love)
    } else if !s.general.networking {
        ("Off", t.muted)
    } else {
        match s.general.connectivity {
            Connectivity::Full => ("Online", t.foam),
            Connectivity::Limited => ("Limited", t.gold),
            Connectivity::Portal => ("Sign in", t.gold),
            Connectivity::None if primary.is_some() => ("No internet", t.love),
            Connectivity::None => ("Offline", t.love),
            Connectivity::Unknown if primary.is_some() => ("Connected", t.foam),
            Connectivity::Unknown => ("Offline", t.muted),
        }
    };
    let via = primary.and_then(|d| {
        let uuid = d.uuid.as_deref()?;
        let name = s.profile(uuid).map(|p| p.name.clone())?;
        Some((name, d))
    });
    let signal = via.as_ref().filter(|(_, d)| d.kind == "wifi").and_then(|(name, _)| {
        crate::model::networks(&s.aps).into_iter().find(|n| n.in_use || &n.ssid == name).map(|n| n.signal)
    });
    if let Some(sig) = signal {
        fill(p, r, sig as f32 / 100.0, color);
    }
    let corner: Vec<String> = signal.map(|sig| vec![format!("{sig}% signal"), format!("{sig}%")]).unwrap_or_default();
    head(p, t, r, "Internet", &corner);
    let v = parts::text(p, pos2(r.min.x + PAD, r.min.y + 52.0), Align2::LEFT_CENTER, value, W::SemiBold, 22.0, color);
    let sub = match (&via, s.general.connectivity) {
        (_, Connectivity::Portal) => vec!["The network shows a sign-in page".to_string(), "Sign-in page".into()],
        (Some((name, d)), _) => vec![format!("via {name} · {}", d.name), format!("via {name}")],
        (None, _) if s.error.is_some() => vec![(if cfg!(target_os = "macos") { "The network tools do not answer" } else { "NetworkManager does not answer" }).into()],
        (None, _) => vec!["No active connection".into()],
    };
    sub_line(p, t, r, v.max.y + 9.0, &sub);
}

#[allow(clippy::too_many_arguments)]
fn traffic(p: &Painter, t: &Theme, r: Rect, name: &str, ic: Icon, rate: f64, total: u64, peak: f64, hist: &VecDeque<f32>, color: Color32) {
    p.rect_filled(r, CornerRadius::same(RADIUS), t.surface);
    // The chart top follows the peak, with a floor so an idle line stays low.
    let max = (peak as f32 * 1.15).max(64_000.0);
    area(p, r, hist, max, color);
    head(p, t, r, name, &[format!("{} since boot", format::bytes(total)), format::bytes(total)]);
    parts::icon(p, pos2(r.min.x + PAD + 6.0, r.min.y + 52.0), ic, 15.0, color);
    let v = parts::text(p, pos2(r.min.x + PAD + 20.0, r.min.y + 52.0), Align2::LEFT_CENTER, &format::rate(rate), W::MonoMedium, 22.0, t.text);
    let sub = [format!("{} · peak {}", format::mbits(rate), format::rate(peak)), format::mbits(rate)];
    sub_line(p, t, r, v.max.y + 9.0, &sub);
}

/// Returns the address when the user clicks the card, to copy it.
fn address(ui: &Ui, p: &Painter, t: &Theme, r: Rect, s: &Snapshot) -> Option<String> {
    let d = s.primary();
    let ip = d.and_then(|d| d.ip4.first().cloned());
    let resp = ui.interact(r, Id::unique("address-card"), if ip.is_some() { Sense::click() } else { Sense::hover() });
    let hover = resp.hovered() && ip.is_some();
    p.rect_filled(r, CornerRadius::same(RADIUS), if hover { t.surface.lerp_to_gamma(t.overlay, 0.6) } else { t.surface });
    let (addr, prefix) = match &ip {
        Some(ip) => ip.split_once('/').map(|(a, b)| (a.to_string(), format!("/{b}"))).unwrap_or((ip.clone(), String::new())),
        None => ("No address".into(), String::new()),
    };
    let corner: Vec<String> = if prefix.is_empty() { Vec::new() } else { vec![format!("IPv4 {prefix}"), prefix.clone()] };
    head(p, t, r, "Address", &corner);
    let color = if ip.is_some() { t.text } else { t.muted };
    let v = fit(p, pos2(r.min.x + PAD, r.min.y + 52.0), &[addr], r.width() - 2.0 * PAD, W::MonoMedium, 20.0, color);
    // Narrow cards drop the DNS server first, then the word "gateway".
    let sub = match d {
        Some(d) => {
            let gw = d.gateway4.clone();
            let dns = d.dns4.first().or(d.dns6.first()).cloned();
            let mut v = Vec::new();
            match (&gw, &dns) {
                (Some(g), Some(n)) => v.extend([format!("gateway {g} · DNS {n}"), format!("gateway {g}"), g.clone()]),
                (Some(g), None) => v.extend([format!("gateway {g}"), g.clone()]),
                (None, Some(n)) => v.push(format!("DNS {n}")),
                (None, None) => {}
            }
            v
        }
        None => Vec::new(),
    };
    sub_line(p, t, r, v.max.y + 9.0, &sub);
    if hover {
        parts::icon(p, pos2(r.max.x - PAD - 6.0, r.min.y + 52.0), Icon::Copy, 14.0, t.subtle);
        resp.clone().on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Copy the address");
    }
    if resp.clicked() { ip.map(|i| i.split('/').next().unwrap_or(&i).to_string()) } else { None }
}

/// The card name, and the longest corner note that fits beside it. No note fits on a very narrow card.
fn head(p: &Painter, t: &Theme, r: Rect, name: &str, corner: &[String]) {
    let top = r.min.y + 20.0;
    let n = parts::text(p, pos2(r.min.x + PAD, top), Align2::LEFT_CENTER, name, W::SemiBold, 13.0, t.text);
    let room = r.max.x - PAD - n.max.x - 12.0;
    if let Some(c) = corner.iter().find(|c| parts::text_size(p, c, W::MonoMedium, 11.0).x <= room) {
        parts::text(p, pos2(r.max.x - PAD, top), Align2::RIGHT_CENTER, c, W::MonoMedium, 11.0, t.muted);
    }
}

fn sub_line(p: &Painter, t: &Theme, r: Rect, y: f32, choices: &[String]) {
    if !choices.is_empty() {
        fit(p, pos2(r.min.x + PAD, y), choices, r.width() - 2.0 * PAD, W::Medium, 11.0, t.muted);
    }
}

/// Paints the first text that fits in `max_w`. When none fits, the last one is cut with an ellipsis.
fn fit(p: &Painter, left_center: Pos2, choices: &[String], max_w: f32, w: W, size: f32, c: Color32) -> Rect {
    let last = choices.last().map(String::as_str).unwrap_or("");
    let text = choices.iter().find(|s| parts::text_size(p, s, w, size).x <= max_w).map(String::as_str).unwrap_or(last);
    let mut job = LayoutJob::single_section(text.to_string(), TextFormat { font_id: font(w, size), color: c, ..Default::default() });
    job.wrap = TextWrapping::truncate_at_width(max_w.max(10.0));
    let g = p.layout_job(job);
    let rect = Rect::from_min_size(pos2(left_center.x, left_center.y - g.size().y / 2.0), g.size());
    p.galley(rect.min, g, c);
    rect
}

/// The card fills from the left up to `frac`, like a meter.
fn fill(p: &Painter, r: Rect, frac: f32, color: Color32) {
    let w = r.width() * frac.clamp(0.0, 1.0);
    if w < 0.5 {
        return;
    }
    let right = if r.width() - w < RADIUS as f32 { RADIUS } else { 0 };
    let corners = CornerRadius { nw: RADIUS, sw: RADIUS, ne: right, se: right };
    p.rect_filled(Rect::from_min_max(r.min, pos2(r.min.x + w, r.max.y)), corners, Theme::tint(color, 0.14));
}

/// The last 3 minutes as a soft area behind the card text.
fn area(p: &Painter, r: Rect, series: &VecDeque<f32>, max: f32, color: Color32) {
    // The chart keeps to the right part of the card, so it never runs through the numbers.
    let inner = Rect::from_min_max(pos2(r.min.x + r.width() * 0.5, r.min.y + 34.0), r.max - vec2(3.0, 3.0));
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
        mesh.colored_vertex(*pt, Theme::tint(color, 0.22));
        mesh.colored_vertex(pos2(pt.x, inner.bottom()), Theme::tint(color, 0.02));
    }
    for i in 0..(pts.len() as u32 - 1) {
        let a = i * 2;
        mesh.add_triangle(a, a + 1, a + 2);
        mesh.add_triangle(a + 1, a + 3, a + 2);
    }
    p.add(Shape::mesh(mesh));
    p.add(Shape::line(pts, Stroke::new(1.2, Theme::tint(color, 0.45))));
}
