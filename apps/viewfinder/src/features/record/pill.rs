//! The look of the recording controls: one small bar with the time and the buttons. No Wayland here.

use eframe::egui::Color32;
use resvg::{tiny_skia, usvg};

use super::place::Area;
use crate::theme::{Theme, W, font_bytes};

pub const H: i32 = 48;
/// Room around the pill for its shadow.
pub const SHADOW: i32 = 20;
const PAD: i32 = 6;
const BUTTON: i32 = H - 2 * PAD;
const SPACE: i32 = 4;
const TIME_W: i32 = 92;
/// Between the recorded area and the line of the frame. Scaled screens blur the line by up to one pixel.
const FRAME_GAP: i32 = 2;
const FRAME_LINE: i32 = 2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    /// Before a recording that the pill would show up in.
    Intro,
    Recording {
        seconds: u64,
    },
    Confirm,
    Saving,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    Stop,
    Discard,
    ReallyDiscard,
    Keep,
}

pub struct Pill {
    pub theme: Theme,
    /// The stop key as the user reads it, such as `Super Esc`.
    pub key: Option<String>,
    options: usvg::Options<'static>,
}

struct Button {
    hit: Hit,
    x: i32,
    w: i32,
}

impl Pill {
    pub fn new(theme: Theme, key: Option<String>) -> Pill {
        let mut options = usvg::Options::default();
        for w in [W::Medium, W::SemiBold] {
            options.fontdb_mut().load_font_data(font_bytes(w).to_vec());
        }
        Pill {
            theme,
            key,
            options,
        }
    }

    fn stop_w(&self) -> i32 {
        match &self.key {
            // A rough width is enough here. The hint starts at a fixed place.
            Some(k) => 82 + (k.chars().count() as f32 * 6.6).ceil() as i32,
            // The question before a discard needs as much room as the hint.
            None => 144,
        }
    }

    pub fn width(&self) -> i32 {
        TIME_W + self.stop_w() + SPACE + BUTTON + PAD
    }

    fn buttons(&self, state: State) -> Vec<Button> {
        let row = |list: &[(Hit, i32)]| {
            let mut right = self.width() - PAD;
            let mut out = Vec::new();
            for &(hit, w) in list.iter().rev() {
                out.push(Button {
                    hit,
                    x: right - w,
                    w,
                });
                right -= w + SPACE;
            }
            out
        };
        match state {
            State::Recording { .. } => row(&[(Hit::Stop, self.stop_w()), (Hit::Discard, BUTTON)]),
            State::Confirm => row(&[(Hit::ReallyDiscard, 80), (Hit::Keep, 60)]),
            State::Intro | State::Saving => Vec::new(),
        }
    }

    /// The button at a point of the pill.
    pub fn hit(&self, state: State, x: f64, y: f64) -> Option<Hit> {
        let inside = |v: f64, from: i32, len: i32| v >= from as f64 && v < (from + len) as f64;
        self.buttons(state)
            .iter()
            .find(|b| inside(x, b.x, b.w) && inside(y, PAD, BUTTON))
            .map(|b| b.hit)
    }

