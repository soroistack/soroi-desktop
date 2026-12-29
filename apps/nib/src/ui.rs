//! What the bar and the boxes over the text show: the mode, the next keys and Markdown.

use unicode_segmentation::UnicodeSegmentation;

use crate::color::{BOLD, Rgb, Style, UNDERLINE};
use crate::editor::{Editor, Mode};
use crate::grid::{fit, width};
use crate::key::{Key, parse_keys, show_keys};
use crate::keymap::{self, GROUPS, KEYS, Parsed};
use crate::paint::Span;
use crate::syntax::{self, Syntax};
use crate::text::{Pos, Text};

pub const KEY_HELP_MS: u64 = 200;

/// A line of a box, with colours.
pub type Rich = (String, Vec<Span>);

impl Editor {
    /// The name of the mode and its colour.
    pub fn mode_name(&self) -> (&'static str, Rgb) {
        let th = &self.theme;
        match self.mode {
            Mode::Normal if !self.pending.is_empty() && self.operator_waits() => ("Normal", th.gold),
            Mode::Normal | Mode::Command | Mode::Pick => ("Normal", th.rose),
            Mode::Insert => ("Insert", th.foam),
            Mode::Replace => ("Replace", th.love),
            Mode::Terminal => ("Terminal", th.gold),
            Mode::Visual('v') => ("Visual", th.iris),
            Mode::Visual('V') => ("Visual line", th.iris),
            Mode::Visual(_) => ("Visual block", th.iris),
        }
    }

    pub fn operator_waits(&self) -> bool {
        matches!(keymap::parse(&self.pending, 'n'), Parsed::More(n) if n > lead(&self.pending))
    }

    /// The number of the match under the cursor and of all matches.
    pub fn search_count(&mut self) -> Option<String> {
        let p = self.search.as_ref().filter(|_| self.highlight)?;
        let b = self.buf();
        let key = (b.id, b.version, p.source.clone());
        if self.counted.as_ref().is_none_or(|c| c.0 != key) {
            let hits: Vec<Pos> = p.all(&b.text, 0, b.text.len()).into_iter().map(|h| h.0).collect();
            self.counted = Some((key, hits));
        }
        let hits = &self.counted.as_ref()?.1;
        let at = hits.partition_point(|h| *h <= self.cur());
        Some(format!("{at}/{}", hits.len()))
    }

    /// The keys that can come next: the key, what it does and if more keys follow.
    pub fn next_keys(&self) -> Vec<(String, String, bool)> {
        let mode = if matches!(self.mode, Mode::Visual(_)) { 'v' } else { 'n' };
        let Parsed::More(n) = keymap::parse(&self.pending, mode) else { return vec![] };
        let head = lead(&self.pending);
        let rest = &self.pending[n..];
        let last = self.pending.last().and_then(|k| k.char());
        let one = |s: &str| fit(s.trim(), 60).replace('\t', " ");
        if rest == [Key::ch('"')] {
            let v = self.regs.list();
            return v.into_iter().map(|(c, r)| (c.to_string(), one(&r.text.replace('\n', "⏎")), false)).collect();
        }
        if matches!(last, Some('\'' | '`')) && rest.len() == 1 {
            let b = self.buf();
            let mut v: Vec<_> = b.marks.iter().map(|(c, p)| (c.to_string(), one(b.text.line(p.line)), false)).collect();
            v.sort();
            return v;
        }
        let waits = n > head;
        if !waits && rest.is_empty() {
            return vec![];
        }
        // After `i` or `a` comes a text object.
        let around = n > 0 && matches!(self.pending[n - 1].char(), Some('i' | 'a')) && (mode == 'v' || waits);
        if around {
            let mut v: Vec<_> =
                crate::object::KINDS.iter().map(|k| (k.0.to_string(), k.1.to_string(), false)).collect();
            if rest.is_empty() {
                v.push(("n".into(), "Next one".into(), true));
                v.push(("l".into(), "Last one".into(), true));
            }
            return v;
        }
        let m = if mode == 'n' && waits { 'o' } else { mode };
        let mut v: Vec<(String, String, bool)> = Vec::new();
        let own = self
            .settings
            .maps
            .iter()
            .filter(|x| x.0 == mode && !waits)
            .map(|x| (&x.1, format!("{} (yours)", show_keys(&x.2))));
        let all = KEYS.iter().filter(|e| e.modes.contains(m)).map(|e| (&e.keys, e.desc.to_string()));
        for (keys, desc) in own.chain(all) {
            if keys.len() <= rest.len() || !keys.starts_with(rest) {
                continue;
            }
            let k = keys[rest.len()].show();
            let more = keys.len() > rest.len() + 1;
            match v.iter_mut().find(|x| x.0 == k) {
                Some(x) if more && x.2 => {}
                Some(_) => {}
                None if more => {
                    let path = &keys[..rest.len() + 1];
                    let name = GROUPS.iter().find(|g| parse_keys(g.0) == path).map(|g| g.1.to_string());
                    let count = KEYS.iter().filter(|e| e.modes.contains(m) && e.keys.starts_with(path)).count();
                    v.push((k, name.unwrap_or_else(|| format!("{count} more")), true));
                }
                None => v.push((k, desc, false)),
            }
        }
        v.sort_by_key(|x| (x.2, x.0.to_lowercase()));
        v
    }

