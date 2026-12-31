use std::process::exit;
use std::time::{Duration, Instant};

use ab_glyph::FontArc;
use latch::auth::Outcome;
use latch::field::{Field, Key, View};
use latch::render::Colors;
use latch::render::paint::{Rgba, fill, rounded};
use latch::render::pill::{self, Look};
use latch::render::text::{Line, load_static};
use latch::settings::Settings;
use soroi_desktop_theme::{Theme, W, font_bytes};
use tiny_skia::Pixmap;

use crate::bus::Ask;

const CARD_W: f32 = 420.0;
const SHADOW: f32 = 28.0;
const INSET: f32 = 22.0;
const TEXT_W: f32 = CARD_W - INSET * 2.0;
const ICON: f32 = 42.0;
const MESSAGE_LH: f32 = 20.0;
const WHAT_LH: f32 = 18.0;
const FIELD_H: f32 = 48.0;
const NOTE_H: f32 = 34.0;
const BUTTON_H: f32 = 38.0;
const BUTTON_GAP: f32 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Button {
    Cancel,
    Confirm,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub field: View,
    pub hint: String,
    pub note: Option<String>,
    pub hover: [f32; 2],
}

pub struct Card {
    colors: Colors,
    regular: FontArc,
    bold: FontArc,
    message: Vec<Line>,
    what: Vec<Line>,
    asker: String,
    scale: f32,
    pub h: f32,
}

pub fn hint(ask: &Ask) -> String {
    if ask.own_password { "Password".into() } else { format!("Password of {}", ask.user) }
}

impl Card {
    pub fn new(ask: &Ask, theme: &Theme, scale: f32) -> Card {
        let regular = load_static(font_bytes(W::Medium));
        let bold = load_static(font_bytes(W::SemiBold));
        let message = wrap(&regular, 10.5 * scale, &ask.message, TEXT_W * scale, 4);
        let what = wrap(&regular, 9.5 * scale, &ask.what, TEXT_W * scale, 5);
        let mut card = Card {
            colors: Colors::of(theme),
            regular,
            bold,
            message,
            what,
            asker: ask.asker.as_ref().map_or("An app needs admin rights".into(), |a| format!("{a} needs admin rights")),
            scale,
            h: 0.0,
        };
        card.h = card.buttons_top() + BUTTON_H + INSET;
        card
    }

    fn what_top(&self) -> f32 {
        INSET + ICON + 16.0 + self.message.len() as f32 * MESSAGE_LH + 8.0
    }

    fn field_top(&self) -> f32 {
        self.what_top() + self.what.len() as f32 * WHAT_LH + 20.0
    }

    fn buttons_top(&self) -> f32 {
        self.field_top() + FIELD_H + NOTE_H
    }

    pub fn origin(&self, screen: (u32, u32)) -> (i32, i32) {
        let at = |full: u32, own: f32| ((full as f32 - own) / 2.0 - SHADOW).round() as i32;
        (at(screen.0, CARD_W), at(screen.1, self.h))
    }

    pub fn hit(&self, x: f32, y: f32) -> Option<Button> {
        let (x, y) = (x - SHADOW - INSET, y - SHADOW - self.buttons_top());
        let w = (TEXT_W - BUTTON_GAP) / 2.0;
        if !(0.0..BUTTON_H).contains(&y) {
            return None;
        }
        if (0.0..w).contains(&x) {
            return Some(Button::Cancel);
        }
        (w + BUTTON_GAP..TEXT_W).contains(&x).then_some(Button::Confirm)
    }

