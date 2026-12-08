//! Parts every window shares: the palette and the `--screenshot` test capture.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, ColorImage, ViewportCommand};

use crate::image::Image;
use crate::theme::{self, Choice, Palette, Theme};

pub struct Look {
    choice: Choice,
    system: Option<Palette>,
    applied: Option<Theme>,
}

impl Look {
    pub fn new(choice: Option<Choice>) -> Look {
        Look {
            choice: choice.unwrap_or(Choice::System),
            system: theme::detect_system(),
            applied: None,
        }
    }

    /// The current theme. Sets egui's visuals when it changes.
    pub fn apply(&mut self, ctx: &egui::Context) -> Theme {
        let palette = match self.choice {
            Choice::Fixed(p) => p,
            Choice::System => self.system.unwrap_or_else(|| match ctx.system_theme() {
                Some(egui::Theme::Light) => Palette::RosePineDawn,
                _ => Palette::RosePine,
            }),
        };
        let t = palette.theme();
        if self.applied != Some(t) {
            let v = t.visuals();
            ctx.set_visuals_of(egui::Theme::Dark, v.clone());
            ctx.set_visuals_of(egui::Theme::Light, v);
            self.applied = Some(t);
        }
        t
    }

    pub fn clear(&self) -> [f32; 4] {
        self.applied
            .unwrap_or(Theme::MAIN)
            .base
            .to_normalized_gamma_f32()
    }
}

pub fn native_options(viewport: egui::ViewportBuilder, test: bool) -> eframe::NativeOptions {
    let mut native = eframe::NativeOptions {
        viewport: crate::theme::window::viewport(viewport),
        ..Default::default()
    };
    if test {
        // Without vsync the app renders on a hidden workspace too.
        native.glow_options.vsync = false;
    }
    native
}

/// Saves the window as a PNG after it has settled, then closes it. For headless test runs.
pub struct Shot {
    path: PathBuf,
    frames: u32,
    requested: bool,
    slot: Arc<Mutex<Option<Arc<ColorImage>>>>,
    started: Instant,
}

impl Shot {
    pub fn new(path: Option<PathBuf>) -> Option<Shot> {
        path.map(|path| Shot {
            path,
            frames: 0,
            requested: false,
            slot: Arc::default(),
            started: Instant::now(),
        })
    }

    /// `ready` is true once the window shows what the test wants to see.
    pub fn tick(&mut self, ctx: &egui::Context, ready: bool) {
        ctx.request_repaint();
        ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        self.frames += 1;
        if !self.requested && ready && self.frames >= 10 {
            let slot = self.slot.clone();
            ctx.request_screenshot(move |img| {
                if let Ok(mut s) = slot.lock() {
                    *s = Some(img);
                }
            });
            self.requested = true;
        }
        let taken = self.slot.lock().ok().and_then(|mut s| s.take());
        if let Some(img) = taken {
            let out = Image {
                w: img.size[0] as u32,
                h: img.size[1] as u32,
                rgba: img
                    .pixels
                    .iter()
                    .flat_map(|c| c.to_srgba_unmultiplied())
                    .collect(),
            };
            match out.save_png(&self.path) {
                Ok(_) => eprintln!("saved {}", self.path.display()),
                Err(e) => eprintln!("screenshot failed: {e}"),
            }
            ctx.send_viewport_cmd(ViewportCommand::Close);
        } else if self.started.elapsed() > Duration::from_secs(30) {
            eprintln!("screenshot timed out");
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

pub fn texture(ctx: &egui::Context, name: &str, img: &Image) -> egui::TextureHandle {
    let color = ColorImage::from_rgba_unmultiplied([img.w as usize, img.h as usize], &img.rgba);
    ctx.load_texture(name, color, egui::TextureOptions::LINEAR)
}
