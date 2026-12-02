use std::cell::RefCell;
use std::collections::HashMap;
use std::process::Command;

use ab_glyph::{Font, FontArc, FontVec, GlyphId, PxScale, ScaleFont, VariableFont, point};
use tiny_skia::Pixmap;

use super::paint::{Rgba, blend_coverage};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    Medium,
    SemiBold,
    Bold,
}

const MEDIUM: &[u8] = include_bytes!("../../assets/fonts/AtkinsonHyperlegibleNext-Medium.ttf");
const SEMIBOLD: &[u8] = include_bytes!("../../assets/fonts/AtkinsonHyperlegibleNext-SemiBold.ttf");
const BOLD: &[u8] = include_bytes!("../../assets/fonts/AtkinsonHyperlegibleNext-Bold.ttf");

/// The faces of one family, or the bundled ones, plus system fonts for characters they lack (emoji, CJK, symbols).
pub struct Fonts {
    medium: FontArc,
    semibold: FontArc,
    bold: FontArc,
    fallbacks: RefCell<Vec<(String, FontArc)>>,
    by_char: RefCell<HashMap<char, Option<usize>>>,
}

impl Fonts {
    /// `family` is an installed font family. Without one, or when fontconfig cannot find it, the bundled faces are used.
    pub fn load(family: Option<&str>) -> Fonts {
        let f = |bytes, weight| {
            family
                .and_then(|name| system_face(name, weight))
                .unwrap_or_else(|| FontArc::try_from_slice(bytes).expect("bundled font is valid"))
        };
        Fonts {
            medium: f(MEDIUM, 500),
            semibold: f(SEMIBOLD, 600),
            bold: f(BOLD, 700),
            fallbacks: RefCell::new(Vec::new()),
            by_char: RefCell::new(HashMap::new()),
        }
    }

    fn face(&self, face: Face) -> &FontArc {
        match face {
            Face::Medium => &self.medium,
            Face::SemiBold => &self.semibold,
            Face::Bold => &self.bold,
        }
    }

    /// Asks fontconfig once per character for a font that has it.
    fn fallback(&self, c: char) -> Option<FontArc> {
        if let Some(found) = self.by_char.borrow().get(&c) {
            return found.map(|i| self.fallbacks.borrow()[i].1.clone());
        }
        let found = self.find_fallback(c);
        self.by_char.borrow_mut().insert(c, found);
        found.map(|i| self.fallbacks.borrow()[i].1.clone())
    }

    fn find_fallback(&self, c: char) -> Option<usize> {
        let pattern = format!("sans-serif:weight=semibold:charset={:x}", c as u32);
        let out = Command::new("fc-match").args(["-f", "%{file}", &pattern]).output().ok()?;
        let file = String::from_utf8(out.stdout).ok()?.trim().to_string();
        if let Some(i) = self.fallbacks.borrow().iter().position(|(f, _)| *f == file) {
            return has_glyph(&self.fallbacks.borrow()[i].1, c).then_some(i);
        }
        let font = FontVec::try_from_vec(std::fs::read(&file).ok()?).ok().map(FontArc::new)?;
        let ok = has_glyph(&font, c);
        let mut list = self.fallbacks.borrow_mut();
        list.push((file, font));
        ok.then_some(list.len() - 1)
    }
}

/// Asks fontconfig for one weight of a family. Returns None when it would substitute another family.
fn system_face(family: &str, weight: u16) -> Option<FontArc> {
    // fontconfig weights: medium 100, demibold 180, bold 200.
    let fc_weight = match weight {
        500 => "medium",
        600 => "semibold",
        _ => "bold",
    };
    let name = family.trim().replace('\\', r"\\").replace('-', r"\-").replace(':', r"\:").replace(',', r"\,");
    let pattern = format!("{name}:weight={fc_weight}");
    let out = Command::new("fc-match").args(["-f", "%{family}\n%{file}\n%{index}", &pattern]).output().ok()?;
    let text = String::from_utf8(out.stdout).ok()?;
    let mut lines = text.lines();
    let families = lines.next()?;
    if !families.split(',').any(|f| f.trim().eq_ignore_ascii_case(family.trim())) {
        return None;
    }
    let file = lines.next()?;
    // A variable font's index carries the named instance in the high 16 bits. The weight is set below instead.
    let index = lines.next().and_then(|i| i.parse::<u32>().ok()).unwrap_or(0) & 0xFFFF;
    let mut font = FontVec::try_from_vec_and_index(std::fs::read(file).ok()?, index).ok()?;
    // A variable font opens at its default weight. Static fonts ignore this.
    font.set_variation(b"wght", weight as f32);
    Some(FontArc::new(font))
}

fn has_glyph(font: &FontArc, c: char) -> bool {
    font.glyph_id(c).0 != 0
}

/// One line of text, laid out at a pixel size.
pub struct Line {
    glyphs: Vec<(FontArc, GlyphId, f32)>,
    px: f32,
    pub width: f32,
    pub ascent: f32,
    pub descent: f32,
}

