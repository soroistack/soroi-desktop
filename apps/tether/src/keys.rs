//! Turns key presses into bytes for the program: legacy xterm sequences, or the Kitty keyboard
//! protocol when the program asks for it.
//!
//! Printable keys send only the text the system composed. A dead key (like Shift plus the key
//! left of 1 on an Estonian layout) comes as a key event without text, and must send nothing.
//! The composed character then arrives as text with the next press.

use std::collections::HashSet;

use alacritty_terminal::term::TermMode;
use eframe::egui::{Key, Modifiers};

#[derive(Default)]
pub struct Encoder {
    /// Printable keys whose press went out as an escape code, so their release may too.
    reported: HashSet<Key>,
}

fn mods_param(m: Modifiers) -> u32 {
    1 + m.shift as u32 + 2 * m.alt as u32 + 4 * m.ctrl as u32 + 8 * m.mac_cmd as u32
}

/// Keys with their own escape codes. The rest produce characters.
enum Func {
    /// `CSI {n} u` in the Kitty protocol, and these legacy bytes without modifiers.
    U(u32, &'static [u8]),
    /// `CSI 1;m X`, legacy `CSI X` or `SS3 X` in application cursor mode.
    Letter(u8),
    /// `CSI n;m ~`
    Tilde(u32),
    /// F13 and up: Kitty-only codes.
    Private(u32),
}

fn func(k: Key) -> Option<Func> {
    use Func::*;
    Some(match k {
        Key::Escape => U(27, b"\x1b"),
        Key::Enter => U(13, b"\r"),
        Key::Tab => U(9, b"\t"),
        Key::Backspace => U(127, b"\x7f"),
        Key::ArrowUp => Letter(b'A'),
        Key::ArrowDown => Letter(b'B'),
        Key::ArrowRight => Letter(b'C'),
        Key::ArrowLeft => Letter(b'D'),
        Key::Home => Letter(b'H'),
        Key::End => Letter(b'F'),
        Key::F1 => Letter(b'P'),
        Key::F2 => Letter(b'Q'),
        Key::F3 => Tilde(13),
        Key::F4 => Letter(b'S'),
        Key::Insert => Tilde(2),
        Key::Delete => Tilde(3),
        Key::PageUp => Tilde(5),
        Key::PageDown => Tilde(6),
        Key::F5 => Tilde(15),
        Key::F6 => Tilde(17),
        Key::F7 => Tilde(18),
        Key::F8 => Tilde(19),
        Key::F9 => Tilde(20),
        Key::F10 => Tilde(21),
        Key::F11 => Tilde(23),
        Key::F12 => Tilde(24),
        Key::F13 => Private(57376),
        Key::F14 => Private(57377),
        Key::F15 => Private(57378),
        Key::F16 => Private(57379),
        Key::F17 => Private(57380),
        Key::F18 => Private(57381),
        Key::F19 => Private(57382),
        Key::F20 => Private(57383),
        _ => return None,
    })
}

/// The unshifted character of a printable key on a US layout.
fn base_char(k: Key) -> Option<char> {
    let name = k.name();
    if name.len() == 1 {
        return name.chars().next().map(|c| c.to_ascii_lowercase());
    }
    Some(match k {
        Key::Space => ' ',
        Key::Minus => '-',
        Key::Equals => '=',
        Key::Plus => '+',
        Key::OpenBracket => '[',
        Key::CloseBracket => ']',
        Key::OpenCurlyBracket => '{',
        Key::CloseCurlyBracket => '}',
        Key::Backslash => '\\',
        Key::Pipe => '|',
        Key::Semicolon => ';',
        Key::Colon => ':',
        Key::Quote => '\'',
        Key::Comma => ',',
        Key::Period => '.',
        Key::Slash => '/',
        Key::Questionmark => '?',
        Key::Exclamationmark => '!',
        Key::Backtick => '`',
        Key::Num0 => '0',
        Key::Num1 => '1',
        Key::Num2 => '2',
        Key::Num3 => '3',
        Key::Num4 => '4',
        Key::Num5 => '5',
        Key::Num6 => '6',
        Key::Num7 => '7',
        Key::Num8 => '8',
        Key::Num9 => '9',
        _ => return None,
    })
}

/// Ctrl plus a character, as xterm sends it.
fn ctrl_byte(c: char) -> Option<u8> {
    Some(match c {
        'a'..='z' => c as u8 - b'a' + 1,
        '@' | ' ' | '2' => 0,
        '[' | '3' => 27,
        '\\' | '4' => 28,
        ']' | '5' => 29,
        '^' | '6' | '~' | '`' => 30,
        '_' | '-' | '/' | '7' => 31,
        '?' | '8' => 127,
        _ => return None,
    })
}

const KITTY: TermMode = TermMode::KITTY_KEYBOARD_PROTOCOL;

impl Encoder {
    /// A key press, repeat or release, with the text the system composed for it, if any.
    pub fn key(
        &mut self,
        key: Key,
        pressed: bool,
        repeat: bool,
        m: Modifiers,
        text: Option<&str>,
        mode: TermMode,
    ) -> Option<Vec<u8>> {
        let kitty = mode.intersects(KITTY);
        let events = mode.contains(TermMode::REPORT_EVENT_TYPES);
        let all = mode.contains(TermMode::REPORT_ALL_KEYS_AS_ESC);
        if !pressed && !(kitty && events) {
            return None;
        }
        let event = if !pressed {
            3
        } else if repeat {
            2
        } else {
            1
        };
        if let Some(f) = func(key) {
            return self.functional(f, key, event, m, mode);
        }
        // Printable keys from here on.
        if key == Key::Space && text.is_none() && !m.ctrl && !m.alt {
            // Some systems send Space with modifiers but no text. Treat it as a space.
            return self.printable(key, event, m, Some(" "), mode);
        }
        self.printable(key, event, m, text, mode).or_else(|| {
            // A release of a key whose press went out as an escape code.
            if event == 3 && all && self.reported.remove(&key) {
                let c = base_char(key)? as u32;
                return Some(format!("\x1b[{c};{}:3u", mods_param(m)).into_bytes());
            }
            None
        })
    }