    pub fn draw(&self, look: &Shown) -> Pixmap {
        let (c, s) = (&self.colors, self.scale);
        let px = |v: f32| (v * s).ceil() as u32;
        let mut pm = Pixmap::new(px(CARD_W + SHADOW * 2.0), px(self.h + SHADOW * 2.0)).expect("card size");
        for i in 1..=12 {
            let g = i as f32 * 1.9;
            let r = (SHADOW - g, SHADOW - g + 4.0, CARD_W + g * 2.0, self.h + g * 2.0);
            shape(&mut pm, r, 16.0 + g, s, Rgba(0.0, 0.0, 0.0, 0.022));
        }
        shape(&mut pm, (SHADOW, SHADOW, CARD_W, self.h), 16.0, s, c.surface);

        let (x, y) = (SHADOW + INSET, SHADOW + INSET);
        shape(&mut pm, (x, y, ICON, ICON), 12.0, s, c.iris.alpha(0.18));
        pill::lock_icon(&mut pm, (x + ICON / 2.0) * s, (y + ICON / 2.0) * s, 1.35 * s, c.iris);
        let title = Line::new(&self.bold, 12.5 * s, "Password needed");
        let tx = x + ICON + 14.0;
        self.line(&mut pm, &self.bold, &title, (tx, y), 22.0, c.text);
        let asker = fit(&self.regular, 9.75 * s, &self.asker, (TEXT_W - ICON - 14.0) * s);
        self.line(&mut pm, &self.regular, &asker, (tx, y + 22.0), 20.0, c.muted);

        let mut ty = y + ICON + 16.0;
        for l in &self.message {
            self.line(&mut pm, &self.regular, l, (x, ty), MESSAGE_LH, c.text);
            ty += MESSAGE_LH;
        }
        let top = SHADOW + self.what_top();
        for (i, l) in self.what.iter().enumerate() {
            self.line(&mut pm, &self.regular, l, (x, top + i as f32 * WHAT_LH), WHAT_LH, c.muted);
        }

        let top = SHADOW + self.field_top();
        let face = c.overlay.mix(c.hl_high, 0.35);
        let face = match (look.field.failed, look.field.caps) {
            (true, _) => face.mix(c.love, 0.12),
            (_, true) => face.mix(c.gold, 0.14),
            _ => face,
        };
        let pill = Look {
            cx: x + TEXT_W / 2.0,
            cy: top + FIELD_H / 2.0,
            w: TEXT_W,
            h: FIELD_H,
            fill: face,
            border: None,
            hint: &look.hint,
        };
        pill::draw(&mut pm, c, &self.regular, &look.field, &pill, s);
        let note = look
            .field
            .message
            .as_ref()
            .map(|m| (m.as_str(), c.love))
            .or(look.field.caps.then_some(("Caps Lock is on", c.gold)))
            .or(look.note.as_ref().map(|n| (n.as_str(), c.muted)));
        if let Some((text, color)) = note {
            let l = fit(&self.regular, 9.5 * s, text, TEXT_W * s);
            let nx = x + (TEXT_W - l.width / s) / 2.0;
            self.line(&mut pm, &self.regular, &l, (nx, top + FIELD_H + 1.0), NOTE_H - 4.0, color);
        }

        let top = SHADOW + self.buttons_top();
        let w = (TEXT_W - BUTTON_GAP) / 2.0;
        let [cancel, confirm] = look.hover;
        for (bx, label, face, ink) in [
            (x, "Cancel", c.overlay.mix(c.hl_high, cancel * 0.6), c.text),
            (x + w + BUTTON_GAP, "Confirm", c.iris.mix(c.text, confirm * 0.25), c.on_iris),
        ] {
            shape(&mut pm, (bx, top, w, BUTTON_H), 10.0, s, face);
            let l = Line::new(&self.bold, 10.0 * s, label);
            self.line(&mut pm, &self.bold, &l, (bx + (w - l.width / s) / 2.0, top), BUTTON_H, ink);
        }
        pm
    }

    fn line(&self, pm: &mut Pixmap, font: &FontArc, l: &Line, (x, y): (f32, f32), lh: f32, color: Rgba) {
        let s = self.scale;
        l.draw(font, pm, x * s, y * s + (lh * s - l.height()) / 2.0, color, None);
    }
}

fn shape(pm: &mut Pixmap, (x, y, w, h): (f32, f32, f32, f32), r: f32, s: f32, color: Rgba) {
    if let Some(p) = rounded(x * s, y * s, w * s, h * s, r * s) {
        fill(pm, &p, color);
    }
}

