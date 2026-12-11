//! Things that float over the page: the toast, the drop hint and screenshots for tests.

use std::time::Duration;

use eframe::egui::{self, Align2, Color32, ColorImage, CornerRadius, Id, Margin, Order, ViewportCommand, pos2};

use crate::app::App;
use crate::theme::parts;
use crate::theme::{self, Theme, W};

pub fn toast(app: &mut App, ctx: &egui::Context, t: &Theme) {
    drop_hint(app, ctx, t);
    let Some(toast) = &app.toast else { return };
    let life = if toast.error { 6 + toast.text.len() as u64 / 25 } else { 2 };
    if toast.at.elapsed() > Duration::from_secs(life) {
        app.toast = None;
        return;
    }
    ctx.request_repaint_after(Duration::from_millis(250));
    let screen = ctx.content_rect();
    let top = if app.fullscreen { 24.0 } else { 64.0 };
    egui::Area::new(Id::unique("toast"))
        .order(Order::Foreground)
        .pivot(Align2::CENTER_TOP)
        .fixed_pos(pos2(screen.center().x, screen.top() + top))
        .interactable(false)
        .show(ctx, |ui| {
            parts::float_frame(t).inner_margin(Margin::symmetric(14, 9)).show(ui, |ui| {
                let c = if toast.error { t.readable(t.love, t.overlay) } else { t.text };
                ui.add(
                    egui::Label::new(egui::RichText::new(&toast.text).font(theme::font(W::Medium, 13.0)).color(c))
                        .extend(),
                );
            });
        });
}

/// Over a playing video, says what a drop does.
fn drop_hint(app: &App, ctx: &egui::Context, t: &Theme) {
    let files: Vec<std::path::PathBuf> =
        ctx.input(|i| i.raw.hovered_files.iter().filter_map(|f| f.path.clone()).collect());
    if files.is_empty() || app.loaded.is_none() {
        return;
    }
    let subs = !files.is_empty() && files.iter().all(|f| crate::playlist::is_sub(f));
    let screen = ctx.content_rect();
    let p = ctx.layer_painter(egui::LayerId::new(Order::Foreground, Id::unique("drop")));
    p.rect_filled(screen, CornerRadius::ZERO, Color32::from_black_alpha(170));
    let text = if subs { "Drop to add the subtitles" } else { "Drop to play" };
    parts::text(&p, screen.center(), Align2::CENTER_CENTER, text, W::SemiBold, 18.0, t.text);
}

pub fn screenshot(app: &mut App, ctx: &egui::Context) {
    let loaded = app.loaded.is_some();
    let Some(shot) = &mut app.shot else { return };
    ctx.request_repaint();
    ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
    shot.frames += 1;
    let settled = match (&app.player, loaded) {
        (Some(p), true) => {
            let at_spot = shot.at.is_none_or(|a| (p.status.pos - a).abs() < 1.0);
            p.status.dur > 0.0 && !p.status.buffering && at_spot
        }
        _ => true,
    };
    if settled && shot.settled.is_none() {
        shot.settled = Some(std::time::Instant::now());
    }
    if !settled {
        shot.settled = None;
    }
    // Hover previews come from ffmpeg, so they get more time.
    let wait = if shot.hover.is_some() { 2500 } else { 1200 };
    let ready = shot.frames >= 30 && shot.settled.is_some_and(|s| s.elapsed() > Duration::from_millis(wait));
    if !shot.requested && (ready || shot.started.elapsed() > Duration::from_secs(20)) {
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
    } else if shot.started.elapsed() > Duration::from_secs(40) {
        eprintln!("screenshot timed out");
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }
}

fn save_png(path: &std::path::Path, img: &ColorImage) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let [w, h] = img.size;
    let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&bytes).map_err(|e| e.to_string())
}
