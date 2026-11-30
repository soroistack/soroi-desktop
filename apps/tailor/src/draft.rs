//! A shortcut while the user picks its key.

use eframe::egui::{Event, Key};
use soroi_desktop_keys as keys;

use crate::sys::shortcuts::{self, Bind, Shortcut};

/// The modifiers in Hyprland's names and as shown.
pub const MODS: [(&str, &str); 4] = [("SUPER", "Super"), ("CTRL", "Ctrl"), ("ALT", "Alt"), ("SHIFT", "Shift")];

#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    /// The shortcut being changed, or None for a new one.
    pub index: Option<usize>,
    pub app: String,
    pub command: String,
    pub mods: [bool; 4],
    /// The xkb name of the key.
    pub key: Option<String>,
    /// The next key press is recorded.
    pub listening: bool,
    /// True until the page has scrolled to the recorder.
    pub fresh: bool,
}

impl Draft {
    /// A new shortcut. Without keys it starts recording with Super on.
    pub fn new(app: String, command: String, keys: Option<&str>) -> Draft {
        let mut d = Draft { index: None, app, command, mods: [true, false, false, false], key: None, listening: true, fresh: true };
        if let Some(k) = keys {
            d.set_keys(k);
        }
        d
    }

    pub fn edit(index: usize, s: &Shortcut) -> Draft {
        let mut d = Draft::new(s.app.clone(), s.command.clone(), Some(&s.keys));
        d.index = Some(index);
        d.listening = true;
        d
    }

    fn set_keys(&mut self, k: &str) {
        let mut parts = keys::parts(k);
        self.key = parts.pop();
        self.mods = MODS.map(|(m, _)| parts.iter().any(|p| p == m));
        self.listening = false;
    }

    fn keys(&self) -> Option<String> {
        let key = self.key.as_deref()?;
        let parts: Vec<&str> = MODS.iter().zip(self.mods).filter(|(_, on)| *on).map(|((m, _), _)| *m).chain([key]).collect();
        Some(parts.join(" + "))
    }

    pub fn norm(&self) -> Option<String> {
        self.keys().map(|k| keys::normalize(&k))
    }

    /// Why the draft cannot be saved yet.
    pub fn problem(&self) -> Option<&'static str> {
        let Some(key) = &self.key else { return Some("Choose the modifiers, then press a key. Esc cancels.") };
        let held = self.mods[0] || self.mods[1] || self.mods[2];
        (!held && shortcuts::types(key)).then_some("Add Super, Ctrl or Alt. Without one, this key no longer types anything.")
    }

    pub fn shortcut(&self, binds: &[Bind]) -> Option<Shortcut> {
        if self.problem().is_some() {
            return None;
        }
        let keys = self.keys()?;
        let norm = self.norm()?;
        Some(Shortcut { keys, command: self.command.clone(), app: self.app.clone(), replaces: binds.iter().any(|b| b.keys == norm) })
    }

    /// Takes the first usable key press out of the input. Returns false when Escape asks to stop.
    pub fn record(&mut self, events: &mut Vec<Event>) -> bool {
        let mut keep = true;
        let mut done = false;
        events.retain(|e| {
            if done || !keep {
                return !matches!(e, Event::Key { .. } | Event::Text(_));
            }
            match e {
                Event::Key { key: Key::Escape, pressed: true, .. } => keep = false,
                Event::Key { key: Key::SuperLeft | Key::SuperRight, pressed, .. } => self.mods[0] |= *pressed,
                Event::Key { key, physical_key, pressed: true, modifiers, .. } => {
                    if let Some(name) = name(*key, *physical_key, modifiers.shift) {
                        self.key = Some(name.into());
                        self.mods[1] |= modifiers.ctrl;
                        self.mods[2] |= modifiers.alt;
                        self.mods[3] |= modifiers.shift;
                        done = true;
                    }
                }
                // egui turns Ctrl+C, X and V into these.
                Event::Copy | Event::Cut | Event::Paste(_) => {
                    let k = match e {
                        Event::Copy => "C",
                        Event::Cut => "X",
                        _ => "V",
                    };
                    self.key = Some(k.into());
                    self.mods[1] = true;
                    done = true;
                }
                // Letters egui has no key for, like ö.
                Event::Text(s) => {
                    if let Some((xkb, _)) = SYMBOLS.iter().find(|(_, c)| !c.is_ascii() && s.to_lowercase().chars().eq([*c])) {
                        self.key = Some((*xkb).into());
                        done = true;
                    }
                }
                _ => return true,
            }
            false
        });
        if done {
            self.listening = false;
        }
        keep
    }
}

const SYMBOLS: [(&str, char); 37] = [
    ("comma", ','),
    ("period", '.'),
    ("slash", '/'),
    ("backslash", '\\'),
    ("semicolon", ';'),
    ("colon", ':'),
    ("apostrophe", '\''),
    ("grave", '`'),
    ("minus", '-'),
    ("plus", '+'),
    ("equal", '='),
    ("bracketleft", '['),
    ("bracketright", ']'),
    ("braceleft", '{'),
    ("braceright", '}'),
    ("bar", '|'),
    ("question", '?'),
    ("exclam", '!'),
    ("left", '←'),
    ("right", '→'),
    ("up", '↑'),
    ("down", '↓'),
    ("odiaeresis", 'ö'),
    ("adiaeresis", 'ä'),
    ("udiaeresis", 'ü'),
    ("otilde", 'õ'),
    ("aring", 'å'),
    ("ae", 'æ'),
    ("oslash", 'ø'),
    ("ssharp", 'ß'),
    ("ntilde", 'ñ'),
    ("ccedilla", 'ç'),
    ("eacute", 'é'),
    ("egrave", 'è'),
    ("agrave", 'à'),
    ("scaron", 'š'),
    ("zcaron", 'ž'),
];

