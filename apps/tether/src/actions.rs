//! What a shortcut or a palette entry does, and the default shortcuts.
//! Names and defaults follow Kitty, so a `map` line written for Kitty works as it is.

use eframe::egui::{Key, Modifiers};

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Copy,
    Paste,
    NewTab,
    CloseTab,
    NextTab,
    PrevTab,
    MoveTabForward,
    MoveTabBackward,
    GotoTab(usize),
    /// A new pane next to the focused one. `None` splits along the longer side.
    Split(Option<SplitDir>),
    ClosePane,
    NextPane,
    PrevPane,
    GotoPane(usize),
    ZoomPane,
    FontBigger,
    FontSmaller,
    FontReset,
    ScrollLineUp,
    ScrollLineDown,
    ScrollPageUp,
    ScrollPageDown,
    ScrollHome,
    ScrollEnd,
    PrevPrompt,
    NextPrompt,
    LastOutput,
    Scrollback,
    Search,
    Palette,
    Settings,
    EditConfig,
    ReloadConfig,
    Feedback,
    Fullscreen,
    NewWindow,
    ClearScrollback,
    Reset,
    SendText(String),
    /// Swallows the key.
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitDir {
    /// The new pane goes to the right.
    Right,
    /// The new pane goes below.
    Down,
}

impl Action {
    pub fn parse(s: &str) -> Option<Action> {
        let mut words = s.split_whitespace();
        let name = words.next()?;
        let rest: Vec<&str> = words.collect();
        let arg = rest.first().copied().unwrap_or("");
        Some(match name {
            "copy_to_clipboard" | "copy_or_interrupt" | "copy_and_clear_or_interrupt" => {
                Action::Copy
            }
            "paste_from_clipboard" | "paste_from_selection" => Action::Paste,
            "new_tab" | "new_tab_with_cwd" => Action::NewTab,
            "close_tab" => Action::CloseTab,
            "next_tab" => Action::NextTab,
            "previous_tab" => Action::PrevTab,
            "move_tab_forward" => Action::MoveTabForward,
            "move_tab_backward" => Action::MoveTabBackward,
            "goto_tab" => Action::GotoTab(arg.parse::<usize>().ok()?.max(1) - 1),
            "new_window" | "new_window_with_cwd" => Action::Split(None),
            "launch" => {
                let loc = rest.iter().find_map(|w| w.strip_prefix("--location="));
                match (rest.contains(&"--type=tab"), loc) {
                    (true, _) => Action::NewTab,
                    (_, Some("vsplit")) => Action::Split(Some(SplitDir::Right)),
                    (_, Some("hsplit")) => Action::Split(Some(SplitDir::Down)),
                    _ => Action::Split(None),
                }
            }
            "split_right" => Action::Split(Some(SplitDir::Right)),
            "split_down" => Action::Split(Some(SplitDir::Down)),
            "close_window" | "close_window_with_confirmation" => Action::ClosePane,
            "next_window" => Action::NextPane,
            "previous_window" => Action::PrevPane,
            "first_window" => Action::GotoPane(0),
            "second_window" => Action::GotoPane(1),
            "third_window" => Action::GotoPane(2),
            "fourth_window" => Action::GotoPane(3),
            "fifth_window" => Action::GotoPane(4),
            "sixth_window" => Action::GotoPane(5),
            "seventh_window" => Action::GotoPane(6),
            "eighth_window" => Action::GotoPane(7),
            "ninth_window" => Action::GotoPane(8),
            "toggle_layout" | "zoom_pane" => Action::ZoomPane,
            "change_font_size" => {
                let delta = rest.get(1).copied().unwrap_or(arg);
                if delta == "0" {
                    Action::FontReset
                } else if delta.starts_with('-') {
                    Action::FontSmaller
                } else {
                    Action::FontBigger
                }
            }
            "increase_font_size" => Action::FontBigger,
            "decrease_font_size" => Action::FontSmaller,
            "restore_font_size" => Action::FontReset,
            "scroll_line_up" => Action::ScrollLineUp,
            "scroll_line_down" => Action::ScrollLineDown,
            "scroll_page_up" => Action::ScrollPageUp,
            "scroll_page_down" => Action::ScrollPageDown,
            "scroll_home" => Action::ScrollHome,
            "scroll_end" => Action::ScrollEnd,
            "scroll_to_prompt" => {
                if arg.starts_with('-') {
                    Action::PrevPrompt
                } else {
                    Action::NextPrompt
                }
            }
            "show_last_command_output" | "show_last_visited_command_output" => Action::LastOutput,
            "show_scrollback" => Action::Scrollback,
            "search" | "search_scrollback" => Action::Search,
            "command_palette" => Action::Palette,
            "settings" => Action::Settings,
            "edit_config_file" => Action::EditConfig,
            "load_config_file" => Action::ReloadConfig,
            "send_feedback" => Action::Feedback,
            "toggle_fullscreen" => Action::Fullscreen,
            "new_os_window" | "new_os_window_with_cwd" => Action::NewWindow,
            "clear_terminal" => match arg {
                "reset" => Action::Reset,
                _ => Action::ClearScrollback,
            },
            "send_text" => Action::SendText(unescape(
                rest.get(1..)
                    .map(|r| r.join(" "))
                    .unwrap_or_default()
                    .as_str(),
            )),
            "no_op" | "discard_event" => Action::Nothing,
            _ => return None,
        })
    }

