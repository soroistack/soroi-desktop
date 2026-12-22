mod fonts;
pub mod layout;
pub mod motion;
pub mod window;

use std::process::Command;

use eframe::egui::{self, Color32, CornerRadius, Shadow, Stroke, Visuals};

pub use fonts::{W, bytes as font_bytes, font};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub dark: bool,
    pub base: Color32,
    pub surface: Color32,
    pub overlay: Color32,
    pub muted: Color32,
    pub subtle: Color32,
    pub text: Color32,
    pub love: Color32,
    pub gold: Color32,
    pub rose: Color32,
    pub pine: Color32,
    pub foam: Color32,
    pub iris: Color32,
    pub hl_low: Color32,
    pub hl_med: Color32,
    pub hl_high: Color32,
}

const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// The built-in palettes. Token names follow Rosé Pine; the other palettes map their colors onto them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Palette {
    RosePine,
    RosePineMoon,
    RosePineDawn,
    CatppuccinMocha,
    CatppuccinLatte,
    TokyoNight,
    GruvboxDark,
    Nord,
    Dracula,
}

impl Palette {
    pub const ALL: [Palette; 9] = [
        Palette::RosePine,
        Palette::RosePineMoon,
        Palette::RosePineDawn,
        Palette::CatppuccinMocha,
        Palette::CatppuccinLatte,
        Palette::TokyoNight,
        Palette::GruvboxDark,
        Palette::Nord,
        Palette::Dracula,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Palette::RosePine => "rose-pine",
            Palette::RosePineMoon => "rose-pine-moon",
            Palette::RosePineDawn => "rose-pine-dawn",
            Palette::CatppuccinMocha => "catppuccin-mocha",
            Palette::CatppuccinLatte => "catppuccin-latte",
            Palette::TokyoNight => "tokyo-night",
            Palette::GruvboxDark => "gruvbox-dark",
            Palette::Nord => "nord",
            Palette::Dracula => "dracula",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Palette::RosePine => "Rosé Pine",
            Palette::RosePineMoon => "Rosé Pine Moon",
            Palette::RosePineDawn => "Rosé Pine Dawn",
            Palette::CatppuccinMocha => "Catppuccin Mocha",
            Palette::CatppuccinLatte => "Catppuccin Latte",
            Palette::TokyoNight => "Tokyo Night",
            Palette::GruvboxDark => "Gruvbox Dark",
            Palette::Nord => "Nord",
            Palette::Dracula => "Dracula",
        }
    }

    pub fn theme(self) -> Theme {
        match self {
            Palette::RosePine => Theme::MAIN,
            Palette::RosePineMoon => Theme::MOON,
            Palette::RosePineDawn => Theme::DAWN,
            Palette::CatppuccinMocha => Theme::CATPPUCCIN_MOCHA,
            Palette::CatppuccinLatte => Theme::CATPPUCCIN_LATTE,
            Palette::TokyoNight => Theme::TOKYO_NIGHT,
            Palette::GruvboxDark => Theme::GRUVBOX_DARK,
            Palette::Nord => Theme::NORD,
            Palette::Dracula => Theme::DRACULA,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    System,
    Fixed(Palette),
}

impl Choice {
    pub fn key(self) -> &'static str {
        match self {
            Choice::System => "system",
            Choice::Fixed(p) => p.key(),
        }
    }

    pub fn from_key(s: &str) -> Option<Choice> {
        let s = s.trim();
        // Keys from 0.1.0, which had only the Rosé Pine variants.
        let s = match s {
            "main" => "rose-pine",
            "moon" => "rose-pine-moon",
            "dawn" => "rose-pine-dawn",
            other => other,
        };
        if s == "system" {
            return Some(Choice::System);
        }
        Palette::ALL.into_iter().find(|p| p.key() == s).map(Choice::Fixed)
    }
}

impl Theme {
    pub const MAIN: Theme = Theme {
        dark: true,
        base: hex(0x191724),
        surface: hex(0x1f1d2e),
        overlay: hex(0x26233a),
        muted: hex(0x6e6a86),
        subtle: hex(0x908caa),
        text: hex(0xe0def4),
        love: hex(0xeb6f92),
        gold: hex(0xf6c177),
        rose: hex(0xebbcba),
        pine: hex(0x31748f),
        foam: hex(0x9ccfd8),
        iris: hex(0xc4a7e7),
        hl_low: hex(0x21202e),
        hl_med: hex(0x403d52),
        hl_high: hex(0x524f67),
    };