    /// Markdown as lines with colours. The marks themselves are left out.
    pub fn markdown(&mut self, s: &str, w: usize) -> Vec<Rich> {
        let th = self.theme;
        let mut out: Vec<Rich> = Vec::new();
        let mut lines = s.lines().peekable();
        while let Some(l) = lines.next() {
            let t = l.trim_start();
            if let Some(lang) = t.strip_prefix("```") {
                let mut code: Vec<&str> = Vec::new();
                while let Some(c) = lines.next_if(|c| !c.trim_start().starts_with("```")) {
                    code.push(c);
                }
                lines.next();
                out.extend(wrap_rich(&self.code(&code.join("\n"), lang.trim()), w));
                continue;
            }
            if t.len() >= 3 && t.chars().all(|c| matches!(c, '-' | '_' | '*')) {
                out.push(("─".repeat(w.min(40)), vec![(0..usize::MAX, Style::fg(th.hl_high))]));
                continue;
            }
            // Empty lines do not double.
            if t.is_empty() {
                if out.last().is_some_and(|l| !l.0.is_empty()) {
                    out.push(Rich::default());
                }
                continue;
            }
            let head = t.starts_with('#') && t.trim_start_matches('#').starts_with(' ');
            let (text, mut spans) = inline(if head { t.trim_start_matches('#').trim_start() } else { l }, &th);
            if head {
                spans.insert(0, (0..text.len(), Style::fg(th.foam).with(BOLD)));
            }
            out.extend(wrap_rich(&[(text, spans)], w));
        }
        while out.last().is_some_and(|l| l.0.is_empty()) {
            out.pop();
        }
        out
    }

    fn code(&mut self, s: &str, lang: &str) -> Vec<Rich> {
        let kind = syntax::by_name(lang);
        let text = Text::new(s);
        let mut spans = vec![Vec::new(); text.len()];
        if let Some(name) = syntax::needed(kind).first() {
            if syntax::ready(name).is_none() {
                let name = *name;
                self.spawn(move || {
                    syntax::load(name);
                    Box::new(|ed| ed.dirty = true)
                });
            } else if let Some(mut syn) = Syntax::new(kind, &text) {
                for (i, r) in syn.rows(&text, 0, 0..text.len()).iter().enumerate() {
                    spans[i] = r.iter().filter_map(|(r, n)| Some((r.clone(), self.theme.capture(n)?))).collect();
                }
            }
        }
        text.lines.into_iter().zip(spans).collect()
    }
}

