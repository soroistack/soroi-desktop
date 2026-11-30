use std::path::PathBuf;
use std::process::Command;

use ab_glyph::{Font, FontArc, FontVec, GlyphId, PxScale, ScaleFont, point};

use super::blur;
use super::paint::{Rgba, blend_coverage};

/// Finds the font file for a fontconfig pattern, the way hyprlock's pango does.
pub fn load_system(pattern: &str) -> Option<FontArc> {
    let out = Command::new("fc-match").args(["-f", "%{file}", pattern]).output().ok()?;
    let path = PathBuf::from(String::from_utf8(out.stdout).ok()?.trim());
    let data = std::fs::read(path).ok()?;
    FontVec::try_from_vec(data).ok().map(FontArc::new)
}

pub fn load_static(bytes: &'static [u8]) -> FontArc {
    FontArc::try_from_slice(bytes).expect("bundled font is valid")
}

/// One line of text, laid out at a size in points (96 dpi, like pango).
pub struct Line {
    glyphs: Vec<(GlyphId, f32)>,
    scale: PxScale,
    pub width: f32,
    pub ascent: f32,
    pub descent: f32,
}

impl Line {
    pub fn new(font: &FontArc, pt: f32, text: &str) -> Line {
        let scale = font.pt_to_px_scale(pt).unwrap_or(PxScale::from(pt * 4.0 / 3.0));
        let f = font.as_scaled(scale);
        let mut glyphs = Vec::new();
        let mut x = 0.0;
        let mut prev: Option<GlyphId> = None;
        for c in text.chars() {
            let id = f.glyph_id(c);
            if let Some(p) = prev {
                x += f.kern(p, id);
            }
            glyphs.push((id, x));
            x += f.h_advance(id);
            prev = Some(id);
        }
        Line { glyphs, scale, width: x, ascent: f.ascent(), descent: -f.descent() }
    }

    pub fn height(&self) -> f32 {
        self.ascent + self.descent
    }

    /// Coverage of the line in a buffer with `pad` pixels on each side, baseline at pad + ascent.
    fn coverage(&self, font: &FontArc, pad: usize) -> (Vec<f32>, usize, usize) {
        let w = self.width.ceil() as usize + pad * 2;
        let h = self.height().ceil() as usize + pad * 2;
        let mut cov = vec![0f32; w * h];
        for &(id, x) in &self.glyphs {
            let g = id.with_scale_and_position(self.scale, point(pad as f32 + x, pad as f32 + self.ascent));
            let Some(outline) = font.outline_glyph(g) else { continue };
            let b = outline.px_bounds();
            outline.draw(|gx, gy, c| {
                let px = b.min.x as i32 + gx as i32;
                let py = b.min.y as i32 + gy as i32;
                if px >= 0 && py >= 0 && (px as usize) < w && (py as usize) < h {
                    let v = &mut cov[py as usize * w + px as usize];
                    *v = (*v + c).min(1.0);
                }
            });
        }
        (cov, w, h)
    }

    /// Draws the line with its top-left logical corner at (x, y).
    pub fn draw(
        &self,
        font: &FontArc,
        pixmap: &mut tiny_skia::Pixmap,
        x: f32,
        y: f32,
        color: Rgba,
        shadow: Option<Shadow>,
    ) {
        let pad = shadow.map_or(1, |s| s.radius * 3 + 2);
        let (cov, w, h) = self.coverage(font, pad);
        let ox = x.round() as i32 - pad as i32;
        let oy = y.round() as i32 - pad as i32;
        if let Some(s) = shadow {
            let mut soft = cov.clone();
            blur::gaussian(&mut soft, w, h, 1, s.radius);
            for v in &mut soft {
                *v = (*v * s.boost).min(1.0);
            }
            blend_coverage(pixmap, &soft, w, h, ox, oy, s.color);
        }
        blend_coverage(pixmap, &cov, w, h, ox, oy, color);
    }
}

/// A soft dark halo under text, like hyprlock's label shadow.
#[derive(Clone, Copy)]
pub struct Shadow {
    pub radius: usize,
    pub boost: f32,
    pub color: Rgba,
}
