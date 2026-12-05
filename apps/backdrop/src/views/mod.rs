pub mod detail;
pub mod page;
pub mod pictures;
pub mod sets;

use std::path::Path;
use std::time::Instant;

use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Mesh, Pos2, Rect, Sense, Shape, TextureHandle, Ui,
    Vec2, epaint::RectShape, epaint::Vertex, pos2, vec2,
};

use crate::app::App;
use crate::backend::Effect;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, motion};
use crate::thumbs::{Size, Thumbs};

/// Page name in Bold 20 with a muted subtitle on the same baseline.
pub fn title(ui: &mut Ui, t: &Theme, name: &str, sub: &str) {
    let p = ui.painter().clone();
    let ns = parts::text_size(&p, name, W::Bold, 20.0);
    let ss = parts::text_size(&p, sub, W::Medium, 12.0);
    let (r, _) = ui.allocate_exact_size(vec2(ns.x + 10.0 + ss.x, ns.y.max(30.0)), Sense::hover());
    let n = parts::text(
        &p,
        r.left_center(),
        Align2::LEFT_CENTER,
        name,
        W::Bold,
        20.0,
        t.text,
    );
    parts::text(
        &p,
        pos2(n.max.x + 10.0, n.bottom() - 1.0),
        Align2::LEFT_BOTTOM,
        sub,
        W::Medium,
        12.0,
        t.muted,
    );
}

/// Section heading with a muted count.
pub fn heading(ui: &mut Ui, t: &Theme, label: &str, note: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    let p = ui.painter();
    let l = parts::text(
        p,
        r.left_center(),
        Align2::LEFT_CENTER,
        label,
        W::SemiBold,
        13.0,
        t.text,
    );
    parts::text(
        p,
        pos2(l.max.x + 8.0, r.center().y + 0.5),
        Align2::LEFT_CENTER,
        note,
        W::Medium,
        12.0,
        t.muted,
    );
}

fn texture(thumbs: &mut Thumbs, path: &Path, big: bool) -> Option<TextureHandle> {
    if big {
        // Keeps the small copy on screen until the large one is ready.
        thumbs
            .get(path, Size::Large)
            .or_else(|| thumbs.get(path, Size::Small))
    } else {
        thumbs.get(path, Size::Small)
    }
}

/// The part of the texture that fills `rect` without stretching it.
fn crop(tex: &TextureHandle, rect: Rect) -> Rect {
    let [w, h] = tex.size().map(|v| v as f32);
    let (img, frame) = (w / h, rect.width() / rect.height());
    if img > frame {
        let k = frame / img;
        Rect::from_min_max(pos2((1.0 - k) / 2.0, 0.0), pos2((1.0 + k) / 2.0, 1.0))
    } else {
        let k = img / frame;
        Rect::from_min_max(pos2(0.0, (1.0 - k) / 2.0), pos2(1.0, (1.0 + k) / 2.0))
    }
}

fn paint(ui: &Ui, tex: &TextureHandle, rect: Rect, radius: u8, opacity: f32) {
    eframe::egui::Image::new(tex)
        .uv(crop(tex, rect))
        .corner_radius(CornerRadius::same(radius))
        .tint(Color32::from_white_alpha((opacity * 255.0) as u8))
        .paint_at(ui, rect);
}

/// Paints the image to fill `rect`, cropped to its shape. Shows a placeholder while it loads.
pub fn picture(
    ui: &Ui,
    t: &Theme,
    thumbs: &mut Thumbs,
    path: &Path,
    rect: Rect,
    big: bool,
    radius: u8,
) {
    if let Some(tex) = texture(thumbs, path, big) {
        paint(ui, &tex, rect, radius, 1.0);
        return;
    }
    ui.painter()
        .rect_filled(rect, CornerRadius::same(radius), t.surface);
    // A built-in picture that is still being painted has no file yet.
    let note = if !path.exists() {
        "Painting"
    } else if thumbs.failed(path, Size::Small) {
        "Cannot read"
    } else {
        ""
    };
    parts::text(
        ui.painter(),
        rect.center(),
        Align2::CENTER_CENTER,
        note,
        W::Medium,
        11.0,
        t.muted,
    );
}

/// The large preview, 16:9, at most 38 percent of the window height. A change plays the effect.
pub fn hero(ui: &mut Ui, t: &Theme, app: &mut App, path: &Path, label: &str) {
    let w = ui.available_width();
    let max_h = (ui.ctx().content_rect().height() * 0.38).max(200.0);
    let h = (w * 9.0 / 16.0).min(max_h);
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    if !reveal(ui, app, path, rect) {
        picture(ui, t, &mut app.thumbs, path, rect, true, 12);
    }
    let p = ui.painter();
    let ts = parts::text_size(p, label, W::SemiBold, 12.0);
    let chip = Rect::from_min_size(
        rect.left_bottom() + vec2(12.0, -38.0),
        vec2(ts.x + 20.0, 26.0),
    );
    p.rect_filled(chip, CornerRadius::same(8), t.shade(170));
    parts::text(
        p,
        chip.center(),
        Align2::CENTER_CENTER,
        label,
        W::SemiBold,
        12.0,
        Color32::WHITE,
    );
}