    pub const MOON: Theme = Theme {
        dark: true,
        base: hex(0x232136),
        surface: hex(0x2a273f),
        overlay: hex(0x393552),
        muted: hex(0x6e6a86),
        subtle: hex(0x908caa),
        text: hex(0xe0def4),
        love: hex(0xeb6f92),
        gold: hex(0xf6c177),
        rose: hex(0xea9a97),
        pine: hex(0x3e8fb0),
        foam: hex(0x9ccfd8),
        iris: hex(0xc4a7e7),
        hl_low: hex(0x2a283e),
        hl_med: hex(0x44415a),
        hl_high: hex(0x56526e),
    };

    pub const DAWN: Theme = Theme {
        dark: false,
        base: hex(0xfaf4ed),
        surface: hex(0xfffaf3),
        overlay: hex(0xf2e9e1),
        muted: hex(0x9893a5),
        subtle: hex(0x797593),
        text: hex(0x575279),
        love: hex(0xb4637a),
        gold: hex(0xea9d34),
        rose: hex(0xd7827e),
        pine: hex(0x286983),
        foam: hex(0x56949f),
        iris: hex(0x907aa9),
        hl_low: hex(0xf4ede8),
        hl_med: hex(0xdfdad9),
        hl_high: hex(0xcecacd),
    };

    /// Catppuccin Mocha. Mantle is the page, base the cards, surface0 the controls.
    pub const CATPPUCCIN_MOCHA: Theme = Theme {
        dark: true,
        base: hex(0x181825),
        surface: hex(0x1e1e2e),
        overlay: hex(0x313244),
        muted: hex(0x6c7086),
        subtle: hex(0x9399b2),
        text: hex(0xcdd6f4),
        love: hex(0xf38ba8),
        gold: hex(0xf9e2af),
        rose: hex(0xf2cdcd),
        pine: hex(0x89b4fa),
        foam: hex(0x94e2d5),
        iris: hex(0xcba6f7),
        hl_low: hex(0x232334),
        hl_med: hex(0x45475a),
        hl_high: hex(0x585b70),
    };

    pub const CATPPUCCIN_LATTE: Theme = Theme {
        dark: false,
        base: hex(0xe6e9ef),
        surface: hex(0xeff1f5),
        overlay: hex(0xdce0e8),
        // Overlay1, not overlay0. Overlay0 is too faint as small text.
        muted: hex(0x8c8fa1),
        subtle: hex(0x6c6f85),
        text: hex(0x4c4f69),
        love: hex(0xd20f39),
        gold: hex(0xdf8e1d),
        rose: hex(0xdd7878),
        pine: hex(0x1e66f5),
        foam: hex(0x179299),
        iris: hex(0x8839ef),
        hl_low: hex(0xe3e6ed),
        hl_med: hex(0xccd0da),
        hl_high: hex(0xbcc0cc),
    };

    /// Tokyo Night, the night variant.
    pub const TOKYO_NIGHT: Theme = Theme {
        dark: true,
        base: hex(0x16161e),
        surface: hex(0x1a1b26),
        overlay: hex(0x24283b),
        muted: hex(0x565f89),
        subtle: hex(0x737aa2),
        text: hex(0xc0caf5),
        love: hex(0xf7768e),
        gold: hex(0xe0af68),
        rose: hex(0xff9e64),
        pine: hex(0x7aa2f7),
        foam: hex(0x7dcfff),
        iris: hex(0xbb9af7),
        hl_low: hex(0x1f2335),
        hl_med: hex(0x3b4261),
        hl_high: hex(0x545c7e),
    };

    /// Gruvbox dark, hard contrast.
    pub const GRUVBOX_DARK: Theme = Theme {
        dark: true,
        base: hex(0x1d2021),
        surface: hex(0x282828),
        overlay: hex(0x32302f),
        muted: hex(0x7c6f64),
        subtle: hex(0xa89984),
        text: hex(0xebdbb2),
        love: hex(0xfb4934),
        gold: hex(0xfabd2f),
        rose: hex(0xfe8019),
        pine: hex(0x83a598),
        foam: hex(0x8ec07c),
        iris: hex(0xd3869b),
        hl_low: hex(0x242424),
        hl_med: hex(0x504945),
        hl_high: hex(0x665c54),
    };