impl Line {
    pub fn new(fonts: &Fonts, face: Face, px: f32, text: &str) -> Line {
        Line::build(fonts, face, px, text, false)
    }

    /// Digits all get the width of the widest one, so a ticking clock does not move what follows it.
    pub fn tabular(fonts: &Fonts, face: Face, px: f32, text: &str) -> Line {
        Line::build(fonts, face, px, text, true)
    }

    fn build(fonts: &Fonts, face: Face, px: f32, text: &str, tabular: bool) -> Line {
        let main = fonts.face(face);
        let scale = PxScale::from(px);
        let sf = main.as_scaled(scale);
        let digit_w = ('0'..='9').map(|d| sf.h_advance(sf.glyph_id(d))).fold(0.0, f32::max);
        let mut glyphs = Vec::new();
        let mut x = 0.0;
        let mut prev: Option<GlyphId> = None;
        for c in text.chars() {
            if c.is_control() {
                continue;
            }
            let id = main.glyph_id(c);
            let (font, id) = if id.0 == 0 && !c.is_whitespace() {
                match fonts.fallback(c) {
                    Some(f) => {
                        let id = f.glyph_id(c);
                        (f, id)
                    }
                    None => (main.clone(), id),
                }
            } else {
                (main.clone(), id)
            };
            let f = font.as_scaled(scale);
            let same_font = std::ptr::eq(font.font_data().as_ptr(), main.font_data().as_ptr());
            if let Some(p) = prev.filter(|_| same_font) {
                x += f.kern(p, id);
            }
            let adv = f.h_advance(id);
            if tabular && c.is_ascii_digit() {
                glyphs.push((font.clone(), id, x + (digit_w - adv) / 2.0));
                x += digit_w;
            } else {
                glyphs.push((font.clone(), id, x));
                x += adv;
            }
            prev = same_font.then_some(id);
        }
        Line { glyphs, px, width: x, ascent: sf.ascent(), descent: -sf.descent() }
    }

    /// Cuts the line to `max` pixels wide and adds an ellipsis.
    pub fn fit(fonts: &Fonts, face: Face, px: f32, text: &str, max: f32) -> Line {
        Line::fit_with(fonts, face, px, text, max, false)
    }

    pub fn fit_with(fonts: &Fonts, face: Face, px: f32, text: &str, max: f32, tabular: bool) -> Line {
        let make = |t: &str| Line::build(fonts, face, px, t, tabular);
        let line = make(text);
        if line.width <= max {
            return line;
        }
        let chars: Vec<char> = text.chars().collect();
        let (mut lo, mut hi) = (0, chars.len());
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            let s: String = chars[..mid].iter().collect::<String>().trim_end().to_string() + "…";
            if make(&s).width <= max {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        let s: String = chars[..lo].iter().collect::<String>().trim_end().to_string() + "…";
        make(&s)
    }

    pub fn height(&self) -> f32 {
        self.ascent + self.descent
    }

    /// Draws the line with its baseline at `baseline` and its left edge at `x`.
    pub fn draw(&self, pixmap: &mut Pixmap, x: f32, baseline: f32, color: Rgba) {
        let pad = 2usize;
        let w = self.width.ceil() as usize + pad * 2 + 2;
        let top = (baseline - self.ascent).floor();
        let h = self.height().ceil() as usize + pad * 2 + 2;
        let ox = x.floor();
        let mut cov = vec![0f32; w * h];
        let scale = PxScale::from(self.px);
        for (font, id, gx) in &self.glyphs {
            let g = id.with_scale_and_position(scale, point(x - ox + pad as f32 + gx, baseline - top + pad as f32));
            let Some(outline) = font.outline_glyph(g) else { continue };
            let b = outline.px_bounds();
            outline.draw(|px, py, c| {
                let px = b.min.x as i32 + px as i32;
                let py = b.min.y as i32 + py as i32;
                if px >= 0 && py >= 0 && (px as usize) < w && (py as usize) < h {
                    let v = &mut cov[py as usize * w + px as usize];
                    *v = (*v + c).min(1.0);
                }
            });
        }
        blend_coverage(pixmap, &cov, w, h, ox as i32 - pad as i32, top as i32 - pad as i32, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabular_digits_keep_the_width() {
        let f = Fonts::load(None);
        let a = Line::tabular(&f, Face::SemiBold, 14.0, "11:11:11");
        let b = Line::tabular(&f, Face::SemiBold, 14.0, "08:58:40");
        assert!((a.width - b.width).abs() < 0.01);
    }

    #[test]
    fn fit_adds_an_ellipsis_within_the_width() {
        let f = Fonts::load(None);
        let long = "A very long window title that never ends in a narrow bar";
        let l = Line::fit(&f, Face::Medium, 14.0, long, 120.0);
        assert!(l.width <= 120.0);
        assert!(l.width > 60.0);
    }
}
