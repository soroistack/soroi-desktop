//! Finds the sequences that the VT parser drops, before it sees the bytes: shell integration
//! marks (OSC 133), the working folder (OSC 7) and Kitty graphics commands (APC G).
//! OSC sequences still go on to the parser. APC sequences do not.

use std::ops::Range;

/// The largest APC we keep. A Kitty graphics chunk holds at most 4096 bytes of data.
const APC_MAX: usize = 1 << 20;
/// OSC sequences we read are short. Longer ones (OSC 52 with a big clipboard) pass unread.
const OSC_MAX: usize = 4096;

#[derive(Debug, Clone, PartialEq)]
pub enum Mark {
    /// OSC 133 A: a prompt starts.
    PromptStart,
    /// OSC 133 B: the prompt ends and the command line starts.
    CommandStart,
    /// OSC 133 C: the command runs and its output starts.
    OutputStart,
    /// OSC 133 D: the command ended.
    CommandEnd(Option<i32>),
    Cwd(String),
    Graphics(Vec<u8>),
}

#[derive(Debug, PartialEq)]
pub enum Seg {
    Bytes(Range<usize>),
    /// An ESC held back at the end of the previous read.
    Esc,
    Mark(Mark),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Ground,
    Esc,
    Osc,
    OscEsc,
    Apc,
    ApcEsc,
}

pub struct Scanner {
    state: State,
    buf: Vec<u8>,
    /// The last read ended in ESC. It goes to the parser only when it does not start an APC.
    held_esc: bool,
}

impl Default for Scanner {
    fn default() -> Self {
        Scanner {
            state: State::Ground,
            buf: Vec::new(),
            held_esc: false,
        }
    }
}

impl Scanner {
    /// Splits one read into byte ranges for the parser and marks, in stream order.
    pub fn feed(&mut self, data: &[u8], out: &mut Vec<Seg>) {
        out.clear();
        // Start of the bytes not yet given to the parser.
        let mut pass = 0;
        if self.held_esc {
            self.held_esc = false;
            if data.first() != Some(&b'_') {
                out.push(Seg::Esc);
            }
        }
        for (i, &b) in data.iter().enumerate() {
            match self.state {
                State::Ground => {
                    if b == 0x1b {
                        self.state = State::Esc;
                    }
                }
                State::OscEsc if b == b'\\' => {
                    self.finish_osc(out, &mut pass, i + 1);
                }
                State::Esc | State::OscEsc => match b {
                    b']' => {
                        self.state = State::Osc;
                        self.buf.clear();
                    }
                    b'_' => {
                        self.state = State::Apc;
                        self.buf.clear();
                        // The ESC is at i - 1, or was held back from the previous read.
                        if i >= 1 {
                            push_bytes(out, pass..i - 1);
                        }
                        pass = i + 1;
                    }
                    0x1b => self.state = State::Esc,
                    _ => self.state = State::Ground,
                },
                State::Osc => match b {
                    0x07 => self.finish_osc(out, &mut pass, i + 1),
                    0x1b => self.state = State::OscEsc,
                    0x18 | 0x1a => self.state = State::Ground,
                    _ => {
                        if self.buf.len() < OSC_MAX {
                            self.buf.push(b);
                        }
                    }
                },
                State::Apc => match b {
                    0x1b => self.state = State::ApcEsc,
                    0x18 | 0x1a => {
                        self.state = State::Ground;
                        pass = i + 1;
                    }
                    _ => {
                        if self.buf.len() < APC_MAX {
                            self.buf.push(b);
                        }
                    }
                },
                State::ApcEsc => {
                    if b == b'\\' {
                        self.state = State::Ground;
                        pass = i + 1;
                        let body = std::mem::take(&mut self.buf);
                        if body.first() == Some(&b'G') {
                            out.push(Seg::Mark(Mark::Graphics(body[1..].to_vec())));
                        }
                    } else {
                        if self.buf.len() < APC_MAX {
                            self.buf.extend_from_slice(&[0x1b, b]);
                        }
                        self.state = State::Apc;
                    }
                }
            }
        }
        match self.state {
            State::Apc | State::ApcEsc => {}
            State::Esc if data.last() == Some(&0x1b) => {
                self.held_esc = true;
                push_bytes(out, pass..data.len() - 1);
            }
            _ => push_bytes(out, pass..data.len()),
        }
    }

    fn finish_osc(&mut self, out: &mut Vec<Seg>, pass: &mut usize, end: usize) {
        self.state = State::Ground;
        let Some(mark) = parse_osc(&self.buf) else {
            return;
        };
        push_bytes(out, *pass..end);
        *pass = end;
        out.push(Seg::Mark(mark));
    }
}

fn push_bytes(out: &mut Vec<Seg>, r: Range<usize>) {
    if r.is_empty() {
        return;
    }
    if let Some(Seg::Bytes(last)) = out.last_mut()
        && last.end == r.start
    {
        last.end = r.end;
        return;
    }
    out.push(Seg::Bytes(r));
}