    /// Nord, with the darker Nordic surfaces. Plain Polar Night (2e3440 page) looked too light.
    /// Frost and Aurora give the accents.
    pub const NORD: Theme = Theme {
        dark: true,
        base: hex(0x242933),
        surface: hex(0x2e3440),
        overlay: hex(0x3b4252),
        // Brightened nord3. The original is too dark for small text.
        muted: hex(0x7b88a1),
        subtle: hex(0xa3abb9),
        text: hex(0xe5e9f0),
        love: hex(0xbf616a),
        gold: hex(0xebcb8b),
        rose: hex(0xd08770),
        pine: hex(0x81a1c1),
        foam: hex(0x8fbcbb),
        // Nord's own main accent is frost (nord8). Its purple (nord15) is too gray for buttons and selection.
        iris: hex(0x88c0d0),
        hl_low: hex(0x292e39),
        hl_med: hex(0x434c5e),
        hl_high: hex(0x4c566a),
    };

    pub const DRACULA: Theme = Theme {
        dark: true,
        base: hex(0x21222c),
        surface: hex(0x282a36),
        overlay: hex(0x343746),
        muted: hex(0x6272a4),
        subtle: hex(0xa0a6c4),
        text: hex(0xf8f8f2),
        love: hex(0xff5555),
        gold: hex(0xf1fa8c),
        rose: hex(0xff79c6),
        pine: hex(0x50fa7b),
        foam: hex(0x8be9fd),
        iris: hex(0xbd93f9),
        hl_low: hex(0x2a2c38),
        hl_med: hex(0x44475a),
        hl_high: hex(0x565a70),
    };

    /// Color for a usage level from 0 to 1. It turns gold, then love, as the load rises.
    pub fn load(&self, frac: f32) -> Color32 {
        if frac >= 0.85 {
            self.love
        } else if frac >= 0.6 {
            self.gold
        } else {
            self.foam
        }
    }

    pub fn tint(c: Color32, alpha: f32) -> Color32 {
        c.gamma_multiply(alpha)
    }

    /// Text color on a filled accent: base or text, whichever has more contrast.
    pub fn on_accent(&self, fill: Color32) -> Color32 {
        if contrast(self.base, fill) >= contrast(self.text, fill) { self.base } else { self.text }
    }

    /// `c`, made lighter (dark themes) or darker (light themes) until it reads on `bg`.
    /// It changes only OKLab lightness, so the hue and saturation stay. Mixing toward the text color washed accents out.
    pub fn readable(&self, c: Color32, bg: Color32) -> Color32 {
        let (l, a, b) = to_oklab(c);
        let step = if self.dark { 0.02 } else { -0.02 };
        let mut out = c;
        let mut i = 0;
        while contrast(out, bg) < 3.5 && i < 50 {
            i += 1;
            out = from_oklab((l + step * i as f32).clamp(0.0, 1.0), a, b);
        }
        out
    }

    pub fn shadow(&self) -> Shadow {
        Shadow { offset: [0, 12], blur: 32, spread: 0, color: self.shade(128) }
    }

    pub fn shadow_sm(&self) -> Shadow {
        Shadow { offset: [0, 6], blur: 16, spread: 0, color: self.shade(89) }
    }

    /// Black at `alpha`. Light themes get 40 percent, because a full black shadow on a light page looks dirty.
    pub fn shade(&self, alpha: u8) -> Color32 {
        let a = if self.dark { alpha } else { (alpha as f32 * 0.4) as u8 };
        Color32::from_black_alpha(a)
    }

    pub fn visuals(&self) -> Visuals {
        let mut v = if self.dark { Visuals::dark() } else { Visuals::light() };
        v.dark_mode = self.dark;
        v.override_text_color = Some(self.text);
        v.panel_fill = self.base;
        v.window_fill = self.surface;
        v.window_stroke = Stroke::new(1.0, self.hl_med);
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(8);
        v.extreme_bg_color = self.base;
        v.faint_bg_color = self.hl_low;
        v.code_bg_color = self.overlay;
        v.hyperlink_color = self.iris;
        v.warn_fg_color = self.gold;
        v.error_fg_color = self.love;
        v.selection.bg_fill = self.iris.gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0, self.iris);
        v.text_cursor.stroke = Stroke::new(2.0, self.iris);
        v.window_shadow = self.shadow();
        v.popup_shadow = self.shadow_sm();

