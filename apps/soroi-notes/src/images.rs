//! Images of the open pages as textures. The editor asks for a size before the image loads,
//! so the row height jumps only once, when the image arrives.

use std::collections::HashMap;

use eframe::egui::{self, ColorImage, CornerRadius, Rect, TextureHandle, TextureOptions, Vec2, vec2};

use crate::theme::{Theme, W, parts};

const MAX_HEIGHT: f32 = 460.0;
const PLACEHOLDER: f32 = 140.0;
const FAILED: f32 = 44.0;

pub enum State {
    Loading,
    Ready(TextureHandle),
    Failed(String),
}

#[derive(Default)]
pub struct Images {
    map: HashMap<String, State>,
}

/// Placeholder sources for uploads in progress: `upload:<ticket>`.
pub fn is_upload(src: &str) -> bool {
    src.starts_with("upload:")
}

impl Images {
    /// True when the caller should start loading `src`.
    pub fn want(&mut self, src: &str) -> bool {
        if is_upload(src) || self.map.contains_key(src) {
            return false;
        }
        self.map.insert(src.to_string(), State::Loading);
        true
    }

    pub fn put(&mut self, ctx: &egui::Context, src: String, result: Result<ColorImage, String>) {
        let state = match result {
            Ok(img) => State::Ready(ctx.load_texture(&src, img, TextureOptions::LINEAR)),
            Err(e) => State::Failed(e),
        };
        self.map.insert(src, state);
    }

    /// The drawn size at `width`: never wider than the image, never taller than 460 px.
    pub fn size(&self, src: &str, width: f32) -> Vec2 {
        match self.map.get(src) {
            Some(State::Ready(tex)) => {
                let s = tex.size_vec2();
                let mut w = s.x.min(width);
                let mut h = s.y * w / s.x.max(1.0);
                if h > MAX_HEIGHT {
                    w *= MAX_HEIGHT / h;
                    h = MAX_HEIGHT;
                }
                vec2(w, h)
            }
            Some(State::Failed(_)) => vec2(width.min(420.0), FAILED),
            _ => vec2(width.min(420.0), PLACEHOLDER),
        }
    }

    pub fn paint(&self, ui: &egui::Ui, t: &Theme, src: &str, rect: Rect) {
        let p = ui.painter();
        match self.map.get(src) {
            Some(State::Ready(tex)) => {
                egui::Image::new((tex.id(), rect.size())).corner_radius(8).paint_at(ui, rect);
            }
            Some(State::Failed(e)) => {
                p.rect_filled(rect, CornerRadius::same(8), Theme::tint(t.love, 0.12));
                parts::text(
                    p,
                    rect.left_center() + vec2(14.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    e,
                    W::Medium,
                    12.5,
                    t.readable(t.love, t.surface),
                );
            }
            _ => {
                p.rect_filled(rect, CornerRadius::same(8), t.overlay);
                let label = if is_upload(src) { "Uploading image…" } else { "Loading image…" };
                parts::text(p, rect.center(), egui::Align2::CENTER_CENTER, label, W::Medium, 12.5, t.subtle);
            }
        }
    }
}
