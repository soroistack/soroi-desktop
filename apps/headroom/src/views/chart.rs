//! The sunburst. Click a folder to zoom in, click the center to go up.

use std::f32::consts::{PI, TAU};

use eframe::egui::{Align2, Color32, CursorIcon, Mesh, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, emath::easing, pos2, vec2};

use super::{card, elided, label, seg_color};
use crate::app::{App, View};
use crate::format;
use crate::sunburst::{self, Radii, Seg};
use crate::theme::{Theme, W};
use crate::tree::{Id as NodeId, Kind, ROOT};

/// Room on each side for the leader labels.
const LABEL_W: f32 = 170.0;
/// The chart never gets smaller than this outer radius. Labels go first when room runs out.
pub const MIN_R: f32 = 200.0;
/// Card size the chart needs for MIN_R without labels.
pub const MIN_SIZE: eframe::egui::Vec2 = eframe::egui::vec2(2.0 * MIN_R + 40.0, 2.0 * MIN_R + 64.0);
/// Seconds the chart takes to sweep in after a zoom.
const SWEEP: f32 = 0.35;
/// First-ring segments at least this wide get a label.
const LABEL_MIN: f32 = 7.0 * TAU / 360.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    let p = ui.painter().with_clip_rect(rect);
    card(&p, t, rect);
    let Some(v) = &mut app.view else { return };
    let inner = rect.shrink(20.0);
    let fit_h = (inner.height() - 24.0) / 2.0;
    let labelled = ((inner.width() - 2.0 * LABEL_W) / 2.0).min(fit_h);
    let bare = (inner.width() / 2.0).min(fit_h);
    let show_labels = labelled >= MIN_R || labelled >= bare * 0.85;
    let outer = if show_labels { labelled } else { bare }.max(60.0);
    let c = inner.center();
    let radii = Radii::new(outer);
    let k = easing::cubic_out((v.zoomed_at.elapsed().as_secs_f32() / SWEEP).min(1.0));
    if k < 1.0 {
        ui.ctx().request_repaint();
    }
    v.segs();

    let resp = ui
        .interact(Rect::from_center_size(c, vec2(outer, outer) * 2.0), ui.scope_id().with("sunburst"), Sense::click());
    let pointer = resp.hover_pos().filter(|_| k >= 1.0);
    let hit = pointer.and_then(|pos| sunburst::hit(&v.segs, radii, pos.x - c.x, pos.y - c.y));
    let on_center = pointer.is_some_and(|pos| pos.distance(c) < radii.center);
    let hovered: Option<&Seg> = hit.map(|i| &v.segs[i]);
    let hover_node = hovered.and_then(|s| s.node);
    v.hover = v.hover.or(hover_node);
    let lit = hover_node.or(v.hover_prev);

    paint_rings(&p, t, v, c, radii, k, lit);
    if k >= 1.0 && show_labels {
        labels(&p, t, v, c, radii, inner);
    }
    center(&p, t, v, c, radii, hovered, on_center);

    let clickable = on_center && v.focus != ROOT || hover_node.is_some_and(|id| v.tree.get(id).is_dir());
    if clickable || hover_node.is_some() {
        resp.ctx.set_cursor_icon(if clickable { CursorIcon::PointingHand } else { CursorIcon::Default });
    }
    if resp.clicked() {
        if on_center {
            v.up();
        } else if let Some(id) = hover_node {
            if v.tree.get(id).is_dir() {
                v.set_focus(id);
            } else {
                v.selected = Some(id);
                v.scroll_to_selected = true;
            }
        }
    }
    if resp.secondary_clicked()
        && let Some(id) = hover_node
    {
        v.selected = Some(id);
        v.scroll_to_selected = true;
    }
}

fn dir(a: f32) -> eframe::egui::Vec2 {
    vec2(a.sin(), -a.cos())
}