/// The character an xkb key name types.
pub fn symbol(key: &str) -> Option<char> {
    let low = key.to_lowercase();
    SYMBOLS.iter().find(|(n, _)| *n == low).map(|(_, c)| *c)
}

/// The xkb name of a pressed key. With Shift, the number row is read from the physical key,
/// because Hyprland binds "SHIFT + 1", not "SHIFT + exclam".
fn name(key: Key, physical: Option<Key>, shift: bool) -> Option<&'static str> {
    use Key as K;
    let row = [K::Num0, K::Num1, K::Num2, K::Num3, K::Num4, K::Num5, K::Num6, K::Num7, K::Num8, K::Num9];
    if let Some(p) = physical.filter(|p| shift && row.contains(p)) {
        return Some(p.name());
    }
    Some(match key {
        K::ArrowDown => "down",
        K::ArrowLeft => "left",
        K::ArrowRight => "right",
        K::ArrowUp => "up",
        K::Tab => "Tab",
        K::Backspace => "BackSpace",
        K::Enter => "Return",
        K::Space => "space",
        K::Insert => "Insert",
        K::Delete => "Delete",
        K::Home => "Home",
        K::End => "End",
        K::PageUp => "Prior",
        K::PageDown => "Next",
        K::Colon => "colon",
        K::Comma => "comma",
        K::Backslash => "backslash",
        K::Slash => "slash",
        K::Pipe => "bar",
        K::Questionmark => "question",
        K::Exclamationmark => "exclam",
        K::OpenBracket => "bracketleft",
        K::CloseBracket => "bracketright",
        K::OpenCurlyBracket => "braceleft",
        K::CloseCurlyBracket => "braceright",
        K::Backtick => "grave",
        K::Minus => "minus",
        K::Period => "period",
        K::Plus => "plus",
        K::Equals => "equal",
        K::Semicolon => "semicolon",
        K::Quote => "apostrophe",
        K::PrintScreen => "Print",
        K::Pause => "Pause",
        K::Menu => "Menu",
        K::MediaPlayPause => "XF86AudioPlay",
        K::MediaTrackNext => "XF86AudioNext",
        K::MediaTrackPrevious => "XF86AudioPrev",
        K::LaunchMail => "XF86Mail",
        K::BrowserHome => "XF86HomePage",
        k => {
            let n = k.name();
            let f_key = n.strip_prefix('F').is_some_and(|x| x.parse::<u8>().is_ok());
            return (n.len() == 1 && n.chars().all(|c| c.is_ascii_alphanumeric()) || f_key).then_some(n);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Modifiers;

    fn press(key: Key, physical: Key, modifiers: Modifiers) -> Event {
        Event::Key { key, physical_key: Some(physical), pressed: true, repeat: false, modifiers }
    }

    fn recorded(mut events: Vec<Event>) -> (Draft, bool, Vec<Event>) {
        let mut d = Draft::new("a.desktop".into(), "a".into(), None);
        let keep = d.record(&mut events);
        (d, keep, events)
    }

    #[test]
    fn records_one_key_and_swallows_its_text() {
        let (d, keep, i) = recorded(vec![press(Key::E, Key::E, Modifiers::NONE), Event::Text("e".into())]);
        assert_eq!((d.keys().as_deref(), keep, d.listening), (Some("SUPER + E"), true, false));
        assert!(i.is_empty());
        let (d, ..) = recorded(vec![press(Key::Exclamationmark, Key::Num1, Modifiers::SHIFT)]);
        assert_eq!(d.keys().as_deref(), Some("SUPER + SHIFT + 1"));
        let (d, ..) = recorded(vec![Event::Text("ö".into())]);
        assert_eq!(d.keys().as_deref(), Some("SUPER + odiaeresis"));
        let (d, ..) = recorded(vec![Event::Copy]);
        assert_eq!(d.keys().as_deref(), Some("SUPER + CTRL + C"));
        let (d, ..) = recorded(vec![press(Key::ShiftLeft, Key::ShiftLeft, Modifiers::SHIFT)]);
        assert!(d.listening && d.key.is_none());
        assert!(!recorded(vec![press(Key::Escape, Key::Escape, Modifiers::NONE)]).1);
    }

    #[test]
    fn typing_keys_need_a_modifier() {
        let mut d = Draft::new("a.desktop".into(), "a".into(), Some("SHIFT+e"));
        assert!(d.problem().is_some() && d.shortcut(&[]).is_none());
        d.mods[0] = true;
        let taken = Bind { keys: "SUPER+SHIFT+e".into(), action: "x".into(), runs_command: true };
        assert!(d.shortcut(&[taken]).unwrap().replaces);
        assert!(!d.shortcut(&[]).unwrap().replaces);
        assert!(Draft::new("a".into(), "a".into(), Some("F9")).problem().is_none());
    }
}
