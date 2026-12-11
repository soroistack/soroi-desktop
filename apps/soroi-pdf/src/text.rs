//! Search and selection over the characters of a page. PDFium gives each character a box in the
//! page's display space; these functions only work on those boxes, so they are easy to test.

use crate::plan::Rect;

#[derive(Clone, Debug, PartialEq)]
pub struct Ch {
    pub c: char,
    /// x, y, width, height. Empty for characters PDFium adds itself, like line breaks.
    pub r: Rect,
}

fn fold(c: char) -> char {
    if c.is_whitespace() { ' ' } else { c.to_lowercase().next().unwrap_or(c) }
}

/// The boxes of chars `from..to`, merged into one box per line.
pub fn line_rects(chars: &[Ch], from: usize, to: usize) -> Vec<Rect> {
    let mut out: Vec<Rect> = Vec::new();
    for ch in chars.get(from..to.min(chars.len())).unwrap_or_default() {
        let [x, y, w, h] = ch.r;
        if w <= 0.0 || h <= 0.0 {
            continue;
        }
        if let Some(last) = out.last_mut() {
            let mid = y + h / 2.0;
            if mid > last[1] && mid < last[1] + last[3] && x >= last[0] - 1.0 {
                let right = (last[0] + last[2]).max(x + w);
                let top = last[1].min(y);
                let bottom = (last[1] + last[3]).max(y + h);
                *last = [last[0], top, right - last[0], bottom - top];
                continue;
            }
        }
        out.push([x, y, w, h]);
    }
    out
}

/// Every match of `query` on the page, as char ranges. Case and runs of spaces do not matter.
pub fn find(chars: &[Ch], query: &str) -> Vec<(usize, usize)> {
    let q: Vec<char> = query.split_whitespace().collect::<Vec<_>>().join(" ").chars().map(fold).collect();
    if q.is_empty() {
        return Vec::new();
    }
    // Collapses spaces in the page text too, remembering which char each folded char came from.
    let mut text: Vec<char> = Vec::with_capacity(chars.len());
    let mut from: Vec<usize> = Vec::with_capacity(chars.len());
    for (i, ch) in chars.iter().enumerate() {
        let c = fold(ch.c);
        if c == ' ' && text.last() == Some(&' ') {
            continue;
        }
        text.push(c);
        from.push(i);
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i + q.len() <= text.len() {
        if text[i..i + q.len()] == q[..] {
            out.push((from[i], from[i + q.len() - 1] + 1));
            i += q.len();
        } else {
            i += 1;
        }
    }
    out
}

/// The char closest to `p`, for starting and ending a selection. Only chars within `reach` points count.
pub fn nearest(chars: &[Ch], p: [f32; 2], reach: f32) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    for (i, ch) in chars.iter().enumerate() {
        let [x, y, w, h] = ch.r;
        if w <= 0.0 || h <= 0.0 {
            continue;
        }
        let dx = (x - p[0]).max(p[0] - (x + w)).max(0.0);
        // Distance across lines counts more, so a point between two lines picks the line it is on.
        let dy = (y - p[1]).max(p[1] - (y + h)).max(0.0) * 3.0;
        let d = dx + dy;
        if d <= reach && best.is_none_or(|(_, b)| d < b) {
            best = Some((i, d));
        }
    }
    best.map(|(i, _)| i)
}

/// Is `p` past the middle of char `i`? Then a selection that ends there includes it.
pub fn past_middle(chars: &[Ch], i: usize, p: [f32; 2]) -> bool {
    chars.get(i).is_some_and(|ch| p[0] > ch.r[0] + ch.r[2] / 2.0)
}

/// The text of chars `from..to`, with PDFium's line breaks as newlines.
pub fn text_of(chars: &[Ch], from: usize, to: usize) -> String {
    let mut s = String::new();
    for ch in chars.get(from..to.min(chars.len())).unwrap_or_default() {
        match ch.c {
            '\r' => {}
            '\n' => s.push('\n'),
            c => s.push(c),
        }
    }
    s.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(s: &str, y: f32) -> Vec<Ch> {
        s.chars().enumerate().map(|(i, c)| Ch { c, r: [10.0 + i as f32 * 6.0, y, 6.0, 12.0] }).collect()
    }

    fn page() -> Vec<Ch> {
        let mut chars = line("The tenant pays", 100.0);
        chars.push(Ch { c: '\r', r: [0.0; 4] });
        chars.push(Ch { c: '\n', r: [0.0; 4] });
        chars.extend(line("the  rent.", 120.0));
        chars
    }

    #[test]
    fn finds_across_lines_and_case() {
        let chars = page();
        let hits = find(&chars, "PAYS the");
        assert_eq!(hits.len(), 1);
        let (a, b) = hits[0];
        assert_eq!(text_of(&chars, a, b), "pays\nthe");
        assert_eq!(line_rects(&chars, a, b).len(), 2);
        assert_eq!(find(&chars, "the rent").len(), 1);
        assert_eq!(find(&chars, "the").len(), 2);
        assert!(find(&chars, "  ").is_empty());
    }

    #[test]
    fn picks_the_char_under_the_pointer() {
        let chars = page();
        assert_eq!(nearest(&chars, [11.0, 105.0], 4.0), Some(0));
        assert_eq!(nearest(&chars, [11.0, 125.0], 4.0), chars.iter().position(|c| c.r[1] == 120.0));
        assert_eq!(nearest(&chars, [500.0, 105.0], 4.0), None);
    }
}