fn arc(c: Pos2, r: f32, a0: f32, a1: f32) -> Vec<Pos2> {
    let n = (((a1 - a0) / (TAU / 240.0)).ceil() as usize).max(1);
    (0..=n).map(|i| c + dir(a0 + (a1 - a0) * i as f32 / n as f32) * r).collect()
}

fn sector(mesh: &mut Mesh, c: Pos2, r0: f32, r1: f32, a0: f32, a1: f32, color: Color32) {
    let n = (((a1 - a0) / (TAU / 240.0)).ceil() as u32).max(1);
    let base = mesh.vertices.len() as u32;
    for i in 0..=n {
        let d = dir(a0 + (a1 - a0) * i as f32 / n as f32);
        mesh.colored_vertex(c + d * r0, color);
        mesh.colored_vertex(c + d * r1, color);
    }
    for i in 0..n {
        let j = base + 2 * i;
        mesh.add_triangle(j, j + 1, j + 2);
        mesh.add_triangle(j + 1, j + 3, j + 2);
    }
}

/// Fills every segment, then draws the gaps in the card color. The gap strokes are antialiased,
/// so they also hide the rough mesh edges.
fn paint_rings(p: &Painter, t: &Theme, v: &View, c: Pos2, radii: Radii, k: f32, lit: Option<NodeId>) {
    let mut mesh = Mesh::default();
    let selected = v.selected;
    for s in &v.segs {
        let (a0, a1) = (s.a0 * k, s.a1 * k);
        let mut col = seg_color(t, &v.tree, s);
        let under = |id: Option<NodeId>| id.is_some_and(|x| s.node.is_some_and(|n| v.tree.is_under(n, x)));
        if under(lit) {
            col = col.lerp_to_gamma(t.text, 0.28);
        } else if lit.is_some() {
            col = col.lerp_to_gamma(t.surface, 0.25);
        }
        if under(selected) && !under(lit) {
            col = col.lerp_to_gamma(t.text, 0.16);
        }
        sector(&mut mesh, c, radii.inner(s.ring), radii.outer(s.ring), a0, a1, col);
    }
    p.add(Shape::mesh(mesh));
    let gap = Stroke::new(1.5, t.surface);
    for s in &v.segs {
        let (a0, a1) = (s.a0 * k, s.a1 * k);
        let (r0, r1) = (radii.inner(s.ring), radii.outer(s.ring));
        p.line_segment([c + dir(a0) * r0, c + dir(a0) * r1], gap);
        p.line_segment([c + dir(a1) * r0, c + dir(a1) * r1], gap);
        p.add(Shape::line(arc(c, r1, a0, a1), gap));
    }
    if let Some(sel) = selected
        && let Some(s) = v.segs.iter().find(|s| s.node == Some(sel))
    {
        let (a0, a1) = (s.a0 * k, s.a1 * k);
        let (r0, r1) = (radii.inner(s.ring) + 1.0, radii.outer(s.ring) - 1.0);
        let mut pts = arc(c, r1, a0, a1);
        pts.extend(arc(c, r0, a0, a1).into_iter().rev());
        p.add(Shape::closed_line(pts, Stroke::new(2.0, t.text)));
    }
}