fn fit(font: &FontArc, pt: f32, text: &str, max: f32) -> Line {
    wrap(font, pt, text, max, 1).pop().unwrap_or_else(|| Line::new(font, pt, ""))
}

fn wrap(font: &FontArc, pt: f32, text: &str, max: f32, lines: usize) -> Vec<Line> {
    let width = |s: &str| Line::new(font, pt, s).width;
    let mut rows = vec![String::new()];
    for word in text.split_whitespace() {
        let row = rows.last_mut().expect("never empty");
        let joined = if row.is_empty() { word.to_string() } else { format!("{row} {word}") };
        if width(&joined) <= max {
            *row = joined;
            continue;
        }
        if !row.is_empty() {
            rows.push(String::new());
        }
        for c in word.chars() {
            let row = rows.last_mut().expect("never empty");
            row.push(c);
            if width(row) > max {
                row.pop();
                rows.push(c.to_string());
            }
        }
        if rows.len() > lines {
            break;
        }
    }
    if rows.len() > lines {
        rows.truncate(lines);
        let last = rows.last_mut().expect("lines is not zero");
        while width(&format!("{last}…")) > max {
            last.pop();
        }
        last.push('…');
    }
    rows.iter().map(|r| Line::new(font, pt, r)).collect()
}

pub fn preview(args: &[String]) -> Result<(), String> {
    let Some(out) = args.first().filter(|a| !a.starts_with("--")) else {
        eprintln!("latch-agent: --preview needs a file name. See latch-agent --help.");
        exit(2);
    };
    let opt = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).map(String::as_str);
    let scale: f32 = opt("--scale").and_then(|s| s.parse().ok()).unwrap_or(1.0);
    let state = opt("--state").unwrap_or("typing");
    let ask = Ask {
        message: "Authentication is needed to change the power settings of this computer".into(),
        what: "/usr/bin/standby --apply-system cpu-watts=35 zram-tuned=true".into(),
        asker: Some("standby".into()),
        user: "root".into(),
        own_password: true,
    };
    let now = Instant::now();
    let mut field = Field::new(now);
    let mut at = now + Duration::from_secs(1);
    if state != "idle" {
        field.key(Key::Text("password".into()), now);
    }
    match state {
        "idle" | "typing" => {}
        "caps" => field.caps = true,
        "checking" => {
            field.key(Key::Submit, now);
            at = now + Duration::from_millis(300);
        }
        "failed" => {
            field.key(Key::Submit, now);
            field.finish(Outcome { ok: false, message: None }, now);
        }
        other => {
            eprintln!("latch-agent: unknown state {other}");
            exit(2);
        }
    }
    let look = Shown { field: field.view(at), hint: hint(&ask), note: None, hover: [0.0; 2] };
    let card = Card::new(&ask, &Settings::load().palette(), scale);
    card.draw(&look).save_png(out).map_err(|e| format!("cannot write {out}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_command_wraps_and_shows_that_it_is_cut() {
        let font = load_static(font_bytes(W::Medium));
        let long = format!("/usr/bin/env {} --flag", "x".repeat(400));
        let rows = wrap(&font, 9.5, &long, 200.0, 3);
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().all(|r| r.width <= 200.0));
        assert_eq!(wrap(&font, 9.5, "short text", 200.0, 3).len(), 1);
    }

    #[test]
    fn buttons_are_where_they_are_drawn() {
        let card = Card::new(&Ask { message: "m".into(), what: "w".into(), ..Ask::default() }, &Theme::MAIN, 1.0);
        let y = SHADOW + card.h - INSET - BUTTON_H / 2.0;
        assert_eq!(card.hit(SHADOW + INSET + 10.0, y), Some(Button::Cancel));
        assert_eq!(card.hit(SHADOW + CARD_W - INSET - 10.0, y), Some(Button::Confirm));
        assert_eq!(card.hit(SHADOW + CARD_W / 2.0, y), None);
        assert_eq!(card.hit(SHADOW + INSET + 10.0, SHADOW + 5.0), None);
    }
}
