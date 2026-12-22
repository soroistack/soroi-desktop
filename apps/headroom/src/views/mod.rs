pub mod chart;
pub mod disks;
pub mod list;
pub mod result;
pub mod scanning;

use std::f32::consts::TAU;
use std::sync::Arc;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Frame, Galley, Layout, Margin, Painter, Pos2, Rect, Sense, Stroke, Ui,
    UiBuilder, pos2,
    text::{LayoutJob, TextFormat, TextWrapping},
    vec2,
};

use crate::app::{App, Screen};
use crate::mounts::Mount;
use crate::sunburst::Seg;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, font};
use crate::tree::{Kind, Tree};

/// Page name in Bold 20 with a muted subtitle on the same baseline, cut to `max` wide.
fn title(p: &Painter, t: &Theme, left_center: Pos2, max: f32, name: &str, sub: &str) {
    if max < 40.0 {
        return;
    }
    let name_g = elided(p, name, W::Bold, 20.0, t.text, max * 0.6);
    let n = Rect::from_min_size(pos2(left_center.x, left_center.y - name_g.size().y / 2.0), name_g.size());
    let sub_max = max - name_g.size().x - 10.0;
    p.galley(n.min, name_g, t.text);
    if sub_max >= 40.0 {
        let sub_g = elided(p, sub, W::Medium, 12.0, t.muted, sub_max);
        p.galley(pos2(n.max.x + 10.0, n.bottom() - 1.0 - sub_g.size().y), sub_g, t.muted);
    }
}

/// Brand and title on the left. On the right the free space of the shown disk, then the buttons.
/// The result screen adds the Disks button and the progress of a background scan.
/// A narrow window shows the free space and the progress in a row of their own.
pub fn topbar(ui: &mut Ui, t: &Theme, app: &mut App, name: &str, sub: &str) {
    let result = matches!(app.screen, Screen::Result);
    let scanning = matches!(app.screen, Screen::Scanning(_));
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    let p = ui.painter().clone();
    let mark = Rect::from_min_size(pos2(row.min.x, row.center().y - 15.0), vec2(30.0, 30.0));
    parts::brand(&p, t, mark);

    let narrow = row.width() < 640.0;
    let page = ui;
    let ui = &mut page.new_child(UiBuilder::new().max_rect(row).layout(Layout::right_to_left(Align::Center)));
    ui.spacing_mut().item_spacing.x = 10.0;
    let theme = parts::icon_button(ui, t, Icon::Gear, app.theme_menu).on_hover_text("Settings");
    app.theme_button = theme.rect;
    if theme.clicked() {
        app.theme_menu = !app.theme_menu;
    }
    if !scanning {
        let tip = if result { "Scan this folder again and read the free space (F5)" } else { "Read the disks again (F5)" };
        let refresh = if narrow {
            parts::icon_button(ui, t, Icon::Refresh, false)
        } else {
            parts::button(ui, t, "Refresh", parts::Btn::Secondary, Some(Icon::Refresh), Some(&parts::key_hint("Ctrl R")))
        };
        if refresh.on_hover_text(tip).clicked() {
            app.refresh(ui.ctx());
        }
    }
    if result
        && parts::button(ui, t, "Disks", parts::Btn::Secondary, Some(Icon::Drive), Some(&parts::key_hint("Ctrl D"))).clicked()
    {
        app.open_disks();
    }
    if !narrow {
        status(ui, t, app);
    }
    let left = mark.max.x + 12.0;
    title(&p, t, pos2(left, row.center().y), ui.min_rect().min.x - left - 24.0, name, sub);
    if narrow {
        let (row, _) = page.allocate_exact_size(vec2(page.available_width(), 40.0), Sense::hover());
        status(&mut page.new_child(UiBuilder::new().max_rect(row).layout(Layout::right_to_left(Align::Center))), t, app);
    }
}

fn status(ui: &mut Ui, t: &Theme, app: &App) {
    let p = ui.painter().clone();
    if let Some(d) = app.disk.clone() {
        ui.add_space(14.0);
        free_space(ui, t, &d);
    }
    if matches!(app.screen, Screen::Result) && let Some(bg) = &app.background {
        let files = bg.progress.files.load(std::sync::atomic::Ordering::Relaxed);
        let label = format!("Updating · {}", crate::format::count(files, "file", "files"));
        let ts = parts::text_size(&p, &label, W::Medium, 12.0);
        let (r, _) = ui.allocate_exact_size(vec2(ts.x + 20.0, 20.0), Sense::hover());
        let tr = parts::text(&p, r.right_center(), Align2::RIGHT_CENTER, &label, W::Medium, 12.0, t.muted);
        spinner(&p, ui.input(|i| i.time), pos2(tr.min.x - 12.0, tr.center().y), 6.0, t.iris);
    }
}

/// Free space on the disk that holds the shown folder: the number, then a usage bar under it.
fn free_space(ui: &mut Ui, t: &Theme, d: &Mount) {
    let p = ui.painter().clone();
    let free = crate::format::size(d.free);
    let of = format!("free of {}", crate::format::size(d.total));
    let fw = parts::text_size(&p, &free, W::MonoMedium, 16.0).x;
    let ow = parts::text_size(&p, &of, W::Medium, 12.0).x;
    let w = (fw + 6.0 + ow).max(150.0);
    let (r, resp) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
    let frac = d.frac();
    let full = frac >= 0.85;
    let y = r.min.y + 20.0;
    let a = label(&p, pos2(r.min.x, y), Align2::LEFT_BOTTOM, &free, W::MonoMedium, 16.0, if full { t.love } else { t.text });
    label(&p, pos2(a.max.x + 6.0, y - 1.0), Align2::LEFT_BOTTOM, &of, W::Medium, 12.0, t.muted);
    bar(&p, t, Rect::from_min_size(pos2(r.min.x, r.max.y - 7.0), vec2(w, 6.0)), frac, t.load(frac));
    let used = crate::format::percent(d.used(), d.total);
    resp.on_hover_text(format!("{} · {} · {used} used", d.path.display(), d.device.trim_start_matches("/dev/")));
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
