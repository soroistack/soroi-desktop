//! The colors of the desktop. The window gets them as a Chrome theme and the pages of Rove as CSS.

use cef::{ColorVariant, ImplRequestContext, request_context_get_global_context};
use serde_json::json;
use soroi_desktop_theme::{Palette, Theme};

use crate::browser;

/// Without a theme, the window gets shades of this color, light or dark like the desktop.
const COLOR: u32 = 0xff7d6699;
/// The window of a second Rove looks different, so nobody mixes up the logins.
const SPACE_COLOR: u32 = 0xff3c7a85;

/// The names of the colors in style.css.
fn colors(theme: &Theme) -> [(&'static str, [u8; 3]); 8] {
    let all = [
        ("base", theme.base),
        ("surface", theme.surface),
        ("overlay", theme.overlay),
        ("high", theme.hl_med),
        ("subtle", theme.subtle),
        ("text", theme.text),
        ("iris", theme.iris),
        ("foam", theme.foam),
    ];
    all.map(|(name, c)| (name, [c.r(), c.g(), c.b()]))
}

pub fn css(palette: Palette) -> String {
    let theme = palette.theme();
    let colors = colors(&theme).map(|(name, [r, g, b])| format!("--{name}: #{r:02x}{g:02x}{b:02x};")).join(" ");
    format!(":root {{ color-scheme: {}; {colors} }}\n", if theme.dark { "dark" } else { "light" })
}

/// Chromium takes a theme only as an extension of its own.
pub fn manifest(palette: Palette, space: bool) -> String {
    let theme = palette.theme();
    let [base, surface, overlay, _, subtle, text, _, foam] = colors(&theme).map(|(_, color)| color);
    let frame = if space { mix(overlay, foam) } else { overlay };
    json!({
        "manifest_version": 3,
        "name": palette.label(),
        "version": "1",
        "theme": { "colors": {
            "frame": frame,
            "frame_inactive": if space { frame } else { surface },
            "background_tab": frame,
            "background_tab_inactive": if space { frame } else { surface },
            "tab_background_text": subtle,
            "tab_background_text_inactive": subtle,
            "tab_text": text,
            "toolbar": base,
            "toolbar_text": text,
            "toolbar_button_icon": subtle,
            "omnibox_background": overlay,
            "omnibox_text": text,
            "ntp_background": base,
            "ntp_text": text,
        } },
    })
    .to_string()
}

/// A third of the second color.
fn mix(a: [u8; 3], b: [u8; 3]) -> [u8; 3] {
    std::array::from_fn(|i| ((u16::from(a[i]) * 2 + u16::from(b[i])) / 3) as u8)
}

/// Tells Chromium if it is light or dark. Chromium tells the websites.
pub fn apply(palette: Option<Palette>, space: bool) {
    let Some(context) = request_context_get_global_context() else { return };
    match palette {
        Some(palette) if palette.theme().dark => context.set_chrome_color_scheme(ColorVariant::DARK, 0),
        Some(_) => context.set_chrome_color_scheme(ColorVariant::LIGHT, 0),
        None => {
            context.set_chrome_color_scheme(ColorVariant::SYSTEM, 0);
            context.set_chrome_color_scheme(ColorVariant::NEUTRAL, if space { SPACE_COLOR } else { COLOR });
        }
    }
}

/// A Chrome theme has no colors for menus and dialogs. They get shades of the accent color. Chromium forgets this when
/// it loads the theme, so it comes after that. The call of CEF for it would take the theme away.
pub fn tint_menus(palette: Palette) {
    const TONAL_SPOT: i32 = 1;
    let accent = palette.theme().iris;
    let color = i32::from_be_bytes([0xff, accent.r(), accent.g(), accent.b()]);
    browser::set_preference("browser.theme.user_color2", &json!(color));
    browser::set_preference("browser.theme.color_variant2", &json!(TONAL_SPOT));
}
