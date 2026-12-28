//! Keys and their `<C-x>` names.

use eframe::egui::{self, Modifiers};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Code {
    Char(char),
    Esc,
    Enter,
    Tab,
    BackTab,
    Backspace,
    Delete,
    Insert,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    F(u8),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Key {
    pub code: Code,
    pub ctrl: bool,
    pub alt: bool,
}

/// What a dot repeat or a macro replays.
#[derive(Clone, PartialEq, Debug)]
pub enum Input {
    Key(Key),
    /// Text that goes in as it is: a paste or an accepted completion.
    Text(String),
    /// Removes characters before the cursor, for an accepted completion.
    Erase(usize),
}

const NAMES: &[(&str, Code)] = &[
    ("Esc", Code::Esc),
    ("CR", Code::Enter),
    ("Enter", Code::Enter),
    ("Tab", Code::Tab),
    ("S-Tab", Code::BackTab),
    ("BS", Code::Backspace),
    ("Del", Code::Delete),
    ("Insert", Code::Insert),
    ("Up", Code::Up),
    ("Down", Code::Down),
    ("Left", Code::Left),
    ("Right", Code::Right),
    ("Home", Code::Home),
    ("End", Code::End),
    ("PageUp", Code::PageUp),
    ("PageDown", Code::PageDown),
    ("Space", Code::Char(' ')),
    ("leader", Code::Char(' ')),
    ("lt", Code::Char('<')),
    ("Bar", Code::Char('|')),
];

impl Key {
    pub const fn new(code: Code) -> Key {
        Key { code, ctrl: false, alt: false }
    }
    pub const fn ch(c: char) -> Key {
        Key::new(Code::Char(c))
    }
    pub const fn ctrl(c: char) -> Key {
        Key { code: Code::Char(c), ctrl: true, alt: false }
    }
    pub const ESC: Key = Key::new(Code::Esc);
    pub const ENTER: Key = Key::new(Code::Enter);

    /// The character a plain key types.
    pub fn char(self) -> Option<char> {
        match self.code {
            Code::Char(c) if !self.ctrl && !self.alt => Some(c),
            _ => None,
        }
    }

    pub fn is_ctrl(self, c: char) -> bool {
        self == Key::ctrl(c)
    }

    /// The key of a press that types no text. Letters and signs count only with Ctrl or Alt.
    pub fn from_egui(key: egui::Key, m: Modifiers) -> Option<Key> {
        use egui::Key as K;
        let code = match key {
            K::Escape => Code::Esc,
            K::Enter => Code::Enter,
            K::Tab if m.shift => Code::BackTab,
            K::Tab => Code::Tab,
            K::Backspace => Code::Backspace,
            K::Delete => Code::Delete,
            K::Insert => Code::Insert,
            K::ArrowUp => Code::Up,
            K::ArrowDown => Code::Down,
            K::ArrowLeft => Code::Left,
            K::ArrowRight => Code::Right,
            K::Home => Code::Home,
            K::End => Code::End,
            K::PageUp => Code::PageUp,
            K::PageDown => Code::PageDown,
            // On a Mac Option types other characters.
            _ if m.ctrl || (m.alt && !cfg!(target_os = "macos")) => Code::Char(typed(key, m.shift && !m.ctrl)?),
            k => Code::F(k.name().strip_prefix('F')?.parse().ok()?),
        };
        // Ctrl+[ is Escape and Ctrl+M is Enter, as in Vim.
        match code {
            Code::Char('[') if m.ctrl => return Some(Key::ESC),
            Code::Char('m') if m.ctrl => return Some(Key::ENTER),
            _ => {}
        }
        let plain = matches!(code, Code::Tab | Code::BackTab | Code::Esc);
        Some(Key { code, ctrl: m.ctrl && !plain, alt: m.alt })
    }

    pub fn show(self) -> String {
        let name = match self.code {
            Code::Char(' ') => "Space".into(),
            Code::Char('<') => "lt".into(),
            Code::Char(c) if !self.ctrl && !self.alt => return c.to_string(),
            Code::Char(c) => c.to_string(),
            Code::F(n) => format!("F{n}"),
            c => NAMES.iter().find(|n| n.1 == c).map_or("?", |n| n.0).to_string(),
        };
        format!("<{}{}{name}>", if self.ctrl { "C-" } else { "" }, if self.alt { "M-" } else { "" })
    }
}

/// The character of a key on a US layout.
fn typed(k: egui::Key, shift: bool) -> Option<char> {
    use egui::Key as K;
    let name = k.name();
    let c = match k {
        K::Space => ' ',
        K::Minus => '-',
        K::Equals => '=',
        K::Plus => '+',
        K::OpenBracket => '[',
        K::CloseBracket => ']',
        K::Backslash => '\\',
        K::Semicolon => ';',
        K::Colon => ':',
        K::Quote => '\'',
        K::Comma => ',',
        K::Period => '.',
        K::Slash => '/',
        K::Questionmark => '?',
        K::Backtick => '`',
        K::Pipe => '|',
        _ if name.len() == 1 => name.chars().next()?,
        _ => return None,
    };
    Some(if shift { c } else { c.to_ascii_lowercase() })
}

/// Reads `<leader>sf`, `<C-w>v` or plain keys.
pub fn parse_keys(s: &str) -> Vec<Key> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        if c == '<'
            && let Some(end) = rest.find('>')
            && let Some(k) = named(&rest[1..end])
        {
            out.push(k);
            rest = &rest[end + 1..];
            continue;
        }
        out.push(match c {
            '\n' => Key::ENTER,
            '\t' => Key::new(Code::Tab),
            '\x1b' => Key::ESC,
            c => Key::ch(c),
        });
        rest = &rest[c.len_utf8()..];
    }
    out
}