    /// The palette lists these, in this order.
    pub const PALETTE: &[(&'static str, &'static str)] = &[
        ("New tab", "new_tab"),
        ("Split right", "split_right"),
        ("Split down", "split_down"),
        ("Close pane", "close_window"),
        ("Close tab", "close_tab"),
        ("Zoom pane", "zoom_pane"),
        ("Search scrollback", "search"),
        ("Open last command output", "show_last_command_output"),
        ("Open scrollback in pager", "show_scrollback"),
        ("Jump to previous prompt", "scroll_to_prompt -1"),
        ("Jump to next prompt", "scroll_to_prompt 1"),
        ("Copy", "copy_to_clipboard"),
        ("Paste", "paste_from_clipboard"),
        ("Bigger font", "increase_font_size"),
        ("Smaller font", "decrease_font_size"),
        ("Reset font size", "restore_font_size"),
        ("Settings", "settings"),
        ("Edit config file", "edit_config_file"),
        ("Reload config file", "load_config_file"),
        ("Send feedback", "send_feedback"),
        ("Clear scrollback", "clear_terminal scrollback"),
        ("Reset terminal", "clear_terminal reset"),
        ("Toggle fullscreen", "toggle_fullscreen"),
        ("New window", "new_os_window"),
        ("Next tab", "next_tab"),
        ("Previous tab", "previous_tab"),
        ("Move tab forward", "move_tab_forward"),
        ("Move tab backward", "move_tab_backward"),
        ("Next pane", "next_window"),
        ("Previous pane", "previous_window"),
    ];
}

/// `\x1b`, `\n`, `\r`, `\t` and `\\` in `send_text`.
fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('e') => out.push('\x1b'),
            Some('x') => {
                let hex: String = [it.next(), it.next()].into_iter().flatten().collect();
                if let Ok(v) = u8::from_str_radix(&hex, 16) {
                    out.push(v as char);
                }
            }
            Some(o) => out.push(o),
            None => out.push('\\'),
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Combo {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub sup: bool,
    pub key: Key,
}

impl Combo {
    /// `ctrl+shift+t`, `kitty_mod+enter`, `cmd+c`.
    pub fn parse(s: &str, kitty_mod: (bool, bool, bool, bool)) -> Option<Combo> {
        let mut c = Combo {
            ctrl: false,
            shift: false,
            alt: false,
            sup: false,
            key: Key::Escape,
        };
        let mut key = None;
        let parts: Vec<&str> = s.split('+').collect();
        for (i, p) in parts.iter().enumerate() {
            let last = i == parts.len() - 1;
            match p.to_ascii_lowercase().as_str() {
                "ctrl" | "control" | "⌃" if !last => c.ctrl = true,
                "shift" | "⇧" if !last => c.shift = true,
                "alt" | "opt" | "option" | "⌥" if !last => c.alt = true,
                "super" | "cmd" | "command" | "⌘" | "meta" if !last => c.sup = true,
                "kitty_mod" if !last => {
                    c.ctrl |= kitty_mod.0;
                    c.shift |= kitty_mod.1;
                    c.alt |= kitty_mod.2;
                    c.sup |= kitty_mod.3;
                }
                name => key = key_by_name(name),
            }
        }
        c.key = key?;
        Some(c)
    }