    /// Draws the pill at `x`, `y` of a `w` by `h` surface.
    pub fn draw(
        &self,
        state: State,
        hover: Option<Hit>,
        (x, y): (i32, i32),
        (w, h): (u32, u32),
        scale: u32,
    ) -> Option<tiny_skia::Pixmap> {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}"><g transform="translate({x} {y})">{}</g></svg>"#,
            self.svg(state, hover)
        );
        render(&svg, &self.options, w, h, scale)
    }

    fn svg(&self, state: State, hover: Option<Hit>) -> String {
        let t = &self.theme;
        let w = self.width();
        let mut s = format!(
            r#"<defs><filter id="s" x="-20%" y="-60%" width="140%" height="240%"><feGaussianBlur stdDeviation="7"/></filter></defs>
<rect x="2" y="5" width="{}" height="{H}" rx="14" fill="black" opacity="0.34" filter="url(#s)"/>
<rect x="0.5" y="0.5" width="{}" height="{}" rx="13.5" fill="{}" stroke="{}"/>"#,
            w - 4,
            w - 1,
            H - 1,
            hex(t.surface),
            hex(t.hl_med),
        );
        match state {
            State::Intro => {
                let (first, second) = match &self.key {
                    Some(k) => (
                        format!("Press {k} to stop"),
                        "or touch the bottom edge of the screen",
                    ),
                    None => (
                        "Touch the bottom edge to stop".to_string(),
                        "The controls hide while it records",
                    ),
                };
                s += &text(18, 21, 13.0, 600, t.text, &first);
                s += &text(18, 36, 11.0, 500, t.subtle, second);
            }
            State::Recording { seconds } => {
                let dot = if seconds.is_multiple_of(2) { 1.0 } else { 0.45 };
                s += &format!(
                    r#"<circle cx="22" cy="24" r="5" fill="{}" opacity="{dot}"/>"#,
                    hex(t.love)
                );
                s += &clock(seconds, t.text);
            }
            State::Confirm => s += &text(18, 29, 13.0, 600, t.text, "Discard video?"),
            State::Saving => s += &text(18, 29, 13.0, 600, t.text, "Saving the video"),
        }
        for b in self.buttons(state) {
            s += &self.button(&b, hover == Some(b.hit));
        }
        s
    }

    fn button(&self, b: &Button, hover: bool) -> String {
        let t = &self.theme;
        let strong = matches!(b.hit, Hit::Stop | Hit::ReallyDiscard);
        let (fill, ink) = match (strong, hover) {
            (true, false) => (t.love, on(t.love)),
            (true, true) => {
                let c = mix(t.love, t.text, 0.14);
                (c, on(c))
            }
            (false, false) => (t.overlay, t.text),
            (false, true) => (t.hl_med, t.text),
        };
        let mut s = format!(
            r#"<rect x="{}" y="{PAD}" width="{}" height="{BUTTON}" rx="9" fill="{}"/>"#,
            b.x,
            b.w,
            hex(fill)
        );
        let mid = b.x + b.w / 2;
        match b.hit {
            Hit::Stop => {
                let left = match &self.key {
                    Some(_) => b.x + 14,
                    None => mid - 25,
                };
                s += &format!(
                    r#"<rect x="{}" y="19" width="10" height="10" rx="2" fill="{}"/>"#,
                    left,
                    hex(ink)
                );
                s += &text(left + 18, 29, 13.0, 600, ink, "Stop");
                if let Some(k) = &self.key {
                    s += &text(left + 56, 28, 11.0, 500, mix(ink, fill, 0.28), k);
                }
            }
            Hit::Discard => {
                let c = if hover { t.love } else { t.subtle };
                s += &format!(
                    r#"<g transform="translate({} 16)" fill="none" stroke="{}" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M1.5 4h13M5.5 4V2.2c0-.4.3-.7.7-.7h3.6c.4 0 .7.3.7.7V4M3.2 4l.7 9.4c0 .6.5 1.1 1.1 1.1h6c.6 0 1.1-.5 1.1-1.1L12.8 4M6.6 7.2v4.2M9.4 7.2v4.2"/></g>"#,
                    mid - 8,
                    hex(c)
                );
            }
            Hit::ReallyDiscard => s += &middle(mid, ink, "Discard"),
            Hit::Keep => s += &middle(mid, ink, "Keep"),
        }
        s
    }
}

/// The line around the recorded area, on a `w` by `h` surface that covers the screen. `area` is relative to it.
pub fn draw_frame(
    theme: &Theme,
    area: &Area,
    (w, h): (u32, u32),
    scale: u32,
) -> Option<tiny_skia::Pixmap> {
    let out = FRAME_GAP as f32 + FRAME_LINE as f32 / 2.0;
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}"><rect x="{}" y="{}" width="{}" height="{}" rx="3" fill="none" stroke="{}" stroke-width="{FRAME_LINE}"/></svg>"#,
        area.x as f32 - out,
        area.y as f32 - out,
        area.w as f32 + 2.0 * out,
        area.h as f32 + 2.0 * out,
        hex(theme.love),
    );
    render(&svg, &usvg::Options::default(), w, h, scale)
}