/// Plays the change from the old picture to `path`. False when nothing plays.
fn reveal(ui: &Ui, app: &mut App, path: &Path, rect: Rect) -> bool {
    let Some(rv) = &mut app.reveal else {
        return false;
    };
    if rv.to != path || app.thumbs.failed(&rv.from, Size::Small) {
        app.reveal = None;
        return false;
    }
    let (Some(old), Some(new)) = (
        texture(&mut app.thumbs, &rv.from, true),
        texture(&mut app.thumbs, &rv.to, true),
    ) else {
        return false;
    };
    let secs = match rv.effect {
        Effect::Grow => 1.0,
        Effect::Wave | Effect::Wipe => 0.8,
        Effect::Fade => 0.6,
        Effect::None => 0.0,
    };
    let start = *rv.started.get_or_insert_with(Instant::now);
    let k = start.elapsed().as_secs_f32() / secs;
    if k >= 1.0 || secs == 0.0 {
        app.reveal = None;
        return false;
    }
    let e = if k < 0.5 {
        4.0 * k * k * k
    } else {
        1.0 - (-2.0 * k + 2.0).powi(3) / 2.0
    };
    paint(ui, &old, rect, 12, 1.0);
    match rv.effect {
        Effect::Grow => grow(ui, &new, rect, 12.0, e),
        Effect::Wave | Effect::Wipe => wipe(ui, &new, rect, e),
        _ => paint(ui, &new, rect, 12, e),
    }
    ui.ctx().request_repaint();
    true
}

/// The new picture in a circle that grows from the middle, like the grow effect on the desktop.
fn grow(ui: &Ui, tex: &TextureHandle, rect: Rect, corner: f32, k: f32) {
    let half = rect.size() / 2.0;
    let r = k * half.length();
    reveal_mesh(ui, tex, rect, |dir| {
        let edge = rounded_edge(dir, half, corner);
        (r.min(edge), (r + 1.5).min(edge))
    });
}

/// The new picture from the left edge to a line that moves right.
fn wipe(ui: &Ui, tex: &TextureHandle, rect: Rect, k: f32) {
    let x = rect.min.x + k * rect.width();
    let clip = Rect::from_min_max(rect.min, pos2(x, rect.max.y));
    let shape = RectShape::filled(rect, CornerRadius::same(12), Color32::WHITE)
        .with_texture(tex.id(), crop(tex, rect));
    ui.painter().with_clip_rect(clip).add(shape);
}

fn map_uv(rect: Rect, uv: Rect) -> impl Fn(Pos2) -> Pos2 {
    move |p| {
        pos2(
            uv.min.x + (p.x - rect.min.x) / rect.width() * uv.width(),
            uv.min.y + (p.y - rect.min.y) / rect.height() * uv.height(),
        )
    }
}

/// A fan around the middle of `rect`. `reach` gives the solid and the faded distance per direction.
fn reveal_mesh(ui: &Ui, tex: &TextureHandle, rect: Rect, reach: impl Fn(Vec2) -> (f32, f32)) {
    const N: u32 = 144;
    let c = rect.center();
    let map = map_uv(rect, crop(tex, rect));
    let mut mesh = Mesh::with_texture(tex.id());
    let mut push = |p: Pos2, color| {
        mesh.vertices.push(Vertex {
            pos: p,
            uv: map(p),
            color,
        })
    };
    push(c, Color32::WHITE);
    for i in 0..N {
        let a = i as f32 / N as f32 * std::f32::consts::TAU;
        let dir = vec2(a.cos(), a.sin());
        let (solid, soft) = reach(dir);
        push(c + dir * solid, Color32::WHITE);
        push(c + dir * soft, Color32::TRANSPARENT);
    }
    for i in 0..N {
        let (a, b) = (1 + i * 2, 1 + ((i + 1) % N) * 2);
        mesh.add_triangle(0, a, b);
        // A thin faded rim keeps the circle edge smooth.
        mesh.add_triangle(a, a + 1, b + 1);
        mesh.add_triangle(a, b + 1, b);
    }
    ui.painter().add(Shape::mesh(mesh));
}

/// How far a ray from the middle reaches before it leaves the rounded rectangle.
fn rounded_edge(dir: Vec2, half: Vec2, corner: f32) -> f32 {
    let inside = |p: Vec2| {
        let q = vec2(p.x.abs() - (half.x - corner), p.y.abs() - (half.y - corner));
        vec2(q.x.max(0.0), q.y.max(0.0)).length() + q.x.max(q.y).min(0.0) - corner < 0.0
    };
    let (mut lo, mut hi) = (0.0, half.x + half.y);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if inside(dir * mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

/// A row of choices after an icon and a label. Returns the index of a clicked choice.
pub fn chips(
    ui: &mut Ui,
    t: &Theme,
    icon: Icon,
    label: &str,
    choices: &[(String, bool)],
) -> Option<usize> {
    let mut picked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let lw = parts::text_size(ui.painter(), label, W::Medium, 12.0).x;
        let (r, _) = ui.allocate_exact_size(vec2(lw + 32.0, 28.0), Sense::hover());
        parts::icon(
            ui.painter(),
            r.left_center() + vec2(8.0, 0.0),
            icon,
            14.0,
            t.subtle,
        );
        parts::text(
            ui.painter(),
            r.left_center() + vec2(22.0, 0.0),
            Align2::LEFT_CENTER,
            label,
            W::Medium,
            12.0,
            t.subtle,
        );
        for (i, (label, on)) in choices.iter().enumerate() {
            let tw = parts::text_size(ui.painter(), label, W::SemiBold, 12.0).x;
            let (r, resp) = ui.allocate_exact_size(vec2(tw + 20.0, 28.0), Sense::click());
            let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
            let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
            let fill = if *on {
                Theme::tint(t.iris, 0.18)
            } else {
                t.surface.lerp_to_gamma(t.overlay, hover)
            };
            ui.painter().rect_filled(r, CornerRadius::same(7), fill);
            let c = if *on {
                t.iris
            } else {
                t.subtle.lerp_to_gamma(t.text, hover)
            };
            parts::text(
                ui.painter(),
                r.center(),
                Align2::CENTER_CENTER,
                label,
                W::SemiBold,
                12.0,
                c,
            );
            if resp.clicked() && !on {
                picked = Some(i);
            }
        }
    });
    picked
}