    fn functional(
        &mut self,
        f: Func,
        key: Key,
        event: u32,
        m: Modifiers,
        mode: TermMode,
    ) -> Option<Vec<u8>> {
        let kitty = mode.intersects(KITTY);
        let all = mode.contains(TermMode::REPORT_ALL_KEYS_AS_ESC);
        let mp = mods_param(m);
        let ev = if event > 1 && mode.contains(TermMode::REPORT_EVENT_TYPES) {
            format!(":{event}")
        } else {
            String::new()
        };
        let plain = mp == 1 && event == 1;
        match f {
            Func::U(code, legacy) => {
                if kitty {
                    // Enter, Tab and Backspace keep their bytes unless every key is an escape code.
                    let keep = code != 27 && !all;
                    if keep && plain {
                        return Some(legacy.to_vec());
                    }
                    if keep && event == 3 {
                        return None;
                    }
                    if plain {
                        return Some(format!("\x1b[{code}u").into_bytes());
                    }
                    return Some(format!("\x1b[{code};{mp}{ev}u").into_bytes());
                }
                if event != 1 && event != 2 {
                    return None;
                }
                let mut out = Vec::new();
                match key {
                    Key::Tab if m.shift => return Some(b"\x1b[Z".to_vec()),
                    Key::Backspace if m.ctrl => out.push(0x08),
                    _ => out.extend_from_slice(legacy),
                }
                if m.alt {
                    out.insert(0, 0x1b);
                }
                Some(out)
            }
            Func::Letter(c) => {
                let c = c as char;
                if plain || (!kitty && mp == 1) {
                    let app = mode.contains(TermMode::APP_CURSOR) && !matches!(c, 'P' | 'Q' | 'S');
                    let ss3 = app || matches!(c, 'P' | 'Q' | 'S');
                    return Some(
                        if ss3 {
                            format!("\x1bO{c}")
                        } else {
                            format!("\x1b[{c}")
                        }
                        .into_bytes(),
                    );
                }
                if !kitty && event == 3 {
                    return None;
                }
                Some(format!("\x1b[1;{mp}{ev}{c}").into_bytes())
            }
            Func::Tilde(n) => {
                if plain || (!kitty && mp == 1) {
                    return Some(format!("\x1b[{n}~").into_bytes());
                }
                if !kitty && event == 3 {
                    return None;
                }
                Some(format!("\x1b[{n};{mp}{ev}~").into_bytes())
            }
            Func::Private(code) => {
                if !kitty {
                    return None;
                }
                Some(
                    if plain {
                        format!("\x1b[{code}u")
                    } else {
                        format!("\x1b[{code};{mp}{ev}u")
                    }
                    .into_bytes(),
                )
            }
        }
    }

