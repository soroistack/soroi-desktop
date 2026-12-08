//! Things that float over the page: the theme menu, the toast, the drop hint and screenshots.

use std::time::Duration;

use eframe::egui::{
    self, Align2, ColorImage, CornerRadius, CursorIcon, Id, Margin, Order, Rect, Sense, Stroke,
    StrokeKind, Ui, ViewportCommand, pos2, vec2,
};

use crate::app::App;
use crate::theme::parts::{self, Icon};
use crate::theme::{self, Choice, Palette, Theme, W};

pub fn toast(app: &mut App, ctx: &egui::Context, t: &Theme) {
    let Some(toast) = &app.toast else { return };
    if toast.at.elapsed() > Duration::from_secs(4) {
        app.toast = None;
        return;
    }
    ctx.request_repaint_after(Duration::from_millis(250));
    let screen = ctx.content_rect();
    let lift = if app.settings.strip && !app.fullscreen {
        120.0
    } else {
        24.0
    };
    egui::Area::new(Id::unique("toast"))
        .order(Order::Foreground)
        .pivot(Align2::CENTER_BOTTOM)
        .fixed_pos(pos2(screen.center().x, screen.bottom() - lift))
        .show(ctx, |ui| {
            parts::float_frame(t)
                .inner_margin(Margin::symmetric(14, 9))
                .show(ui, |ui| {
                    let c = if toast.error {
                        t.readable(t.love, t.overlay)
                    } else {
                        t.text
                    };
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&toast.text)
                                .font(theme::font(W::Medium, 13.0))
                                .color(c),
                        )
                        .extend(),
                    );
                });
        });
}

/// A frame around the window while files hover over it.
pub fn drop_hint(ctx: &egui::Context, t: &Theme) {
    if ctx.input(|i| i.raw.hovered_files.is_empty()) {
        return;
    }
    let screen = ctx.content_rect();
    let p = ctx.layer_painter(egui::LayerId::new(Order::Foreground, Id::unique("drop")));
    p.rect_filled(screen, CornerRadius::ZERO, t.base.gamma_multiply(0.85));
    p.rect_stroke(
        screen.shrink(12.0),
        CornerRadius::same(14),
        Stroke::new(2.0, t.iris),
        StrokeKind::Inside,
    );
    parts::text(
        &p,
        screen.center(),
        Align2::CENTER_CENTER,
        "Drop to open",
        W::SemiBold,
        18.0,
        t.text,
    );
}

pub fn theme_menu(app: &mut App, ctx: &egui::Context, t: &Theme) {
    let anchor = app.theme_button;
    if anchor == Rect::NOTHING {
        return;
    }
    let system = app.system_palette(ctx);
    let detected = app.system_detected();
    let current = app.settings.theme;
    let mut pick = None;
    let mut crash = app.settings.crash_reports;
    let mut reports = soroi_desktop_report::Rows::default();
    let area = egui::Area::new(Id::unique("theme-menu"))
        .order(Order::Foreground)
        .pivot(Align2::RIGHT_TOP)
        .fixed_pos(pos2(anchor.right(), anchor.bottom() + 8.0))
        .show(ctx, |ui| {
            parts::float_frame(t)
                .inner_margin(Margin::same(6))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let p = ui.painter().clone();
                    let (head, _) = ui.allocate_exact_size(vec2(300.0, 30.0), Sense::hover());
                    parts::text(
                        &p,
                        head.left_center() + vec2(10.0, 0.0),
                        Align2::LEFT_CENTER,
                        "Theme",
                        W::SemiBold,
                        13.0,
                        t.text,
                    );
                    let note = if detected {
                        format!("{}, from GTK", system.label())
                    } else {
                        format!(
                            "{} for {} mode",
                            system.label(),
                            if system.theme().dark { "dark" } else { "light" }
                        )
                    };
                    if row(
                        ui,
                        t,
                        &system.theme(),
                        "System",
                        &note,
                        current == Choice::System,
                    )
                    .clicked()
                    {
                        pick = Some(Choice::System);
                    }
                    let (sep, _) = ui.allocate_exact_size(vec2(300.0, 9.0), Sense::hover());
                    p.hline(
                        sep.x_range().shrink(8.0),
                        sep.center().y,
                        Stroke::new(1.0, t.hl_med),
                    );
                    for palette in Palette::ALL {
                        let note = if palette.theme().dark {
                            "Dark"
                        } else {
                            "Light"
                        };
                        let on = current == Choice::Fixed(palette);
                        if row(ui, t, &palette.theme(), palette.label(), note, on).clicked() {
                            pick = Some(Choice::Fixed(palette));
                        }
                    }
                    let (sep, _) = ui.allocate_exact_size(vec2(300.0, 9.0), Sense::hover());
                    p.hline(sep.x_range().shrink(8.0), sep.center().y, Stroke::new(1.0, t.hl_med));
                    reports = soroi_desktop_report::rows(ui, t, &mut crash, 300.0);
                });
        });
    if let Some(c) = pick {
        app.settings.theme = c;
        app.save();
    }
    if reports.toggled {
        app.settings.crash_reports = crash;
        app.save();
    }
    if reports.report {
        app.bug.open();
        app.theme_menu = false;
    }
    let outside = ctx.input(|i| i.pointer.any_click())
        && ctx
            .input(|i| i.pointer.interact_pos())
            .is_some_and(|pos| !area.response.rect.contains(pos) && !anchor.contains(pos));
    if outside {
        app.theme_menu = false;
    }
}