/// The center disc: the focused folder, or the segment under the pointer.
fn center(p: &Painter, t: &Theme, v: &View, c: Pos2, radii: Radii, hovered: Option<&Seg>, on_center: bool) {
    let up = on_center && v.focus != ROOT;
    let fill = if up { t.overlay.lerp_to_gamma(t.hl_med, 0.6) } else { t.overlay };
    p.circle_filled(c, radii.center - 3.0, fill);
    let focus = v.tree.get(v.focus);
    let w = radii.center * 1.6;
    let (name, size, note) = match hovered {
        Some(s) => match s.node {
            Some(id) => {
                let n = v.tree.get(id);
                let note = match n.kind {
                    Kind::Mount => "other filesystem".to_string(),
                    Kind::Denied => "cannot read".to_string(),
                    _ => format!("{} of {}", format::percent(n.size, focus.size), v.tree.name(v.focus)),
                };
                (v.tree.name(id).to_string(), format::size(n.size), note)
            }
            None => (format::count(s.small.0, "small item", "small items"), format::size(s.small.1), format!("{} of {}", format::percent(s.small.1, focus.size), v.tree.name(v.focus))),
        },
        None if up => ("Up".to_string(), format::size(focus.size), format!("back to {}", v.tree.name(focus.parent))),
        None => {
            let name = if v.focus == ROOT { format::tilde(&v.tree.root_path) } else { v.tree.name(v.focus).to_string() };
            (name, format::size(focus.size), format::count(focus.files.into(), "file", "files"))
        }
    };
    let g = elided(p, &name, W::SemiBold, 13.0, t.subtle, w);
    p.galley(pos2(c.x - g.size().x / 2.0, c.y - 30.0), g, t.subtle);
    label(p, c + vec2(0.0, 2.0), Align2::CENTER_CENTER, &size, W::MonoMedium, 20.0, t.text);
    let g = elided(p, &note, W::Medium, 11.0, t.muted, w);
    p.galley(pos2(c.x - g.size().x / 2.0, c.y + 18.0), g, t.muted);
}

/// Leader-line labels for the larger first-ring segments, on both sides of the chart.
fn labels(p: &Painter, t: &Theme, v: &View, c: Pos2, radii: Radii, area: Rect) {
    let outer = radii.outer(sunburst::RINGS - 1);
    let mut big: Vec<&Seg> = v.segs.iter().filter(|s| s.ring == 0 && s.node.is_some() && s.span() >= LABEL_MIN).collect();
    big.sort_by(|a, b| b.span().total_cmp(&a.span()));
    big.truncate(18);
    let spacing = 34.0;
    let (top, bottom) = (area.min.y + 14.0, area.max.y - 14.0);
    for right in [true, false] {
        // (anchor, elbow, label y, segment)
        let mut side: Vec<(Pos2, Pos2, f32, &Seg)> = big
            .iter()
            .filter(|s| (s.mid() < PI) == right)
            .map(|s| {
                let d = dir(s.mid());
                let anchor = c + d * (radii.inner(0) + radii.ring * 0.5);
                let elbow = c + d * (outer + 12.0);
                (anchor, elbow, elbow.y, *s)
            })
            .collect();
        side.sort_by(|a, b| a.2.total_cmp(&b.2));
        let mut prev = f32::MIN;
        for l in side.iter_mut() {
            l.2 = l.2.max(prev + spacing).max(top);
            prev = l.2;
        }
        let mut next = f32::MAX;
        for l in side.iter_mut().rev() {
            l.2 = l.2.min(next - spacing).min(bottom);
            next = l.2;
        }
        let tx = if right { c.x + outer + 34.0 } else { c.x - outer - 34.0 };
        for (anchor, elbow, y, s) in side {
            let Some(id) = s.node else { continue };
            let n = v.tree.get(id);
            let line = Stroke::new(1.0, t.muted);
            let end = pos2(if right { tx - 6.0 } else { tx + 6.0 }, y);
            p.add(Shape::line(vec![anchor, elbow, end], line));
            p.circle_filled(anchor, 2.5, t.base);
            let max_w = LABEL_W - 40.0;
            let g = elided(p, v.tree.name(id), W::SemiBold, 12.0, t.text, max_w);
            let gx = if right { tx } else { tx - g.size().x };
            p.galley(pos2(gx, y - g.size().y + 1.0), g, t.text);
            let anchor_al = if right { Align2::LEFT_TOP } else { Align2::RIGHT_TOP };
            label(p, pos2(tx, y + 2.0), anchor_al, &format::size(n.size), W::Mono, 11.0, t.subtle);
        }
    }
}
