//! Draws one notification card. Sizes are logical pixels times the scale.

use tiny_skia::Pixmap;

use super::core::Popup;
use super::paint::{self, Rgba, fill, rounded, stroke};
use super::text::{Face, Fonts, Line};
use crate::format;
use crate::model::Urgency;
use crate::theme::Theme;

pub const CARD_W: f32 = 384.0;
/// Room around a card for its shadow.
pub const SHADOW: f32 = 14.0;
pub const GAP: f32 = 10.0;
pub const MORE_H: f32 = 26.0;

const INSET: f32 = 14.0;
const ICON: f32 = 40.0;
const TEXT_X: f32 = INSET + ICON + 12.0;
const TEXT_W: f32 = CARD_W - TEXT_X - INSET;
const RADIUS: f32 = 12.0;
const APP_LH: f32 = 16.0;
const TITLE_LH: f32 = 20.0;
const BODY_LH: f32 = 18.0;
const BUTTON_H: f32 = 30.0;
const TITLE_LINES: usize = 2;
const BODY_LINES: usize = 4;

#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    Close,
    Button(String),
    /// Anywhere else on the card.
    Card,
}

/// A hit area in logical pixels from the card's top left corner.
#[derive(Clone, Debug)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub hit: Hit,
}

impl Area {
    fn has(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

pub struct Card {
    /// The card with its shadow: `SHADOW` pixels of it on each side.
    pub pix: Pixmap,
    pub h: f32,
    areas: Vec<Area>,
}

impl Card {
    /// What is at this point of the card, in logical pixels from its top left corner.
    pub fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        if x < 0.0 || y < 0.0 || x >= CARD_W || y >= self.h {
            return None;
        }
        Some(self.areas.iter().find(|a| a.has(x, y)).map_or(Hit::Card, |a| a.hit.clone()))
    }
}

/// Breaks text into lines of at most `max` pixels. Text after `lines` lines ends in an ellipsis.
pub fn wrap(fonts: &Fonts, face: Face, px: f32, text: &str, max: f32, lines: usize) -> Vec<Line> {
    let width = |s: &str| Line::new(fonts, face, px, s).width;
    let mut rows: Vec<String> = Vec::new();
    // One row more than fits tells that the last one needs the ellipsis.
    'paragraphs: for para in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let mut row = String::new();
        for word in para.split_whitespace() {
            let joined = if row.is_empty() { word.to_string() } else { format!("{row} {word}") };
            if width(&joined) <= max {
                row = joined;
                continue;
            }
            if !row.is_empty() {
                rows.push(std::mem::take(&mut row));
            }
            // A word wider than the card, like a URL, breaks anywhere.
            for c in word.chars() {
                row.push(c);
                if row.chars().count() > 1 && width(&row) > max {
                    row.pop();
                    rows.push(std::mem::replace(&mut row, c.to_string()));
                }
                if rows.len() > lines {
                    break 'paragraphs;
                }
            }
        }
        rows.push(row);
        if rows.len() > lines {
            break;
        }
    }
    if rows.len() > lines {
        rows.truncate(lines);
        if let Some(last) = rows.last_mut() {
            while !last.is_empty() && width(&format!("{last}…")) > max {
                last.pop();
            }
            *last = format!("{}…", last.trim_end());
        }
    }
    rows.iter().map(|r| Line::new(fonts, face, px, r)).collect()
}

pub struct Painter {
    pub fonts: Fonts,
    pub theme: Theme,
}

impl Painter {
    pub fn new(theme: Theme) -> Painter {
        Painter { fonts: Fonts::load(), theme }
    }

    fn tile_color(&self, app: &str) -> eframe::egui::Color32 {
        let t = &self.theme;
        let colors = [t.iris, t.foam, t.rose, t.gold, t.pine, t.love];
        colors[format::hash(app) as usize % colors.len()]
    }