fn parse_osc(body: &[u8]) -> Option<Mark> {
    let s = std::str::from_utf8(body).ok()?;
    if let Some(rest) = s.strip_prefix("133;") {
        let mut parts = rest.split(';');
        return match parts.next()? {
            "A" => Some(Mark::PromptStart),
            "B" => Some(Mark::CommandStart),
            "C" => Some(Mark::OutputStart),
            "D" => Some(Mark::CommandEnd(parts.next().and_then(|c| c.parse().ok()))),
            _ => None,
        };
    }
    if let Some(url) = s.strip_prefix("7;") {
        return Some(Mark::Cwd(file_url_path(url)?));
    }
    None
}

/// `file://host/some%20dir` to `/some dir`.
fn file_url_path(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("file://")
        .or_else(|| url.strip_prefix("kitty-shell-cwd://"))?;
    let path = &rest[rest.find('/')?..];
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(v) = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?, 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(sc: &mut Scanner, data: &[u8]) -> (Vec<u8>, Vec<Mark>) {
        let mut segs = Vec::new();
        sc.feed(data, &mut segs);
        let mut bytes = Vec::new();
        let mut marks = Vec::new();
        for s in segs {
            match s {
                Seg::Bytes(r) => bytes.extend_from_slice(&data[r]),
                Seg::Esc => bytes.push(0x1b),
                Seg::Mark(m) => marks.push(m),
            }
        }
        (bytes, marks)
    }

    #[test]
    fn plain_text_passes() {
        let mut sc = Scanner::default();
        assert_eq!(
            run(&mut sc, b"hello \x1b[31mred"),
            (b"hello \x1b[31mred".to_vec(), vec![])
        );
    }

    #[test]
    fn prompt_marks_keep_order_and_pass_on() {
        let mut sc = Scanner::default();
        let (bytes, marks) = run(&mut sc, b"a\x1b]133;A\x07$ \x1b]133;B\x1b\\ls");
        assert_eq!(bytes, b"a\x1b]133;A\x07$ \x1b]133;B\x1b\\ls".to_vec());
        assert_eq!(marks, vec![Mark::PromptStart, Mark::CommandStart]);
        let (_, marks) = run(&mut sc, b"\x1b]133;D;2\x07");
        assert_eq!(marks, vec![Mark::CommandEnd(Some(2))]);
    }

    #[test]
    fn cwd_is_decoded() {
        let mut sc = Scanner::default();
        let (_, marks) = run(&mut sc, b"\x1b]7;file://host/home/me/my%20dir\x07");
        assert_eq!(marks, vec![Mark::Cwd("/home/me/my dir".into())]);
    }

    #[test]
    fn graphics_apc_is_removed() {
        let mut sc = Scanner::default();
        let (bytes, marks) = run(&mut sc, b"x\x1b_Ga=T,f=100;AAAA\x1b\\y");
        assert_eq!(bytes, b"xy".to_vec());
        assert_eq!(marks, vec![Mark::Graphics(b"a=T,f=100;AAAA".to_vec())]);
    }

    #[test]
    fn apc_split_over_reads() {
        let mut sc = Scanner::default();
        let (b1, m1) = run(&mut sc, b"x\x1b_Ga=T;AB");
        let (b2, m2) = run(&mut sc, b"CD\x1b");
        let (b3, m3) = run(&mut sc, b"\\z");
        assert_eq!((b1, b2, b3), (b"x".to_vec(), vec![], b"z".to_vec()));
        assert!(m1.is_empty() && m2.is_empty());
        assert_eq!(m3, vec![Mark::Graphics(b"a=T;ABCD".to_vec())]);
    }

    #[test]
    fn esc_at_read_end_before_apc() {
        let mut sc = Scanner::default();
        let (b1, _) = run(&mut sc, b"x\x1b");
        let (b2, m2) = run(&mut sc, b"_Gq=1;\x1b\\y");
        assert_eq!(b1, b"x".to_vec());
        assert_eq!(b2, b"y".to_vec());
        assert_eq!(m2, vec![Mark::Graphics(b"q=1;".to_vec())]);
        let (b3, _) = run(&mut sc, b"\x1b");
        let (b4, _) = run(&mut sc, b"[31m");
        assert_eq!((b3, b4), (vec![], b"\x1b[31m".to_vec()));
    }

    #[test]
    fn osc_esc_then_new_sequence() {
        let mut sc = Scanner::default();
        let (bytes, marks) = run(&mut sc, b"\x1b]0;title\x1b\\\x1b]133;C\x07out");
        assert_eq!(bytes, b"\x1b]0;title\x1b\\\x1b]133;C\x07out".to_vec());
        assert_eq!(marks, vec![Mark::OutputStart]);
    }
}
