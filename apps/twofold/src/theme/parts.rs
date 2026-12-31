//! Small painted parts the views share. They match the other Soroi Desktop apps. No icon font.

use std::sync::Arc;

use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Galley, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2,
    epaint::text::LayoutJob, text::TextWrapping, vec2,
};

use super::{Theme, W, font, motion};

pub fn text(p: &Painter, pos: Pos2, anchor: Align2, s: &str, w: W, size: f32, c: Color32) -> Rect {
    p.text(pos, anchor, s, font(w, size), c)
}

pub fn text_size(p: &Painter, s: &str, w: W, size: f32) -> Vec2 {
    p.layout_no_wrap(s.to_string(), font(w, size), Color32::PLACEHOLDER).size()
}

/// Wrapped text cut to `rows` lines with an ellipsis. Returns the galley to paint.
pub fn wrapped(p: &Painter, s: &str, w: W, size: f32, c: Color32, width: f32, rows: usize) -> Arc<Galley> {
    let mut job = LayoutJob::simple(s.to_string(), font(w, size), c, width);
    job.wrap =
        TextWrapping { max_width: width, max_rows: rows, break_anywhere: false, overflow_character: Some('\u{2026}') };
    p.layout_job(job)
}

/// One line of text cut with an ellipsis at `width`, centered on `left_center`. Returns its rect.
pub fn cut(p: &Painter, left_center: Pos2, s: &str, w: W, size: f32, c: Color32, width: f32) -> Rect {
    let mut job = LayoutJob::simple(s.to_string(), font(w, size), c, width);
    job.wrap = TextWrapping {
        max_width: width.max(0.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('\u{2026}'),
    };
    let g = p.layout_job(job);
    let r = Rect::from_min_size(left_center - vec2(0.0, g.size().y / 2.0), g.size());
    p.galley(r.min, g, c);
    r
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Left,
    Right,
    Back,
    Forward,
    List,
}

/// Paints an icon in a 16 px box scaled to `size`.
pub fn icon(p: &Painter, center: Pos2, ic: Icon, size: f32, c: Color32) {
    let k = size / 16.0;
    let pt = |x: f32, y: f32| center + vec2((x - 8.0) * k, (y - 8.0) * k);
    let st = Stroke::new(1.5, c);
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(pts.iter().map(|&(x, y)| pt(x, y)).collect(), st));
    };
    match ic {
        Icon::Left => line(&[(9.8, 3.6), (5.4, 8.0), (9.8, 12.4)]),
        Icon::Right => line(&[(6.2, 3.6), (10.6, 8.0), (6.2, 12.4)]),
        Icon::Back => {
            line(&[(13.0, 8.0), (3.2, 8.0)]);
            line(&[(7.4, 3.8), (3.2, 8.0), (7.4, 12.2)]);
        }
        Icon::Forward => {
            line(&[(3.0, 8.0), (12.8, 8.0)]);
            line(&[(8.6, 3.8), (12.8, 8.0), (8.6, 12.2)]);
        }
        Icon::List => {
            for y in [4.0, 8.0, 12.0] {
                line(&[(3.0, y), (13.0, y)]);
            }
        }
    }
}

/// The app mark, like assets/icon.svg: two pages on an iris tile. The new one is in front.
pub fn brand(p: &Painter, t: &Theme, rect: Rect) {
    p.rect_filled(rect, CornerRadius::same((rect.width() * 0.24) as u8), t.iris);
    let k = rect.width() / 512.0;
    let ink = t.on_accent(t.iris);
    let page = |x: f32, y: f32| Rect::from_min_size(rect.min + vec2(x, y) * k, vec2(190.0, 240.0) * k);
    let round = (36.0 * k).max(1.5);
    p.rect_filled(page(108.0, 104.0), round, ink.gamma_multiply(0.45));
    p.rect_filled(page(214.0, 168.0).expand(16.0 * k), round * 1.3, t.iris);
    p.rect_filled(page(214.0, 168.0), round, ink);
}

pub fn kbd_size(p: &Painter, s: &str) -> Vec2 {
    let ts = text_size(p, s, W::MonoMedium, 10.0);
    vec2(ts.x + 10.0, ts.y + 2.0)
}

/// Keyboard hint box. Returns its rect.
pub fn kbd(p: &Painter, t: &Theme, left_center: Pos2, s: &str) -> Rect {
    let size = kbd_size(p, s);
    let r = Rect::from_min_size(left_center - vec2(0.0, size.y / 2.0), size);
    p.rect_filled(r, CornerRadius::same(4), t.hl_med);
    text(p, r.center(), Align2::CENTER_CENTER, s, W::MonoMedium, 10.0, t.subtle);
    r
}

/// Square icon button with a hover fill.
pub fn icon_button(ui: &mut Ui, t: &Theme, ic: Icon, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let p = ui.painter();
    if hover > 0.0 {
        p.rect_filled(rect, CornerRadius::same(7), t.hl_med.gamma_multiply(hover));
    }
    icon(p, rect.center(), ic, size * 0.5, t.subtle.lerp_to_gamma(t.text, hover));
    resp
}

pub fn spinner(p: &Painter, t: &Theme, c: Pos2, r: f32, time: f32) {
    let start = time * 5.0;
    let pts = (0..=20).map(|i| {
        let a = start + i as f32 / 20.0 * 4.2;
        c + vec2(a.cos(), a.sin()) * r
    });
    p.add(Shape::line(pts.collect(), Stroke::new(1.8, t.iris)));
}

/// Floating panel frame: overlay fill and a soft shadow, no border.
pub fn float_frame(t: &Theme) -> eframe::egui::Frame {
    eframe::egui::Frame::NONE.fill(t.overlay).corner_radius(12).shadow(t.shadow())
}