    /// `hover` is what the pointer is on, and `None` when it is not on this card.
    pub fn card(&self, p: &Popup, hover: Option<&Hit>, s: f32) -> Option<Card> {
        let t = &self.theme;
        let n = &p.note;
        let critical = n.urgency == Urgency::Critical;
        let title = wrap(&self.fonts, Face::SemiBold, 14.5 * s, &n.summary, TEXT_W * s, TITLE_LINES);
        let body = wrap(&self.fonts, Face::Medium, 13.0 * s, &n.body, TEXT_W * s, BODY_LINES);
        let buttons: Vec<&(String, String)> = p.buttons().take(3).collect();

        let mut h = APP_LH + 2.0 + title.len() as f32 * TITLE_LH;
        if !body.is_empty() {
            h += 2.0 + body.len() as f32 * BODY_LH;
        }
        if p.value.is_some() {
            h += 16.0;
        }
        let h = h.max(ICON) + if buttons.is_empty() { 0.0 } else { 12.0 + BUTTON_H } + INSET * 2.0;

        let px = |v: f32| (v * s).ceil() as u32;
        let mut pix = Pixmap::new(px(CARD_W + SHADOW * 2.0), px(h + SHADOW * 2.0))?;
        let o = SHADOW * s;
        let shade = if t.dark { 0.03 } else { 0.008 };
        for i in 1..=6 {
            let g = i as f32 * 1.6 * s;
            let (w, hh) = (CARD_W * s + g * 2.0, h * s + g * 2.0);
            if let Some(r) = rounded(o - g, o - g + 2.0 * s, w, hh, RADIUS * s + g) {
                fill(&mut pix, &r, Rgba(0.0, 0.0, 0.0, shade));
            }
        }
        // The card covers its own shadow, so the fill is opaque.
        let bg = Rgba::of(t.surface);
        let edge = if critical { Rgba::of(t.love) } else { Rgba::of(t.hl_high).mix(Rgba::of(t.hl_med), 0.5) };
        let r = rounded(o, o, CARD_W * s, h * s, RADIUS * s)?;
        fill(&mut pix, &r, bg);
        let r = rounded(o + s * 0.5, o + s * 0.5, (CARD_W - 1.0) * s, (h - 1.0) * s, (RADIUS - 0.5) * s)?;
        stroke(&mut pix, &r, s, edge);

        let at = |x: f32, y: f32| (o + x * s, o + y * s);
        let (ix, iy) = at(INSET, INSET);
        match &p.icon {
            Some(i) => paint::image(&mut pix, &i.rgba, i.width, i.height, ix, iy, ICON * s),
            None => {
                let c = if critical { t.love } else { self.tile_color(&n.app) };
                let r = rounded(ix, iy, ICON * s, ICON * s, ICON * 0.28 * s)?;
                fill(&mut pix, &r, Rgba::of(c).alpha(0.18));
                let l = Line::new(&self.fonts, Face::Bold, ICON * 0.46 * s, &format::initial(&n.app));
                let base = iy + ICON * s / 2.0 + (l.ascent - l.descent) / 2.0;
                let ink = Rgba::of(t.readable(c, t.surface));
                l.draw(&mut pix, ix + (ICON * s - l.width) / 2.0, base, ink);
            }
        }

        let mut areas = Vec::new();
        let mut y = INSET;
        let draw = |pix: &mut Pixmap, l: &Line, x: f32, y: f32, lh: f32, c: Rgba| {
            let (bx, by) = at(x, y);
            l.draw(pix, bx, by + (lh * s - l.height()) / 2.0 + l.ascent, c);
        };
        let app_w = TEXT_W - 24.0;
        let app = if n.app.is_empty() { "Unknown app" } else { &n.app };
        let app = Line::fit(&self.fonts, Face::SemiBold, 11.5 * s, app, app_w * s);
        let app_ink = if critical { t.readable(t.love, t.surface) } else { t.muted };
        draw(&mut pix, &app, TEXT_X, y, APP_LH, Rgba::of(app_ink));
        y += APP_LH + 2.0;
        for l in &title {
            draw(&mut pix, l, TEXT_X, y, TITLE_LH, Rgba::of(t.text));
            y += TITLE_LH;
        }
        if !body.is_empty() {
            y += 2.0;
            for l in &body {
                draw(&mut pix, l, TEXT_X, y, BODY_LH, Rgba::of(t.subtle));
                y += BODY_LH;
            }
        }
        if let Some(v) = p.value {
            let label = Line::tabular(&self.fonts, Face::SemiBold, 11.5 * s, &format!("{v}%"));
            let label_w = 36.0;
            let bar_w = TEXT_W - label_w - 8.0;
            let (bx, by) = at(TEXT_X, y + 7.0);
            let track = rounded(bx, by, bar_w * s, 5.0 * s, 2.5 * s)?;
            fill(&mut pix, &track, Rgba::of(t.hl_med));
            if v > 0 {
                let on = rounded(bx, by, (bar_w * v as f32 / 100.0).max(5.0) * s, 5.0 * s, 2.5 * s)?;
                fill(&mut pix, &on, Rgba::of(if critical { t.love } else { t.iris }));
            }
            let lx = TEXT_X + TEXT_W - label.width / s;
            draw(&mut pix, &label, lx, y + 1.5, 16.0, Rgba::of(t.subtle));
        }
        if !buttons.is_empty() {
            let n = buttons.len() as f32;
            let gap = 8.0;
            let full = CARD_W - INSET * 2.0;
            let w = (full - gap * (n - 1.0)) / n;
            let top = h - INSET - BUTTON_H;
            for (i, (key, label)) in buttons.into_iter().enumerate() {
                let x = INSET + i as f32 * (w + gap);
                let on = matches!(hover, Some(Hit::Button(k)) if k == key);
                let (bx, by) = at(x, top);
                let r = rounded(bx, by, w * s, BUTTON_H * s, 8.0 * s)?;
                let face = Rgba::of(t.overlay);
                fill(&mut pix, &r, if on { face.mix(Rgba::of(t.iris), 0.28) } else { face });
                let l = Line::fit(&self.fonts, Face::SemiBold, 12.5 * s, label, (w - 16.0) * s);
                draw(&mut pix, &l, x + (w - l.width / s) / 2.0, top, BUTTON_H, Rgba::of(t.text));
                areas.push(Area { x, y: top, w, h: BUTTON_H, hit: Hit::Button(key.clone()) });
            }
        }
        if hover.is_some() {
            let d = 24.0;
            let (x, y) = (CARD_W - d - 8.0, 8.0);
            let (bx, by) = at(x, y);
            if hover == Some(&Hit::Close) {
                let r = rounded(bx, by, d * s, d * s, 7.0 * s)?;
                fill(&mut pix, &r, Rgba::of(t.overlay));
            }
            let ink = Rgba::of(if hover == Some(&Hit::Close) { t.text } else { t.subtle });
            let (cx, cy, a) = (bx + d * s / 2.0, by + d * s / 2.0, 4.0 * s);
            let mut b = tiny_skia::PathBuilder::new();
            b.move_to(cx - a, cy - a);
            b.line_to(cx + a, cy + a);
            b.move_to(cx + a, cy - a);
            b.line_to(cx - a, cy + a);
            stroke(&mut pix, &b.finish()?, 1.6 * s, ink);
            areas.push(Area { x, y, w: d, h: d, hit: Hit::Close });
        }
        Some(Card { pix, h, areas })
    }