    pub fn matches(&self, key: Key, m: Modifiers) -> bool {
        self.key == key
            && self.ctrl == m.ctrl
            && self.shift == m.shift
            && self.alt == m.alt
            && self.sup == m.mac_cmd
    }
}

pub fn parse_mods(s: &str) -> (bool, bool, bool, bool) {
    let mut m = (false, false, false, false);
    for p in s.split('+') {
        match p.trim().to_ascii_lowercase().as_str() {
            "ctrl" | "control" => m.0 = true,
            "shift" => m.1 = true,
            "alt" | "opt" | "option" => m.2 = true,
            "super" | "cmd" | "command" => m.3 = true,
            _ => {}
        }
    }
    m
}

pub fn key_by_name(name: &str) -> Option<Key> {
    let k = match name {
        "enter" | "return" => Key::Enter,
        "tab" => Key::Tab,
        "space" => Key::Space,
        "backspace" => Key::Backspace,
        "delete" => Key::Delete,
        "insert" => Key::Insert,
        "escape" | "esc" => Key::Escape,
        "up" => Key::ArrowUp,
        "down" => Key::ArrowDown,
        "left" => Key::ArrowLeft,
        "right" => Key::ArrowRight,
        "home" => Key::Home,
        "end" => Key::End,
        "page_up" | "pageup" => Key::PageUp,
        "page_down" | "pagedown" => Key::PageDown,
        "equal" | "=" => Key::Equals,
        "plus" | "+" => Key::Plus,
        "minus" | "-" => Key::Minus,
        "comma" | "," => Key::Comma,
        "period" | "." => Key::Period,
        "slash" | "/" => Key::Slash,
        "backslash" | "\\" => Key::Backslash,
        "semicolon" | ";" => Key::Semicolon,
        "apostrophe" | "'" => Key::Quote,
        "grave" | "grave_accent" | "`" => Key::Backtick,
        "left_bracket" | "[" => Key::OpenBracket,
        "right_bracket" | "]" => Key::CloseBracket,
        other => {
            if let Some(n) = other.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
                return f_key(n);
            }
            return Key::from_name(&other.to_ascii_uppercase()).or_else(|| Key::from_name(other));
        }
    };
    Some(k)
}

fn f_key(n: u8) -> Option<Key> {
    const F: [Key; 24] = [
        Key::F1,
        Key::F2,
        Key::F3,
        Key::F4,
        Key::F5,
        Key::F6,
        Key::F7,
        Key::F8,
        Key::F9,
        Key::F10,
        Key::F11,
        Key::F12,
        Key::F13,
        Key::F14,
        Key::F15,
        Key::F16,
        Key::F17,
        Key::F18,
        Key::F19,
        Key::F20,
        Key::F21,
        Key::F22,
        Key::F23,
        Key::F24,
    ];
    F.get(n.checked_sub(1)? as usize).copied()
}