    fn printable(
        &mut self,
        key: Key,
        event: u32,
        m: Modifiers,
        text: Option<&str>,
        mode: TermMode,
    ) -> Option<Vec<u8>> {
        let kitty = mode.intersects(KITTY);
        let all = mode.contains(TermMode::REPORT_ALL_KEYS_AS_ESC);
        let text = text.filter(|t| !t.is_empty());
        let chorded = m.ctrl || m.alt || m.mac_cmd;
        // No text and no chord: a dead key waiting for the next press. Kitty sends nothing either.
        if text.is_none() && !chorded {
            return None;
        }
        if event == 3 {
            return None;
        }
        if kitty && (chorded || all) {
            // The key code is the unshifted character. Text from the system wins when it exists,
            // because on non-US layouts the key name is only the physical position.
            let from_text = text.and_then(|t| {
                let mut it = t.chars();
                let c = it.next()?;
                it.next().is_none().then_some(c)
            });
            let base = match (chorded, from_text) {
                (false, Some(c)) => c.to_lowercase().next().unwrap_or(c),
                _ => base_char(key).or(from_text)?,
            };
            let mp = mods_param(m);
            let ev = if event == 2 && mode.contains(TermMode::REPORT_EVENT_TYPES) {
                ":2"
            } else {
                ""
            };
            let mut code = (base as u32).to_string();
            if mode.contains(TermMode::REPORT_ALTERNATE_KEYS)
                && m.shift
                && let Some(c) = from_text.filter(|c| *c != base)
            {
                code.push_str(&format!(":{}", c as u32));
            }
            let mut s = format!("\x1b[{code}");
            let assoc = all && mode.contains(TermMode::REPORT_ASSOCIATED_TEXT) && !m.ctrl;
            let assoc_text = text.filter(|_| assoc).map(|t| {
                t.chars()
                    .map(|c| (c as u32).to_string())
                    .collect::<Vec<_>>()
                    .join(":")
            });
            if mp != 1 || !ev.is_empty() || assoc_text.is_some() {
                s.push_str(&format!(";{mp}{ev}"));
            }
            if let Some(t) = assoc_text {
                s.push_str(&format!(";{t}"));
            }
            s.push('u');
            self.reported.insert(key);
            return Some(s.into_bytes());
        }
        // Legacy, or Kitty's disambiguate mode for keys that produce text.
        if m.ctrl {
            let c = base_char(key)?;
            let c = if m.shift && c == '2' { '@' } else { c };
            let b = ctrl_byte(c)?;
            return Some(if m.alt { vec![0x1b, b] } else { vec![b] });
        }
        let t = text?;
        let mut out = Vec::new();
        if m.alt {
            out.push(0x1b);
        }
        out.extend_from_slice(t.as_bytes());
        Some(out)
    }