        let w = &mut v.widgets;
        let radius = CornerRadius::same(6);
        for s in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            s.corner_radius = radius;
        }
        w.noninteractive.bg_fill = self.base;
        w.noninteractive.weak_bg_fill = self.base;
        w.noninteractive.bg_stroke = Stroke::new(1.0, self.hl_med);
        w.noninteractive.fg_stroke = Stroke::new(1.0, self.text);
        w.inactive.bg_fill = self.overlay;
        w.inactive.weak_bg_fill = self.overlay;
        w.inactive.bg_stroke = Stroke::new(1.0, self.hl_med);
        w.inactive.fg_stroke = Stroke::new(1.0, self.subtle);
        w.hovered.bg_fill = self.hl_med;
        w.hovered.weak_bg_fill = self.hl_med;
        w.hovered.bg_stroke = Stroke::new(1.0, self.hl_high);
        w.hovered.fg_stroke = Stroke::new(1.0, self.text);
        w.active.bg_fill = self.hl_high;
        w.active.weak_bg_fill = self.hl_high;
        w.active.bg_stroke = Stroke::new(1.0, self.iris);
        w.active.fg_stroke = Stroke::new(1.0, self.text);
        w.open = w.active;
        v
    }
}

/// Reads the desktop theme. A known GTK theme (Rosé Pine, Catppuccin, Tokyo Night, Gruvbox, Nord,
/// Dracula) gives its own palette. Any other theme only tells dark from light. `None` means the desktop does not say.
pub fn detect_system() -> Option<Palette> {
    // GTK settings exist only on Linux desktops. Elsewhere egui asks the OS for dark or light.
    if !cfg!(target_os = "linux") {
        return None;
    }
    let gtk = gsettings("gtk-theme").or_else(gtk_settings_ini);
    if let Some(p) = gtk.as_deref().and_then(palette_from_gtk) {
        return Some(p);
    }
    match gsettings("color-scheme").as_deref() {
        Some("prefer-dark") => return Some(Palette::RosePine),
        Some("prefer-light") => return Some(Palette::RosePineDawn),
        _ => {}
    }
    gtk?.to_lowercase().contains("dark").then_some(Palette::RosePine)
}

fn palette_from_gtk(gtk_theme: &str) -> Option<Palette> {
    let n = gtk_theme.to_lowercase().replace(['_', ' ', 'é'], "-").replace("rosepine", "rose-pine");
    let light = n.contains("light") || n.contains("latte") || n.contains("dawn") || n.contains("day");
    if n.contains("rose-pine") {
        return Some(if n.contains("moon") {
            Palette::RosePineMoon
        } else if light {
            Palette::RosePineDawn
        } else {
            Palette::RosePine
        });
    }
    if n.contains("catppuccin") {
        return Some(if light { Palette::CatppuccinLatte } else { Palette::CatppuccinMocha });
    }
    // The other families have no light palette here, so their light themes fall back to dark or light.
    if light {
        return None;
    }
    if n.contains("tokyo") {
        Some(Palette::TokyoNight)
    } else if n.contains("gruvbox") {
        Some(Palette::GruvboxDark)
    } else if n.contains("nord") {
        Some(Palette::Nord)
    } else if n.contains("dracula") {
        Some(Palette::Dracula)
    } else {
        None
    }
}

