mod background;
mod blur;
pub mod paint;
pub mod pill;
pub mod text;

use std::collections::HashMap;

use ab_glyph::FontArc;
use image::RgbImage;
use soroi_desktop_theme::{Theme, W, font_bytes};
use tiny_skia::Pixmap;

use crate::layout::{CLOCK_BOTTOM, CLOCK_PT, CLOCK_RIGHT, QUOTE_BOTTOM, QUOTE_PT};
use crate::settings::Settings;
use paint::Rgba;
use text::{Line, Shadow};

pub use pill::render as field;

pub struct Colors {
    pub base: Rgba,
    pub surface: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
    pub hl_high: Rgba,
    pub rose: Rgba,
    pub love: Rgba,
    pub gold: Rgba,
    pub foam: Rgba,
    pub overlay: Rgba,
    pub iris: Rgba,
    pub on_iris: Rgba,
}

impl Colors {
    pub fn of(t: &Theme) -> Colors {
        Colors {
            base: Rgba::of(t.base),
            surface: Rgba::of(t.surface),
            text: Rgba::of(t.text),
            muted: Rgba::of(t.subtle),
            hl_high: Rgba::of(t.hl_high),
            rose: Rgba::of(t.rose),
            love: Rgba::of(t.love),
            gold: Rgba::of(t.gold),
            foam: Rgba::of(t.foam),
            overlay: Rgba::of(t.overlay),
            iris: Rgba::of(t.iris),
            on_iris: Rgba::of(t.on_accent(t.iris)),
        }
    }
}

/// Everything that a frame needs and that loads once: fonts, the wallpaper, colors and the quote.
pub struct Assets {
    pub colors: Colors,
    wallpaper: Option<RgbImage>,
    clock_font: FontArc,
    quote_font: FontArc,
    pub ui: FontArc,
    pub quote: Option<String>,
    /// Blurred backgrounds by screen size. Two screens of one size share one.
    backgrounds: HashMap<(u32, u32), Pixmap>,
}

/// A fontconfig pattern, or the bundled face when the pattern is empty or matches nothing.
fn font(pattern: &str, bundled: W) -> FontArc {
    (!pattern.is_empty())
        .then(|| text::load_system(pattern))
        .flatten()
        .unwrap_or_else(|| text::load_static(font_bytes(bundled)))
}

impl Assets {
    pub fn load(settings: &Settings, quote: Option<String>) -> Assets {
        let ui = text::load_static(font_bytes(W::Medium));
        let wallpaper = settings.wallpaper.as_ref().and_then(|p| match image::open(p) {
            Ok(img) => Some(img.to_rgb8()),
            Err(e) => {
                eprintln!("latch: cannot read wallpaper {}: {e}", p.display());
                None
            }
        });
        Assets {
            colors: Colors::of(&settings.palette()),
            wallpaper,
            clock_font: font(&settings.clock_font, W::SemiBold),
            quote_font: font(&settings.quote_font, W::Regular),
            ui,
            quote,
            backgrounds: HashMap::new(),
        }
    }

    /// The screen without the field: background, quote and clock. Size and scale are in buffer pixels.
    pub fn screen(&mut self, w: u32, h: u32, scale: f32, clock: &str) -> Pixmap {
        let (wallpaper, fallback) = (self.wallpaper.as_ref(), self.colors.base);
        let mut pm =
            self.backgrounds.entry((w, h)).or_insert_with(|| background::render(wallpaper, fallback, w, h)).clone();
        let shadow = Shadow { radius: (5.0 * scale) as usize, boost: 1.2, color: Rgba(0.0, 0.0, 0.0, 0.55) };

        if let Some(q) = &self.quote {
            let line = Line::new(&self.quote_font, QUOTE_PT * scale, q);
            let y = h as f32 - QUOTE_BOTTOM * scale - line.height();
            line.draw(&self.quote_font, &mut pm, (w as f32 - line.width) / 2.0, y, self.colors.text, Some(shadow));
        }

        let line = Line::new(&self.clock_font, CLOCK_PT * scale, clock);
        let x = w as f32 - CLOCK_RIGHT * scale - line.width;
        let y = h as f32 - CLOCK_BOTTOM * scale - line.height();
        line.draw(&self.clock_font, &mut pm, x, y, self.colors.text, Some(shadow));
        pm
    }
}