    /// Text with no key event, like an input method commit.
    pub fn text(&self, t: &str) -> Vec<u8> {
        t.as_bytes().to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Modifiers = Modifiers::NONE;
    const SHIFT: Modifiers = Modifiers::SHIFT;
    const CTRL: Modifiers = Modifiers::CTRL;
    const ALT: Modifiers = Modifiers::ALT;

    fn press(
        e: &mut Encoder,
        k: Key,
        m: Modifiers,
        t: Option<&str>,
        mode: TermMode,
    ) -> Option<Vec<u8>> {
        e.key(k, true, false, m, t, mode)
    }

    fn kitty(flags: u32) -> TermMode {
        let mut m = TermMode::empty();
        if flags & 1 != 0 {
            m |= TermMode::DISAMBIGUATE_ESC_CODES;
        }
        if flags & 2 != 0 {
            m |= TermMode::REPORT_EVENT_TYPES;
        }
        if flags & 4 != 0 {
            m |= TermMode::REPORT_ALTERNATE_KEYS;
        }
        if flags & 8 != 0 {
            m |= TermMode::REPORT_ALL_KEYS_AS_ESC;
        }
        if flags & 16 != 0 {
            m |= TermMode::REPORT_ASSOCIATED_TEXT;
        }
        m
    }

    /// Estonian layout: Shift plus the key left of 1 is dead_tilde. Pressed twice, it composes `~`.
    /// egui reports the key by its physical position (Backtick), the first press without text.
    #[test]
    fn dead_tilde_twice_types_tilde_in_every_mode() {
        for flags in [0, 1, 1 | 2, 1 | 2 | 4, 1 | 2 | 4 | 8, 31] {
            let mode = kitty(flags);
            let mut e = Encoder::default();
            assert_eq!(
                press(&mut e, Key::Backtick, SHIFT, None, mode),
                None,
                "dead key press, flags {flags}"
            );
            assert_eq!(
                e.key(Key::Backtick, false, false, SHIFT, None, mode),
                None,
                "dead key release, flags {flags}"
            );
            let out = press(&mut e, Key::Backtick, SHIFT, Some("~"), mode).unwrap();
            if flags & 8 == 0 {
                assert_eq!(out, b"~", "flags {flags}");
            } else {
                let s = String::from_utf8(out).unwrap();
                assert!(s.starts_with("\x1b[126"), "flags {flags}: {s:?}");
            }
        }
    }

    #[test]
    fn dead_key_then_letter_composes() {
        let mut e = Encoder::default();
        assert_eq!(
            press(&mut e, Key::Backtick, NONE, None, TermMode::empty()),
            None
        );
        assert_eq!(
            press(&mut e, Key::S, NONE, Some("š"), TermMode::empty()),
            Some("š".as_bytes().to_vec())
        );
    }

    #[test]
    fn plain_text_and_layout_characters() {
        let mut e = Encoder::default();
        assert_eq!(
            press(&mut e, Key::A, NONE, Some("a"), TermMode::empty()),
            Some(b"a".to_vec())
        );
        assert_eq!(
            press(&mut e, Key::OpenBracket, NONE, Some("ü"), kitty(1)),
            Some("ü".as_bytes().to_vec())
        );
        assert_eq!(
            press(&mut e, Key::Num7, NONE, Some("{"), kitty(1)),
            Some(b"{".to_vec())
        );
    }

    #[test]
    fn legacy_controls() {
        let mut e = Encoder::default();
        let l = TermMode::empty();
        assert_eq!(press(&mut e, Key::C, CTRL, None, l), Some(vec![3]));
        assert_eq!(press(&mut e, Key::Space, CTRL, None, l), Some(vec![0]));
        assert_eq!(
            press(&mut e, Key::B, ALT, Some("b"), l),
            Some(b"\x1bb".to_vec())
        );
        assert_eq!(
            press(&mut e, Key::Enter, NONE, None, l),
            Some(b"\r".to_vec())
        );
        assert_eq!(
            press(&mut e, Key::Tab, SHIFT, None, l),
            Some(b"\x1b[Z".to_vec())
        );
        assert_eq!(
            press(&mut e, Key::ArrowUp, NONE, None, l),
            Some(b"\x1b[A".to_vec())
        );
        assert_eq!(
            press(&mut e, Key::ArrowUp, NONE, None, TermMode::APP_CURSOR),
            Some(b"\x1bOA".to_vec())
        );
        assert_eq!(
            press(&mut e, Key::ArrowLeft, CTRL, None, l),
            Some(b"\x1b[1;5D".to_vec())
        );
        assert_eq!(
            press(&mut e, Key::Delete, NONE, None, l),
            Some(b"\x1b[3~".to_vec())
        );
        assert_eq!(
            press(&mut e, Key::F1, NONE, None, l),
            Some(b"\x1bOP".to_vec())
        );
        assert_eq!(
            press(&mut e, Key::F5, SHIFT, None, l),
            Some(b"\x1b[15;2~".to_vec())
        );
        assert_eq!(e.key(Key::A, false, false, NONE, None, l), None);
    }

    #[test]
    fn kitty_protocol() {
        let mut e = Encoder::default();
        assert_eq!(
            press(&mut e, Key::Escape, NONE, None, kitty(1)),
            Some(b"\x1b[27u".to_vec())
        );
        assert_eq!(
            press(&mut e, Key::C, CTRL, None, kitty(1)),
            Some(b"\x1b[99;5u".to_vec())
        );
        assert_eq!(
            press(&mut e, Key::Enter, NONE, None, kitty(1)),
            Some(b"\r".to_vec())
        );
        assert_eq!(
            press(&mut e, Key::Enter, SHIFT, None, kitty(1)),
            Some(b"\x1b[13;2u".to_vec())
        );
        assert_eq!(
            press(&mut e, Key::A, NONE, Some("a"), kitty(1 | 8)),
            Some(b"\x1b[97u".to_vec())
        );
        assert_eq!(
            e.key(Key::A, false, false, NONE, None, kitty(1 | 2 | 8)),
            Some(b"\x1b[97;1:3u".to_vec())
        );
        assert_eq!(
            press(&mut e, Key::A, SHIFT, Some("A"), kitty(1 | 4 | 8)),
            Some(b"\x1b[97:65;2u".to_vec())
        );
        assert_eq!(
            press(&mut e, Key::A, NONE, Some("a"), kitty(31)),
            Some(b"\x1b[97;1;97u".to_vec())
        );
        assert_eq!(
            press(&mut e, Key::ArrowUp, CTRL, None, kitty(1)),
            Some(b"\x1b[1;5A".to_vec())
        );
        assert_eq!(
            e.key(Key::ArrowUp, false, false, NONE, None, kitty(1 | 2)),
            Some(b"\x1b[1;1:3A".to_vec())
        );
        assert_eq!(
            e.key(Key::Enter, false, false, NONE, None, kitty(1 | 2)),
            None
        );
    }
}