fn gsettings(key: &str) -> Option<String> {
    let out = Command::new("gsettings").args(["get", "org.gnome.desktop.interface", key]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let v = String::from_utf8_lossy(&out.stdout).trim().trim_matches('\'').to_string();
    (!v.is_empty()).then_some(v)
}

/// Fallback for desktops without gsettings. Tools like nwg-look write these files.
fn gtk_settings_ini() -> Option<String> {
    let config = dirs::config_dir()?;
    ["gtk-4.0/settings.ini", "gtk-3.0/settings.ini"].iter().find_map(|f| {
        let text = std::fs::read_to_string(config.join(f)).ok()?;
        text.lines().find_map(|l| {
            let (k, v) = l.split_once('=')?;
            (k.trim() == "gtk-theme-name").then(|| v.trim().to_string())
        })
    })
}

fn luminance(c: Color32) -> f32 {
    let ch = |v: u8| {
        let s = v as f32 / 255.0;
        if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
}

fn to_linear(v: u8) -> f32 {
    let s = v as f32 / 255.0;
    if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
}

fn to_srgb(v: f32) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let s = if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    (s * 255.0).round() as u8
}

fn to_oklab(c: Color32) -> (f32, f32, f32) {
    let (r, g, b) = (to_linear(c.r()), to_linear(c.g()), to_linear(c.b()));
    let l = (0.41222147 * r + 0.53633254 * g + 0.05144599 * b).cbrt();
    let m = (0.2119035 * r + 0.6806995 * g + 0.10739696 * b).cbrt();
    let s = (0.08830246 * r + 0.28171884 * g + 0.6299787 * b).cbrt();
    (
        0.21045426 * l + 0.7936178 * m - 0.00407205 * s,
        1.9779985 * l - 2.4285922 * m + 0.4505937 * s,
        0.02590404 * l + 0.78277177 * m - 0.80867577 * s,
    )
}

/// Out-of-gamut results are clipped per channel.
fn from_oklab(l: f32, a: f32, b: f32) -> Color32 {
    let l_ = (l + 0.39633778 * a + 0.21580376 * b).powi(3);
    let m_ = (l - 0.105561346 * a - 0.06385417 * b).powi(3);
    let s_ = (l - 0.08948418 * a - 1.2914855 * b).powi(3);
    Color32::from_rgb(
        to_srgb(4.0767417 * l_ - 3.3077116 * m_ + 0.23096994 * s_),
        to_srgb(-1.268438 * l_ + 2.6097574 * m_ - 0.34131938 * s_),
        to_srgb(-0.0041960863 * l_ - 0.7034186 * m_ + 1.7076147 * s_),
    )
}

/// WCAG contrast ratio of two opaque colors, from 1 to 21.
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

pub fn install(ctx: &egui::Context) {
    fonts::install(ctx);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.interaction.tooltip_delay = 0.2;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gtk_theme_names_map_to_palettes() {
        assert_eq!(palette_from_gtk("rose-pine-gtk"), Some(Palette::RosePine));
        assert_eq!(palette_from_gtk("rose-pine-moon-gtk"), Some(Palette::RosePineMoon));
        assert_eq!(palette_from_gtk("RosePine-Dawn"), Some(Palette::RosePineDawn));
        assert_eq!(palette_from_gtk("catppuccin-mocha-lavender-standard+default"), Some(Palette::CatppuccinMocha));
        assert_eq!(palette_from_gtk("Catppuccin-Latte-Standard-Blue-Light"), Some(Palette::CatppuccinLatte));
        assert_eq!(palette_from_gtk("Tokyonight-Dark"), Some(Palette::TokyoNight));
        assert_eq!(palette_from_gtk("Gruvbox-Dark-BL"), Some(Palette::GruvboxDark));
        assert_eq!(palette_from_gtk("Nordic"), Some(Palette::Nord));
        assert_eq!(palette_from_gtk("Dracula"), Some(Palette::Dracula));
        assert_eq!(palette_from_gtk("Gruvbox-Light"), None);
        assert_eq!(palette_from_gtk("Adwaita-dark"), None);
    }

    #[test]
    fn choice_keys_round_trip_and_old_keys_load() {
        assert_eq!(Choice::from_key("system"), Some(Choice::System));
        for p in Palette::ALL {
            assert_eq!(Choice::from_key(Choice::Fixed(p).key()), Some(Choice::Fixed(p)));
        }
        assert_eq!(Choice::from_key("moon"), Some(Choice::Fixed(Palette::RosePineMoon)));
        assert_eq!(Choice::from_key("neon"), None);
    }

    #[test]
    fn every_palette_is_readable() {
        for p in Palette::ALL {
            let t = p.theme();
            assert!(contrast(t.text, t.surface) >= 4.5, "{} text", p.label());
            assert!(contrast(t.muted, t.surface) >= 2.5, "{} muted", p.label());
            assert_eq!(t.dark, luminance(t.base) < 0.2, "{} dark flag", p.label());
        }
    }

    #[test]
    fn readable_accents_reach_contrast() {
        for p in Palette::ALL {
            let t = p.theme();
            for c in [t.love, t.gold, t.rose, t.pine, t.foam, t.iris] {
                for bg in [t.surface, t.overlay] {
                    assert!(contrast(t.readable(c, bg), bg) >= 3.5, "{} {c:?}", p.label());
                }
            }
        }
    }

    #[test]
    fn oklab_round_trips() {
        for c in [hex(0xeb6f92), hex(0x31748f), hex(0xfaf4ed), hex(0x000000), hex(0xffffff)] {
            let (l, a, b) = to_oklab(c);
            assert_eq!(from_oklab(l, a, b), c);
        }
    }
}
