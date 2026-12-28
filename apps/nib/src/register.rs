//! Registers and the system clipboard.

use std::collections::HashMap;
use std::io::Write;
use std::process::{Child, Command, Stdio};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Shape {
    #[default]
    Chars,
    Lines,
    Block,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reg {
    /// Without the last newline for lines.
    pub text: String,
    pub shape: Shape,
}

#[derive(Default)]
pub struct Registers {
    map: HashMap<char, Reg>,
    /// The helper that holds our copy. While it runs, the clipboard is still ours.
    owner: Option<Child>,
    pub clipboard: bool,
}

fn copy_command() -> Option<(&'static str, &'static [&'static str])> {
    if cfg!(target_os = "macos") {
        return Some(("pbcopy", &[]));
    }
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        return Some(("wl-copy", &["--foreground", "--type", "text/plain"]));
    }
    std::env::var_os("DISPLAY").map(|_| ("xclip", &["-quiet", "-i", "-selection", "clipboard"][..]))
}

fn paste_command() -> Option<(&'static str, &'static [&'static str])> {
    if cfg!(target_os = "macos") {
        return Some(("pbpaste", &[]));
    }
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        return Some(("wl-paste", &["--no-newline"]));
    }
    std::env::var_os("DISPLAY").map(|_| ("xclip", &["-o", "-selection", "clipboard"][..]))
}

fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            s.push(if i <= c.len() { T[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    s
}

impl Registers {
    fn copy(&mut self, r: &Reg) {
        if !self.clipboard {
            return;
        }
        let text = if r.shape == Shape::Lines { format!("{}\n", r.text) } else { r.text.clone() };
        if let Some(mut old) = self.owner.take() {
            let _ = old.kill();
            let _ = old.wait();
        }
        let child = copy_command().and_then(|(c, args)| {
            Command::new(c).args(args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()
        });
        match child {
            Some(mut c) => {
                if let Some(mut i) = c.stdin.take() {
                    let _ = i.write_all(text.as_bytes());
                }
                self.owner = Some(c);
            }
            // No helper, like over SSH: the terminal can take the text itself.
            None => {
                let mut out = std::io::stdout();
                let _ = write!(out, "\x1b]52;c;{}\x07", base64(text.as_bytes()));
                let _ = out.flush();
            }
        }
    }

    fn read_clipboard(&mut self) -> Option<Reg> {
        if !self.clipboard {
            return None;
        }
        let ours = cfg!(not(target_os = "macos"))
            && self.owner.as_mut().is_some_and(|c| c.try_wait().is_ok_and(|s| s.is_none()));
        if ours {
            return None;
        }
        let (c, args) = paste_command()?;
        let out = Command::new(c).args(args).stderr(Stdio::null()).output().ok()?;
        if !out.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
        // Our own copy, read back from the system.
        if let Some(r) = self.map.get(&'"')
            && text.strip_suffix('\n').unwrap_or(&text) == r.text.strip_suffix('\n').unwrap_or(&r.text)
        {
            return Some(r.clone());
        }
        Some(match text.strip_suffix('\n') {
            Some(t) => Reg { text: t.into(), shape: Shape::Lines },
            None => Reg { text, shape: Shape::Chars },
        })
    }

    pub fn yank(&mut self, name: Option<char>, r: Reg) {
        if name == Some('_') {
            return;
        }
        if name.is_none_or(|n| n == '+' || n == '*' || n == '"') {
            self.map.insert('0', r.clone());
        }
        self.store(name, r);
    }

    /// `big`: more than a part of one line, which goes to `"1` and moves the older ones on.
    pub fn delete(&mut self, name: Option<char>, r: Reg, big: bool) {
        if name == Some('_') {
            return;
        }
        if name.is_none() || big {
            if big {
                for n in (1..9u8).rev() {
                    if let Some(old) = self.map.get(&((b'0' + n) as char)).cloned() {
                        self.map.insert((b'0' + n + 1) as char, old);
                    }
                }
                self.map.insert('1', r.clone());
            } else {
                self.map.insert('-', r.clone());
            }
        }
        self.store(name, r);
    }

    fn store(&mut self, name: Option<char>, r: Reg) {
        match name {
            None | Some('+' | '*' | '"') => {
                self.copy(&r);
                self.map.insert('"', r);
            }
            Some(c) if c.is_ascii_uppercase() => {
                let old = self.map.entry(c.to_ascii_lowercase()).or_default();
                if old.shape == Shape::Lines || r.shape == Shape::Lines {
                    old.shape = Shape::Lines;
                    old.text.push('\n');
                }
                old.text.push_str(&r.text);
                let all = old.clone();
                self.map.insert('"', all);
            }
            Some(c) => {
                self.map.insert(c, r.clone());
                self.map.insert('"', r);
            }
        }
    }

    pub fn get(&mut self, name: Option<char>) -> Option<Reg> {
        let c = name.unwrap_or('"').to_ascii_lowercase();
        if matches!(c, '"' | '+' | '*')
            && let Some(r) = self.read_clipboard()
        {
            return Some(r);
        }
        let c = if matches!(c, '+' | '*') { '"' } else { c };
        self.map.get(&c).cloned()
    }

    /// Fills a register without the clipboard, for macros and `:`.
    pub fn set(&mut self, c: char, text: String) {
        self.map.insert(c, Reg { text, shape: Shape::Chars });
    }

    pub fn list(&self) -> Vec<(char, &Reg)> {
        let mut v: Vec<_> = self.map.iter().map(|(c, r)| (*c, r)).collect();
        v.sort_by_key(|(c, _)| (*c != '"', *c));
        v
    }
}

impl Drop for Registers {
    /// The helper must outlive the editor, so the copied text stays. It ends by itself when something else is copied.
    fn drop(&mut self) {
        self.owner = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deletes_move_through_the_numbers() {
        let mut r = Registers::default();
        let reg = |s: &str| Reg { text: s.into(), shape: Shape::Lines };
        r.yank(None, reg("y"));
        r.delete(None, reg("a"), true);
        r.delete(None, reg("b"), true);
        assert_eq!(r.get(Some('0')).unwrap().text, "y");
        assert_eq!(r.get(Some('1')).unwrap().text, "b");
        assert_eq!(r.get(Some('2')).unwrap().text, "a");
        r.yank(Some('q'), reg("1"));
        r.yank(Some('Q'), reg("2"));
        assert_eq!(r.get(Some('q')).unwrap().text, "1\n2");
        assert_eq!(base64(b"nib!"), "bmliIQ==");
    }
}
