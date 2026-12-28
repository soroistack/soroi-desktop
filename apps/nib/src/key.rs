//! Keys and their `<C-x>` names.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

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

    pub fn from_event(e: KeyEvent) -> Option<Key> {
        let mut ctrl = e.modifiers.contains(KeyModifiers::CONTROL);
        let shift = e.modifiers.contains(KeyModifiers::SHIFT);
        let code = match e.code {
            KeyCode::Char(c) if ctrl => Code::Char(c.to_ascii_lowercase()),
            KeyCode::Char(c) if shift && c.is_ascii_lowercase() => Code::Char(c.to_ascii_uppercase()),
            KeyCode::Char(c) => Code::Char(c),
            KeyCode::Esc => Code::Esc,
            KeyCode::Enter => Code::Enter,
            KeyCode::Tab if shift => Code::BackTab,
            KeyCode::Tab => Code::Tab,
            KeyCode::BackTab => Code::BackTab,
            KeyCode::Backspace => Code::Backspace,
            KeyCode::Delete => Code::Delete,
            KeyCode::Insert => Code::Insert,
            KeyCode::Up => Code::Up,
            KeyCode::Down => Code::Down,
            KeyCode::Left => Code::Left,
            KeyCode::Right => Code::Right,
            KeyCode::Home => Code::Home,
            KeyCode::End => Code::End,
            KeyCode::PageUp => Code::PageUp,
            KeyCode::PageDown => Code::PageDown,
            KeyCode::F(n) => Code::F(n),
            _ => return None,
        };
        // Ctrl+[ is Escape, as in every terminal.
        if ctrl && code == Code::Char('[') {
            return Some(Key::ESC);
        }
        if ctrl && matches!(code, Code::Char('m')) {
            return Some(Key::ENTER);
        }
        if matches!(code, Code::Tab | Code::BackTab | Code::Esc) {
            ctrl = false;
        }
        Some(Key { code, ctrl, alt: e.modifiers.contains(KeyModifiers::ALT) })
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