/// Kitty's defaults, with `kitty_mod` as Ctrl+Shift. Ctrl+Shift+P is the palette and
/// Ctrl+Shift+F is search, where Kitty has hint and window-move shortcuts.
pub const DEFAULTS: &[(&str, &str)] = &[
    ("kitty_mod+c", "copy_to_clipboard"),
    ("kitty_mod+v", "paste_from_clipboard"),
    ("shift+insert", "paste_from_selection"),
    ("kitty_mod+t", "new_tab"),
    ("kitty_mod+q", "close_tab"),
    ("kitty_mod+right", "next_tab"),
    ("kitty_mod+left", "previous_tab"),
    ("ctrl+tab", "next_tab"),
    ("ctrl+shift+tab", "previous_tab"),
    ("kitty_mod+.", "move_tab_forward"),
    ("kitty_mod+,", "move_tab_backward"),
    ("kitty_mod+enter", "new_window"),
    ("kitty_mod+w", "close_window"),
    ("kitty_mod+]", "next_window"),
    ("kitty_mod+[", "previous_window"),
    ("kitty_mod+1", "first_window"),
    ("kitty_mod+2", "second_window"),
    ("kitty_mod+3", "third_window"),
    ("kitty_mod+4", "fourth_window"),
    ("kitty_mod+5", "fifth_window"),
    ("kitty_mod+6", "sixth_window"),
    ("kitty_mod+7", "seventh_window"),
    ("kitty_mod+8", "eighth_window"),
    ("kitty_mod+9", "ninth_window"),
    ("kitty_mod+l", "toggle_layout"),
    ("kitty_mod+equal", "change_font_size all +2.0"),
    ("kitty_mod+plus", "change_font_size all +2.0"),
    ("kitty_mod+minus", "change_font_size all -2.0"),
    ("kitty_mod+backspace", "change_font_size all 0"),
    ("ctrl+equal", "change_font_size all +2.0"),
    ("ctrl+minus", "change_font_size all -2.0"),
    ("ctrl+0", "change_font_size all 0"),
    ("kitty_mod+up", "scroll_line_up"),
    ("kitty_mod+k", "scroll_line_up"),
    ("kitty_mod+down", "scroll_line_down"),
    ("kitty_mod+j", "scroll_line_down"),
    ("kitty_mod+page_up", "scroll_page_up"),
    ("shift+page_up", "scroll_page_up"),
    ("kitty_mod+page_down", "scroll_page_down"),
    ("shift+page_down", "scroll_page_down"),
    ("kitty_mod+home", "scroll_home"),
    ("kitty_mod+end", "scroll_end"),
    ("kitty_mod+z", "scroll_to_prompt -1"),
    ("kitty_mod+x", "scroll_to_prompt 1"),
    ("kitty_mod+g", "show_last_command_output"),
    ("kitty_mod+h", "show_scrollback"),
    ("kitty_mod+f", "search"),
    ("kitty_mod+p", "command_palette"),
    ("kitty_mod+f2", "edit_config_file"),
    ("kitty_mod+f5", "load_config_file"),
    ("kitty_mod+f11", "toggle_fullscreen"),
    ("kitty_mod+n", "new_os_window"),
    ("kitty_mod+delete", "clear_terminal reset"),
];

#[cfg(test)]
mod tests {
    use super::*;

    const KM: (bool, bool, bool, bool) = (true, true, false, false);

    #[test]
    fn combos_parse() {
        let c = Combo::parse("kitty_mod+t", KM).unwrap();
        assert!(c.ctrl && c.shift && !c.alt && c.key == Key::T);
        let c = Combo::parse("ctrl+shift+page_up", KM).unwrap();
        assert_eq!(c.key, Key::PageUp);
        let c = Combo::parse("alt+f4", KM).unwrap();
        assert!(c.alt && c.key == Key::F4);
        let c = Combo::parse("kitty_mod+]", KM).unwrap();
        assert_eq!(c.key, Key::CloseBracket);
        assert!(Combo::parse("ctrl+shift+nonsense", KM).is_none());
    }

    #[test]
    fn every_default_parses() {
        for (k, a) in DEFAULTS {
            assert!(Combo::parse(k, KM).is_some(), "{k}");
            assert!(Action::parse(a).is_some(), "{a}");
        }
        for (_, a) in Action::PALETTE {
            assert!(Action::parse(a).is_some(), "{a}");
        }
    }

    #[test]
    fn kitty_actions_parse() {
        assert_eq!(
            Action::parse("launch --location=vsplit --cwd=current"),
            Some(Action::Split(Some(SplitDir::Right)))
        );
        assert_eq!(Action::parse("goto_tab 3"), Some(Action::GotoTab(2)));
        assert_eq!(
            Action::parse("change_font_size all -2.0"),
            Some(Action::FontSmaller)
        );
        assert_eq!(
            Action::parse("send_text all \\x1b[A"),
            Some(Action::SendText("\x1b[A".into()))
        );
    }
}
