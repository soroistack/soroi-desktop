//! The 269 terminal colors: 16 ANSI, the 256-color cube and grays, then foreground, background,
//! cursor and the dim variants, in `alacritty_terminal`'s order.

use alacritty_terminal::term::color::{COUNT, Colors};
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};

use crate::config::Config;
use crate::theme::Theme;

#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub c: [[u8; 3]; COUNT],
    pub cursor_text: Option<[u8; 3]>,
    pub sel_fg: Option<[u8; 3]>,
    pub sel_bg: [u8; 3],
    pub url: [u8; 3],
}

fn rgb(c: crate::theme::Color32) -> [u8; 3] {
    [c.r(), c.g(), c.b()]
}

pub fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let f = |x: u8, y: u8| {
        (x as f32 + (y as f32 - x as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    [f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2])]
}

impl Palette {
    pub fn new(t: &Theme, cfg: &Config) -> Palette {
        let mut c = [[0u8; 3]; COUNT];
        // Rosé Pine's own terminal mapping. The other palettes map their colors onto these tokens.
        let ansi = [
            t.overlay, t.love, t.pine, t.gold, t.foam, t.iris, t.rose, t.text,
        ];
        for (i, col) in ansi.iter().enumerate() {
            c[i] = rgb(*col);
            c[i + 8] = rgb(*col);
        }
        c[8] = rgb(t.muted);
        c[NamedColor::Foreground as usize] = rgb(t.text);
        c[NamedColor::Background as usize] = rgb(t.base);
        c[NamedColor::Cursor as usize] = rgb(t.hl_high);
        let mut p = Palette {
            c,
            cursor_text: Some(rgb(t.text)),
            sel_fg: None,
            sel_bg: rgb(t.hl_med),
            url: rgb(t.iris),
        };
        p.derive_256();
        for (k, v) in &cfg.colors {
            match k.as_str() {
                "foreground" => p.c[NamedColor::Foreground as usize] = *v,
                "background" => p.c[NamedColor::Background as usize] = *v,
                "cursor" => p.c[NamedColor::Cursor as usize] = *v,
                "cursor_text_color" => p.cursor_text = Some(*v),
                "selection_foreground" => p.sel_fg = Some(*v),
                "selection_background" => p.sel_bg = *v,
                "url_color" => p.url = *v,
                k => {
                    if let Some(n) = k
                        .strip_prefix("color")
                        .and_then(|n| n.parse::<usize>().ok())
                        && n < 256
                    {
                        p.c[n] = *v;
                    }
                }
            }
        }
        p.derive_dim();
        p
    }

    /// Builds the 256-color cube and grays from the theme instead of xterm's saturated values.
    /// Programs like ffmpeg pick cube colors when TERM has 256 colors, and they must match the theme.
    fn derive_256(&mut self) {
        let bg = self.bg();
        let fg = self.fg();
        let corner = [
            bg, self.c[1], self.c[2], self.c[3], self.c[4], self.c[5], self.c[6], fg,
        ];
        for i in 0..216 {
            let r = (i / 36) as f32 / 5.0;
            let g = ((i / 6) % 6) as f32 / 5.0;
            let b = (i % 6) as f32 / 5.0;
            let lerp_r = |lo: usize, hi: usize| mix(corner[lo], corner[hi], r);
            let c0 = mix(lerp_r(0, 1), lerp_r(2, 3), g);
            let c1 = mix(lerp_r(4, 5), lerp_r(6, 7), g);
            self.c[16 + i] = mix(c0, c1, b);
        }
        for i in 0..24 {
            self.c[232 + i] = mix(bg, fg, (i + 1) as f32 / 25.0);
        }
    }

    fn derive_dim(&mut self) {
        let bg = self.c[NamedColor::Background as usize];
        for i in 0..8 {
            self.c[NamedColor::DimBlack as usize + i] = mix(self.c[i], bg, 0.34);
        }
        let fg = self.c[NamedColor::Foreground as usize];
        self.c[NamedColor::BrightForeground as usize] = fg;
        self.c[NamedColor::DimForeground as usize] = mix(fg, bg, 0.34);
    }

    pub fn fg(&self) -> [u8; 3] {
        self.c[NamedColor::Foreground as usize]
    }

    pub fn bg(&self) -> [u8; 3] {
        self.c[NamedColor::Background as usize]
    }

    pub fn cursor(&self) -> [u8; 3] {
        self.c[NamedColor::Cursor as usize]
    }

    /// A color from a cell. The program's OSC 4/10/11 changes win over the palette.
    pub fn resolve(&self, color: Color, over: &Colors) -> [u8; 3] {
        match color {
            Color::Spec(Rgb { r, g, b }) => [r, g, b],
            Color::Indexed(i) => self.at(i as usize, over),
            Color::Named(n) => self.at(n as usize, over),
        }
    }

    pub fn at(&self, i: usize, over: &Colors) -> [u8; 3] {
        match over[i] {
            Some(Rgb { r, g, b }) => [r, g, b],
            None => self.c[i],
        }
    }
}

/// The dim variant of a color, for SGR 2.
pub fn dim(color: Color) -> Color {
    match color {
        Color::Named(n) => Color::Named(n.to_dim()),
        Color::Indexed(i) if i < 8 => Color::Named(NamedColor::from_index(i).to_dim()),
        other => other,
    }
}

trait FromIndex {
    fn from_index(i: u8) -> NamedColor;
}

impl FromIndex for NamedColor {
    fn from_index(i: u8) -> NamedColor {
        [
            NamedColor::Black,
            NamedColor::Red,
            NamedColor::Green,
            NamedColor::Yellow,
            NamedColor::Blue,
            NamedColor::Magenta,
            NamedColor::Cyan,
            NamedColor::White,
        ][i as usize & 7]
    }
}