/// How many keys at the start are a count and a register.
fn lead(keys: &[Key]) -> usize {
    let digits = |from: usize| {
        let d = |k: &Key, first: bool| k.char().is_some_and(|c| c.is_ascii_digit() && !(first && c == '0'));
        keys[from..].iter().enumerate().take_while(|(i, k)| d(k, *i == 0)).count()
    };
    let n = digits(0);
    if keys.get(n) == Some(&Key::ch('"')) && keys.len() > n + 1 { n + 2 + digits(n + 2) } else { n }
}

/// Breaks lines at spaces and keeps the colours.
pub fn wrap_rich(rows: &[Rich], max: usize) -> Vec<Rich> {
    let max = max.max(4);
    let mut out = Vec::new();
    for (s, spans) in rows {
        let mut from = 0;
        loop {
            let mut end = from;
            let mut w = 0;
            let mut space = None;
            for (i, c) in s[from..].grapheme_indices(true) {
                let cw = if c == "\t" { 4 } else { width(c) };
                if w + cw > max {
                    break;
                }
                w += cw;
                end = from + i + c.len();
                if c == " " && from + i > from {
                    space = Some(end);
                }
            }
            if end < s.len() && !s[end..].starts_with(' ') {
                end = space.unwrap_or(end);
            }
            let cut = |r: &Span| {
                let (a, b) = (r.0.start.max(from).min(end), r.0.end.min(end).max(from));
                (a < b).then(|| (a - from..b - from, r.1))
            };
            out.push((s[from..end].to_string(), spans.iter().filter_map(cut).collect()));
            from = end;
            while s[from..].starts_with(' ') {
                from += 1;
            }
            if from >= s.len() || end == 0 {
                break;
            }
        }
    }
    out
}

/// Code, bold text and links of a line of Markdown.
fn inline(s: &str, th: &crate::color::Theme) -> Rich {
    let mut out = String::new();
    let mut spans = Vec::new();
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        let closed = |open: &str| {
            let t = rest.strip_prefix(open)?;
            let n = t.find(open).filter(|n| *n > 0)?;
            Some((&t[..n], &t[n + open.len()..]))
        };
        let from = out.len();
        if c == '\\' && rest[1..].starts_with(|c: char| c.is_ascii_punctuation()) {
            out.push_str(&rest[1..2]);
            rest = &rest[2..];
        } else if let Some((t, after)) = closed("`") {
            out.push_str(t);
            spans.push((from..out.len(), Style::fg(th.gold)));
            rest = after;
        } else if let Some((t, after)) = closed("**").or_else(|| closed("__")) {
            let (t, inner) = inline(t, th);
            out.push_str(&t);
            spans.push((from..out.len(), Style::default().with(BOLD)));
            spans.extend(inner.into_iter().map(|(r, s)| (r.start + from..r.end + from, s)));
            rest = after;
        } else if c == '*'
            && !out.ends_with(|c: char| c.is_alphanumeric())
            && let Some((t, after)) = closed("*").filter(|(t, _)| t.trim() == *t)
        {
            let (t, inner) = inline(t, th);
            out.push_str(&t);
            spans.extend(inner.into_iter().map(|(r, s)| (r.start + from..r.end + from, s)));
            rest = after;
        } else if c == '['
            && let Some((t, after)) = rest[1..].split_once("](")
            && !t.contains(['[', ']'])
            && let Some((_, after)) = after.split_once(')')
        {
            out.push_str(t);
            spans.push((from..out.len(), Style::fg(th.iris).with(UNDERLINE)));
            rest = after;
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    (out, spans)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_loses_its_marks_and_wraps_at_spaces() {
        let th = crate::color::Theme::of(soroi_desktop_theme::Palette::RosePine);
        let (s, v) = inline("Use `a_b` or **c** *in* [docs](https://x.y) \\_z", &th);
        assert_eq!(s, "Use a_b or c in docs _z");
        assert_eq!(v[0].0, 4..7);
        let rows = wrap_rich(&[(s, v)], 12);
        let text: Vec<&str> = rows.iter().map(|r| r.0.as_str()).collect();
        assert_eq!(text, ["Use a_b or c", "in docs _z"]);
        assert_eq!(rows[1].1.last().unwrap().0, 3..7);
    }
}