fn render(
    svg: &str,
    options: &usvg::Options,
    w: u32,
    h: u32,
    scale: u32,
) -> Option<tiny_skia::Pixmap> {
    let tree = usvg::Tree::from_str(svg, options).ok()?;
    let mut pix = tiny_skia::Pixmap::new(w * scale, h * scale)?;
    let k = scale as f32;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(k, k),
        &mut pix.as_mut(),
    );
    Some(pix)
}

/// `0:07`, `12:30` or `1:02:03`. Each character gets its own cell, because Montserrat's digits differ in width.
fn clock(seconds: u64, color: Color32) -> String {
    let label = label(seconds);
    let (size, digit, colon) = if seconds < 3600 {
        (15.0, 9.8, 5.0)
    } else {
        (12.0, 7.8, 4.0)
    };
    let mut x = 35.0;
    let mut s = String::new();
    for c in label.chars() {
        let w = if c == ':' { colon } else { digit };
        s += &format!(
            r#"<text x="{}" y="29" font-family="Montserrat" font-size="{size}" font-weight="600" text-anchor="middle" fill="{}">{c}</text>"#,
            x + w / 2.0,
            hex(color)
        );
        x += w;
    }
    s
}

fn label(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

fn text(x: i32, y: i32, size: f32, weight: u32, color: Color32, s: &str) -> String {
    format!(
        r#"<text x="{x}" y="{y}" font-family="Montserrat" font-size="{size}" font-weight="{weight}" fill="{}">{s}</text>"#,
        hex(color)
    )
}

fn middle(x: i32, color: Color32, s: &str) -> String {
    format!(
        r#"<text x="{x}" y="29" font-family="Montserrat" font-size="13" font-weight="600" text-anchor="middle" fill="{}">{s}</text>"#,
        hex(color)
    )
}

fn hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// Black or white, whichever reads better on `c`.
fn on(c: Color32) -> Color32 {
    let luma = 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
    if luma > 140.0 {
        Color32::from_rgb(24, 20, 30)
    } else {
        Color32::WHITE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pill(key: Option<&str>) -> Pill {
        Pill::new(Theme::MAIN, key.map(String::from))
    }

    const REC: State = State::Recording { seconds: 3 };

    #[test]
    fn clock_labels() {
        assert_eq!(label(7), "0:07");
        assert_eq!(label(750), "12:30");
        assert_eq!(label(3723), "1:02:03");
    }

    #[test]
    fn buttons_stay_clear_of_the_text() {
        for p in [pill(None), pill(Some("Super Esc"))] {
            let first = |s| p.buttons(s).iter().map(|b| b.x).min().unwrap();
            assert!(first(REC) >= TIME_W);
            assert!(first(State::Confirm) >= 130);
        }
    }

    #[test]
    fn clicks_find_their_button() {
        let p = pill(Some("Super Esc"));
        for b in p.buttons(REC) {
            let mid = (b.x + b.w / 2) as f64;
            assert_eq!(p.hit(REC, mid, 24.0), Some(b.hit));
            assert_eq!(p.hit(REC, mid, 2.0), None);
        }
        assert_eq!(p.hit(REC, 20.0, 24.0), None);
        assert_eq!(p.hit(State::Saving, 200.0, 24.0), None);
    }

    #[test]
    fn the_trash_button_never_turns_into_discard() {
        // A double click on the trash must not delete the video.
        for p in [pill(None), pill(Some("Super Esc"))] {
            let trash = p.buttons(REC).into_iter().find(|b| b.hit == Hit::Discard);
            let b = trash.unwrap();
            for x in b.x..b.x + b.w {
                assert_ne!(
                    p.hit(State::Confirm, x as f64, 24.0),
                    Some(Hit::ReallyDiscard)
                );
            }
        }
    }

    #[test]
    fn the_frame_leaves_the_area_clear() {
        let area = Area {
            x: 20,
            y: 20,
            w: 60,
            h: 40,
        };
        let pix = draw_frame(&Theme::MAIN, &area, (100, 80), 1).unwrap();
        for y in 0..80 {
            for x in 0..100 {
                let a = pix.pixel(x, y).unwrap().alpha();
                let near = (19..81).contains(&x) && (19..61).contains(&y);
                assert!(!(near && a > 0), "{x},{y}");
            }
        }
        assert!(pix.pixel(50, 17).unwrap().alpha() > 200);
    }
}
