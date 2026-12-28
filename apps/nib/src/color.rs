//! Colours and styles of text.

use eframe::egui::Color32;
use soroi_desktop_theme::Palette;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Rgb(pub u8, pub u8, pub u8);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Style {
    pub fg: Option<Rgb>,
    pub bg: Option<Rgb>,
    /// The colour of the underline.
    pub sp: Option<Rgb>,
    pub attrs: u8,
}

pub const BOLD: u8 = 1;
pub const ITALIC: u8 = 2;
pub const UNDERLINE: u8 = 4;
pub const UNDERCURL: u8 = 8;
pub const STRIKE: u8 = 16;

impl Style {
    pub const fn fg(c: Rgb) -> Style {
        Style { fg: Some(c), bg: None, sp: None, attrs: 0 }
    }
    pub const fn on(mut self, c: Rgb) -> Style {
        self.bg = Some(c);
        self
    }
    pub const fn with(mut self, attrs: u8) -> Style {
        self.attrs |= attrs;
        self
    }
    /// This style with the set parts of `top` over it.
    pub fn under(self, top: Style) -> Style {
        Style { fg: top.fg.or(self.fg), bg: top.bg.or(self.bg), sp: top.sp.or(self.sp), attrs: self.attrs | top.attrs }
    }
}

impl From<Color32> for Rgb {
    fn from(c: Color32) -> Rgb {
        Rgb(c.r(), c.g(), c.b())
    }
}

impl From<Rgb> for Color32 {
    fn from(c: Rgb) -> Color32 {
        Color32::from_rgb(c.0, c.1, c.2)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub ui: soroi_desktop_theme::Theme,
    pub base: Rgb,
    pub surface: Rgb,
    pub overlay: Rgb,
    pub muted: Rgb,
    pub subtle: Rgb,
    pub text: Rgb,
    pub love: Rgb,
    pub gold: Rgb,
    pub rose: Rgb,
    pub pine: Rgb,
    pub foam: Rgb,
    pub iris: Rgb,
    pub hl_med: Rgb,
    pub hl_high: Rgb,
}

impl Theme {
    pub fn of(p: Palette) -> Theme {
        let t = p.theme();
        Theme {
            ui: t,
            base: t.base.into(),
            surface: t.surface.into(),
            overlay: t.overlay.into(),
            muted: t.muted.into(),
            subtle: t.subtle.into(),
            text: t.text.into(),
            love: t.love.into(),
            gold: t.gold.into(),
            rose: t.rose.into(),
            // Pine alone is too dark for words on the page.
            pine: if t.dark { t.pine.lerp_to_gamma(t.foam, 0.35).into() } else { t.pine.into() },
            foam: t.foam.into(),
            iris: t.iris.into(),
            hl_med: t.hl_med.into(),
            hl_high: t.hl_high.into(),
        }
    }

    /// `c` at `pct` percent over the page colour.
    pub fn blend(&self, c: Rgb, pct: u32) -> Rgb {
        let mix = |a: u8, b: u8| ((a as u32 * pct + b as u32 * (100 - pct)) / 100) as u8;
        Rgb(mix(c.0, self.base.0), mix(c.1, self.base.1), mix(c.2, self.base.2))
    }

    /// The style of a tree-sitter capture name. It mirrors the rose-pine theme for Neovim, without italics.
    pub fn capture(&self, name: &str) -> Option<Style> {
        let mut name = name;
        loop {
            if let Some(s) = self.exact(name) {
                return Some(s);
            }
            name = name.rsplit_once('.')?.0;
        }
    }

    fn exact(&self, name: &str) -> Option<Style> {
        let c = |c| Some(Style::fg(c));
        match name {
            "variable" | "module" | "string.special.symbol" | "markup.list.unchecked" | "markup.quote" => c(self.text),
            "variable.builtin" => Some(Style::fg(self.love).with(BOLD)),
            "variable.parameter" | "attribute" | "tag.attribute" | "string.regexp" | "function.method.call" => {
                c(self.iris)
            }
            "variable.member" | "property" | "constructor" | "tag" | "label" | "markup.link.label" => c(self.foam),
            "constant" | "string" | "character" | "number" | "attribute.diff" => c(self.gold),
            "constant.builtin" => Some(Style::fg(self.gold).with(BOLD)),
            "boolean" | "function" | "keyword.debug" => c(self.rose),
            "function.builtin" => Some(Style::fg(self.rose).with(BOLD)),
            "string.escape" | "markup.list" | "keyword" => c(self.pine),
            "string.special.url" | "markup.link.url" => Some(Style::fg(self.iris).with(UNDERLINE)),
            "type" => c(self.foam),
            "type.builtin" => Some(Style::fg(self.foam).with(BOLD)),
            "keyword.directive" => c(self.iris),
            "keyword.operator" | "operator" | "punctuation" | "comment" | "tag.delimiter" | "conceal"
            | "markup.link" => c(self.subtle),
            "markup.strong" => Some(Style::default().with(BOLD)),
            "markup.italic" => Some(Style::default().with(ITALIC)),
            "markup.strikethrough" => Some(Style::default().with(STRIKE)),
            "markup.underline" => Some(Style::default().with(UNDERLINE)),
            "markup.raw" => c(self.gold),
            "markup.heading" | "markup.heading.2" | "markup.heading.6" => Some(Style::fg(self.foam).with(BOLD)),
            "markup.heading.1" => Some(Style::fg(self.iris).with(BOLD)),
            "markup.heading.3" => Some(Style::fg(self.rose).with(BOLD)),
            "markup.heading.4" => Some(Style::fg(self.gold).with(BOLD)),
            "markup.heading.5" => Some(Style::fg(self.pine).with(BOLD)),
            "markup.list.checked" => c(self.foam),
            "diff.plus" => c(self.foam),
            "diff.minus" => c(self.love),
            "diff.delta" => c(self.rose),
            _ => None,
        }
    }
}