    /// The label under the stack when more popups wait than fit.
    pub fn more(&self, pix: &mut Pixmap, n: usize, x: f32, y: f32, s: f32) {
        let t = &self.theme;
        let l = Line::new(&self.fonts, Face::SemiBold, 12.0 * s, &format!("+{n} more"));
        let w = l.width / s + 24.0;
        let x = x + (CARD_W - w) / 2.0;
        if let Some(r) = rounded(x * s, y * s, w * s, MORE_H * s, MORE_H / 2.0 * s) {
            fill(pix, &r, Rgba::of(t.surface));
            stroke(pix, &r, s, Rgba::of(t.hl_med));
        }
        let base = y * s + (MORE_H * s - l.height()) / 2.0 + l.ascent;
        l.draw(pix, (x + 12.0) * s, base, Rgba::of(t.subtle));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_and_cuts() {
        let f = Fonts::load();
        let long =
            "Bring the onboarding flow and the notes from last week, then we decide what goes into the next release";
        let rows = wrap(&f, Face::Medium, 13.0, long, 200.0, 3);
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().all(|l| l.width <= 200.0));
        assert_eq!(wrap(&f, Face::Medium, 13.0, "a\n\nb", 200.0, 4).len(), 2);
        assert!(wrap(&f, Face::Medium, 13.0, "", 200.0, 4).is_empty());
        let url = "https://example.com/".to_string() + &"x".repeat(200);
        let rows = wrap(&f, Face::Medium, 13.0, &url, 200.0, 2);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|l| l.width <= 200.0));
    }
}
