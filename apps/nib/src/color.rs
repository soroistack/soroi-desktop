//! Colours, styles and the palettes. The palettes are the ones of the `soroi-desktop-theme` crate, which needs egui.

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

const fn hex(v: u32) -> Rgb {
    Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub key: &'static str,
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

const fn theme(key: &'static str, c: [u32; 14]) -> Theme {
    Theme {
        key,
        base: hex(c[0]),
        surface: hex(c[1]),
        overlay: hex(c[2]),
        muted: hex(c[3]),
        subtle: hex(c[4]),
        text: hex(c[5]),
        love: hex(c[6]),
        gold: hex(c[7]),
        rose: hex(c[8]),
        pine: hex(c[9]),
        foam: hex(c[10]),
        iris: hex(c[11]),
        hl_med: hex(c[12]),
        hl_high: hex(c[13]),
    }
}

#[rustfmt::skip]
pub const THEMES: [Theme; 9] = [
    theme("rose-pine", [0x191724, 0x1f1d2e, 0x26233a, 0x6e6a86, 0x908caa, 0xe0def4, 0xeb6f92, 0xf6c177, 0xebbcba, 0x31748f, 0x9ccfd8, 0xc4a7e7, 0x403d52, 0x524f67]),
    theme("rose-pine-moon", [0x232136, 0x2a273f, 0x393552, 0x6e6a86, 0x908caa, 0xe0def4, 0xeb6f92, 0xf6c177, 0xea9a97, 0x3e8fb0, 0x9ccfd8, 0xc4a7e7, 0x44415a, 0x56526e]),
    theme("rose-pine-dawn", [0xfaf4ed, 0xfffaf3, 0xf2e9e1, 0x9893a5, 0x797593, 0x575279, 0xb4637a, 0xea9d34, 0xd7827e, 0x286983, 0x56949f, 0x907aa9, 0xdfdad9, 0xcecacd]),
    theme("catppuccin-mocha", [0x181825, 0x1e1e2e, 0x313244, 0x6c7086, 0x9399b2, 0xcdd6f4, 0xf38ba8, 0xf9e2af, 0xf2cdcd, 0x89b4fa, 0x94e2d5, 0xcba6f7, 0x45475a, 0x585b70]),
    theme("catppuccin-latte", [0xe6e9ef, 0xeff1f5, 0xdce0e8, 0x8c8fa1, 0x6c6f85, 0x4c4f69, 0xd20f39, 0xdf8e1d, 0xdd7878, 0x1e66f5, 0x179299, 0x8839ef, 0xccd0da, 0xbcc0cc]),
    theme("tokyo-night", [0x16161e, 0x1a1b26, 0x24283b, 0x565f89, 0x737aa2, 0xc0caf5, 0xf7768e, 0xe0af68, 0xff9e64, 0x7aa2f7, 0x7dcfff, 0xbb9af7, 0x3b4261, 0x545c7e]),
    theme("gruvbox-dark", [0x1d2021, 0x282828, 0x32302f, 0x7c6f64, 0xa89984, 0xebdbb2, 0xfb4934, 0xfabd2f, 0xfe8019, 0x83a598, 0x8ec07c, 0xd3869b, 0x504945, 0x665c54]),
    theme("nord", [0x242933, 0x2e3440, 0x3b4252, 0x7b88a1, 0xa3abb9, 0xe5e9f0, 0xbf616a, 0xebcb8b, 0xd08770, 0x81a1c1, 0x8fbcbb, 0x88c0d0, 0x434c5e, 0x4c566a]),
    theme("dracula", [0x21222c, 0x282a36, 0x343746, 0x6272a4, 0xa0a6c4, 0xf8f8f2, 0xff5555, 0xf1fa8c, 0xff79c6, 0x50fa7b, 0x8be9fd, 0xbd93f9, 0x44475a, 0x565a70]),
];

impl Theme {
    pub fn find(key: &str) -> Option<Theme> {
        THEMES.into_iter().find(|t| t.key == key)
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