fn row(
    ui: &mut Ui,
    t: &Theme,
    swatch: &Theme,
    label: &str,
    note: &str,
    on: bool,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(300.0, 40.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    if on {
        p.rect_filled(rect, CornerRadius::same(6), Theme::tint(t.iris, 0.12));
    } else if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(6), t.hl_med.gamma_multiply(0.7));
    }
    let chip = Rect::from_min_size(
        pos2(rect.min.x + 10.0, rect.center().y - 11.0),
        vec2(40.0, 22.0),
    );
    p.rect(
        chip,
        CornerRadius::same(6),
        swatch.base,
        Stroke::new(1.0, t.hl_med),
        StrokeKind::Inside,
    );
    for (i, c) in [swatch.iris, swatch.foam, swatch.love]
        .into_iter()
        .enumerate()
    {
        p.circle_filled(
            pos2(chip.min.x + 10.0 + i as f32 * 10.0, chip.center().y),
            3.5,
            c,
        );
    }
    let name_c = if on { t.iris } else { t.text };
    let r = parts::text(
        p,
        pos2(chip.max.x + 12.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        W::SemiBold,
        13.0,
        name_c,
    );
    parts::text(
        p,
        pos2(r.max.x + 8.0, rect.center().y + 0.5),
        Align2::LEFT_CENTER,
        note,
        W::Medium,
        11.0,
        t.muted,
    );
    if on {
        parts::icon(
            p,
            pos2(rect.max.x - 16.0, rect.center().y),
            Icon::Check,
            14.0,
            t.iris,
        );
    }
    resp
}

/// Saves one frame to a PNG and closes, once the image and the filmstrip have loaded.
pub fn screenshot(app: &mut App, ctx: &egui::Context) {
    let loaded = app
        .current()
        .is_none_or(|p| app.loader.get(p).is_some() || app.loader.error(p).is_some());
    let frame = app.frame;
    let Some(shot) = &mut app.shot else { return };
    ctx.request_repaint();
    ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
    shot.frames += 1;
    let menu = if shot.frames == 4 {
        shot.menu.clone()
    } else {
        None
    };
    if loaded && let (Some(z), Some(f)) = (shot.zoom.take(), frame) {
        app.view.set_zoom(&f, z, f.area.center());
    }
    let Some(shot) = &mut app.shot else { return };
    let ready = loaded && shot.frames >= 30 && shot.started.elapsed() > Duration::from_millis(1500);
    if !shot.requested && (ready || shot.started.elapsed() > Duration::from_secs(10)) {
        let slot = shot.image.clone();
        ctx.request_screenshot(move |img| {
            if let Ok(mut s) = slot.lock() {
                *s = Some(img);
            }
        });
        shot.requested = true;
    }
    let image = shot.image.lock().ok().and_then(|mut s| s.take());
    if let Some(img) = image {
        match save_png(&shot.path, &img) {
            Ok(()) => eprintln!("saved {}", shot.path.display()),
            Err(e) => eprintln!("screenshot failed: {e}"),
        }
        ctx.send_viewport_cmd(ViewportCommand::Close);
    } else if shot.started.elapsed() > Duration::from_secs(30) {
        eprintln!("screenshot timed out");
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }
    match menu.as_deref() {
        Some("theme") => app.theme_menu = true,
        Some("image") => app.image_menu = 1,
        _ => {}
    }
}

fn save_png(path: &std::path::Path, img: &ColorImage) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let [w, h] = img.size;
    let bytes: Vec<u8> = img
        .pixels
        .iter()
        .flat_map(|c| c.to_srgba_unmultiplied())
        .collect();
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&bytes).map_err(|e| e.to_string())
}
