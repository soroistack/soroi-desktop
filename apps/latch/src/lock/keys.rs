use smithay_client_toolkit::seat::keyboard::{Keysym, Modifiers};

use crate::field::Key;

pub fn map(keysym: Keysym, utf8: Option<&str>, m: &Modifiers) -> Key {
    match keysym {
        Keysym::Return | Keysym::KP_Enter | Keysym::ISO_Enter => Key::Submit,
        Keysym::BackSpace if m.ctrl => Key::Clear,
        Keysym::BackSpace => Key::Backspace,
        Keysym::Escape => Key::Clear,
        Keysym::u | Keysym::U if m.ctrl => Key::Clear,
        // AltGr is Mod5, not Alt, so it still types its characters.
        _ if m.ctrl || m.alt || m.logo => Key::Other,
        _ => match utf8 {
            Some(t) if !t.is_empty() && !t.chars().any(char::is_control) => Key::Text(t.to_string()),
            _ => Key::Other,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_editing_keys() {
        let none = Modifiers::default();
        let ctrl = Modifiers { ctrl: true, ..Modifiers::default() };
        assert_eq!(map(Keysym::Return, Some("\r"), &none), Key::Submit);
        assert_eq!(map(Keysym::BackSpace, Some("\u{8}"), &none), Key::Backspace);
        assert_eq!(map(Keysym::BackSpace, None, &ctrl), Key::Clear);
        assert_eq!(map(Keysym::u, Some("\u{15}"), &ctrl), Key::Clear);
        assert_eq!(map(Keysym::Escape, Some("\u{1b}"), &none), Key::Clear);
    }

    #[test]
    fn maps_text_and_ignores_shortcuts() {
        let none = Modifiers::default();
        let alt = Modifiers { alt: true, ..Modifiers::default() };
        assert_eq!(map(Keysym::odiaeresis, Some("ö"), &none), Key::Text("ö".into()));
        assert_eq!(map(Keysym::a, Some("a"), &alt), Key::Other);
        assert_eq!(map(Keysym::Shift_L, None, &none), Key::Other);
    }
}