fn named(s: &str) -> Option<Key> {
    let mut k = Key::ch(' ');
    let mut s = s;
    loop {
        let (head, tail) = (s.get(..2)?, s.get(2..)?);
        if tail.is_empty() || !matches!(head, "C-" | "c-" | "M-" | "A-") {
            break;
        }
        if head.eq_ignore_ascii_case("C-") {
            k.ctrl = true
        } else {
            k.alt = true
        }
        s = tail;
        if s.len() == 1 {
            k.code = Code::Char(s.chars().next()?.to_ascii_lowercase());
            return Some(k);
        }
    }
    if let Some((_, c)) = NAMES.iter().find(|n| n.0.eq_ignore_ascii_case(s)) {
        k.code = *c;
        return Some(k);
    }
    let n = s.strip_prefix(['F', 'f'])?.parse().ok()?;
    k.code = Code::F(n);
    Some(k)
}

pub fn show_keys(keys: &[Key]) -> String {
    keys.iter().map(|k| k.show()).collect::<String>().replacen("<Space>", "<leader>", 1)
}

/// Keys for people: `Space g v` or `Ctrl+W v`.
pub fn pretty(keys: &[Key]) -> String {
    let one = |k: &Key| {
        let name = match k.code {
            Code::Char(' ') => "Space".into(),
            Code::Char(c) if k.ctrl => c.to_ascii_uppercase().to_string(),
            Code::Char(c) => c.to_string(),
            Code::F(n) => format!("F{n}"),
            c => NAMES.iter().find(|n| n.1 == c).map_or("?", |n| n.0).to_string(),
        };
        format!("{}{}{name}", if k.ctrl { "Ctrl+" } else { "" }, if k.alt { "Alt+" } else { "" })
    };
    keys.iter().map(one).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_names_go_both_ways() {
        let k = parse_keys("<leader>s<C-w>v<CR><lt>a>");
        assert_eq!(k[0], Key::ch(' '));
        assert_eq!(k[2], Key::ctrl('w'));
        assert_eq!(k[4], Key::ENTER);
        assert_eq!(k[5], Key::ch('<'));
        assert_eq!(k[7], Key::ch('>'));
        assert_eq!(show_keys(&parse_keys("<leader>sf")), "<leader>sf");
    }
}
