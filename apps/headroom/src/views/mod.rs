pub mod chart;
pub mod disks;
pub mod list;
pub mod result;
pub mod scanning;

use std::f32::consts::TAU;
use std::sync::Arc;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Frame, Galley, Layout, Margin, Painter, Pos2, Rect, Sense, Stroke, Ui,
    pos2,
    text::{LayoutJob, TextFormat, TextWrapping},
    vec2,
};

use crate::app::App;
use crate::sunburst::Seg;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, font};
use crate::tree::{Kind, Tree};

/// Page name in Bold 20 with a muted subtitle on the same baseline.
pub fn title(ui: &mut Ui, t: &Theme, name: &str, sub: &str) {
    let p = ui.painter().clone();
    let max = (ui.available_width() - 260.0).max(200.0);
    let name_g = elided(&p, name, W::Bold, 20.0, t.text, max * 0.6);
    let sub_g = elided(&p, sub, W::Medium, 12.0, t.muted, max - name_g.size().x - 10.0);
    let (r, _) = ui.allocate_exact_size(vec2(name_g.size().x + 10.0 + sub_g.size().x, 30.0), Sense::hover());
    let n = Rect::from_min_size(pos2(r.min.x, r.center().y - name_g.size().y / 2.0), name_g.size());
    p.galley(n.min, name_g, t.text);
    p.galley(pos2(n.max.x + 10.0, n.bottom() - 1.0 - sub_g.size().y), sub_g, t.muted);
}

/// Brand, title and the buttons on the right. `rescan` adds the scan-again and Disks buttons.
pub fn topbar(ui: &mut Ui, t: &Theme, app: &mut App, name: &str, sub: &str, rescan: bool) {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 40.0), Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (mark, _) = ui.allocate_exact_size(vec2(30.0, 30.0), egui::Sense::hover());
        parts::brand(ui.painter(), t, mark);
        ui.add_space(12.0);
        title(ui, t, name, sub);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let theme = parts::icon_button(ui, t, Icon::Palette, app.theme_menu).on_hover_text("Theme");
            app.theme_button = theme.rect;
            if theme.clicked() {
                app.theme_menu = !app.theme_menu;
            }
            if rescan {
                let busy = app.background.is_some();
                if parts::icon_button(ui, t, Icon::Refresh, busy).on_hover_text("Scan again (F5)").clicked() {
                    app.rescan(ui.ctx());
                }
                if parts::button(ui, t, "Disks", parts::Btn::Secondary, Some(Icon::Drive), Some(&parts::key_hint("Ctrl D")))
                    .clicked()
                {
                    app.open_disks();
                }
                if let Some(bg) = &app.background {
                    let files = bg.progress.files.load(std::sync::atomic::Ordering::Relaxed);
                    let label = format!("Updating · {}", crate::format::count(files, "file", "files"));
                    let p = ui.painter().clone();
                    let ts = parts::text_size(&p, &label, W::Medium, 12.0);
                    let (r, _) = ui.allocate_exact_size(vec2(ts.x + 20.0, 20.0), Sense::hover());
                    let tr = parts::text(&p, r.right_center(), Align2::RIGHT_CENTER, &label, W::Medium, 12.0, t.muted);
                    spinner(&p, ui.input(|i| i.time), pos2(tr.min.x - 12.0, tr.center().y), 6.0, t.iris);
                }
            }
        });
    });
}

/// Rounded surface card, like Upkeep's.
pub fn card(p: &Painter, t: &Theme, rect: Rect) {
    p.rect_filled(rect, CornerRadius::same(12), t.surface);
}

/// One line of text cut with an ellipsis at `max_w`.
pub fn elided(p: &Painter, s: &str, w: W, size: f32, c: Color32, max_w: f32) -> Arc<Galley> {
    let mut job = LayoutJob::single_section(s.to_string(), TextFormat { font_id: font(w, size), color: c, ..Default::default() });
    job.wrap = TextWrapping { max_width: max_w.max(10.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    p.layout_job(job)
}

/// Mono path box with a muted note after it. The trash dialog uses it.
pub fn code_line(ui: &mut Ui, t: &Theme, path: &str, note: &str) {
    Frame::NONE.fill(t.overlay).corner_radius(6).inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let p = ui.painter().clone();
        let g = elided(&p, path, W::MonoMedium, 12.0, t.text, ui.available_width());
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y), Sense::hover());
        p.galley(r.min, g, t.text);
        ui.label(egui::RichText::new(note).font(font(W::Medium, 12.0)).color(t.subtle));
    });
}

/// The color wheel the sunburst walks around: a hue for each angle, blended between the palette accents.
pub fn hue(t: &Theme, angle: f32) -> Color32 {
    let wheel = [t.iris, t.foam, t.gold, t.rose, t.love];
    let x = (angle / TAU).rem_euclid(1.0) * wheel.len() as f32;
    let i = x as usize % wheel.len();
    wheel[i].lerp_to_gamma(wheel[(i + 1) % wheel.len()], x.fract())
}

/// Folders take the hue of their angle. Files are a greyed version of it, so folders stand out.
/// Outer rings fade a little toward the card.
pub fn seg_color(t: &Theme, tree: &Tree, s: &Seg) -> Color32 {
    let base = match s.node.map(|id| tree.get(id).kind) {
        None | Some(Kind::Rest) => return t.hl_high,
        Some(Kind::Mount) => return t.hl_med,
        Some(Kind::Denied) => return t.love.lerp_to_gamma(t.surface, 0.6),
        Some(Kind::File) => hue(t, s.mid()).lerp_to_gamma(if t.dark { t.hl_high } else { t.muted }, 0.5),
        Some(Kind::Dir) => hue(t, s.mid()),
    };
    // Light cards wash pale colors out fast, so light themes fade less.
    base.lerp_to_gamma(t.surface, if t.dark { 0.09 } else { 0.05 } * s.ring as f32)
}

/// A turning arc. Drawn by hand so it matches the 1.5 px icon strokes.
pub fn spinner(p: &Painter, time: f64, c: Pos2, radius: f32, color: Color32) {
    let start = (time * 5.0) as f32;
    let pts: Vec<_> = (0..=16)
        .map(|i| {
            let a = start + i as f32 / 16.0 * 4.2;
            c + vec2(a.cos(), a.sin()) * radius
        })
        .collect();
    p.add(egui::Shape::line(pts, Stroke::new(1.6, color)));
}

/// A rounded usage bar: track, then the used part.
pub fn bar(p: &Painter, t: &Theme, r: Rect, frac: f32, c: Color32) {
    let rad = CornerRadius::same((r.height() / 2.0) as u8);
    p.rect_filled(r, rad, t.hl_low);
    let w = (r.width() * frac.clamp(0.0, 1.0)).max(if frac > 0.0 { r.height() } else { 0.0 });
    p.rect_filled(Rect::from_min_size(r.min, vec2(w, r.height())), rad, c);
}

pub fn label(p: &Painter, pos: Pos2, anchor: Align2, s: &str, w: W, size: f32, c: Color32) -> Rect {
    parts::text(p, pos, anchor, s, w, size, c)
}
