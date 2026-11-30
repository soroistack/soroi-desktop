//! Fuzzy matching for the root list.

use crate::items::Item;

/// How well `q` matches `text`, from 0 to 100. None when it does not match at all. `q` is lower case.
pub fn text_score(q: &str, text: &str) -> Option<f32> {
    if q.is_empty() {
        return Some(0.0);
    }
    let s = text.to_lowercase();
    if s == q {
        return Some(100.0);
    }
    if s.starts_with(q) {
        return Some(85.0 + 10.0 * q.len() as f32 / s.len() as f32);
    }
    let starts = word_starts(&s);
    if starts.iter().any(|&i| s[i..].starts_with(q)) {
        return Some(70.0);
    }
    let initials: String = starts.iter().filter_map(|&i| s[i..].chars().next()).collect();
    if q.chars().count() >= 2 && initials.starts_with(q) {
        return Some(62.0);
    }
    if s.contains(q) {
        return Some(55.0);
    }
    // Loose matches must start a word and stay close together. Else "tel" finds "qT v4l2 tEst utiLity".
    subsequence_gaps(q, &s, &starts)
        .filter(|&g| g < 2 * q.chars().count())
        .map(|gaps| (35.0 - 2.0 * gaps as f32).max(8.0))
}

/// Byte offsets where words start: at the beginning and after a space, dash, dot, slash or underscore.
fn word_starts(s: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let mut prev: Option<char> = None;
    for (i, c) in s.char_indices() {
        let start = match prev {
            None => true,
            Some(p) => matches!(p, ' ' | '-' | '_' | '.' | '/' | '(') && c.is_alphanumeric(),
        };
        if start {
            out.push(i);
        }
        prev = Some(c);
    }
    out
}

/// Fewest skipped chars when `q` appears in `s` in order, starting at one of the word `starts`.
fn subsequence_gaps(q: &str, s: &str, starts: &[usize]) -> Option<usize> {
    let first = q.chars().next()?;
    let rest = &q[first.len_utf8()..];
    starts
        .iter()
        .filter(|&&i| s[i..].starts_with(first))
        .filter_map(|&i| gaps_in(rest, &s[i + first.len_utf8()..]))
        .min()
}

fn gaps_in(q: &str, s: &str) -> Option<usize> {
    let mut gaps = 0;
    let mut it = s.chars();
    for qc in q.chars() {
        loop {
            if it.next()? == qc {
                break;
            }
            gaps += 1;
        }
    }
    Some(gaps)
}

/// The best match over the title, keywords and subtitle. Keywords and subtitle count for less.
fn field_score(q: &str, item: &Item) -> Option<f32> {
    let title = text_score(q, &item.title);
    let keyword =
        item.keywords.iter().filter_map(|k| text_score(q, k)).filter(|s| *s >= 60.0).fold(None, max).map(|s| s * 0.75);
    let subtitle = text_score(q, &item.subtitle).filter(|s| *s >= 60.0).map(|s| s * 0.6);
    [title, keyword, subtitle].into_iter().flatten().fold(None, max)
}

fn max(a: Option<f32>, b: f32) -> Option<f32> {
    Some(a.map_or(b, |a| a.max(b)))
}

/// Match score for a whole query. A query of several words matches when each word matches.
pub fn score(query: &str, item: &Item) -> Option<f32> {
    let q = query.trim().to_lowercase();
    if let Some(s) = field_score(&q, item) {
        return Some(s);
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    if words.len() < 2 {
        return None;
    }
    let mut total = 0.0;
    for w in &words {
        total += field_score(w, item)?;
    }
    Some(0.8 * total / words.len() as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::Visual;

    fn item(title: &str, keywords: &[&str]) -> Item {
        Item {
            id: title.into(),
            title: title.into(),
            subtitle: String::new(),
            keywords: keywords.iter().map(|k| k.to_string()).collect(),
            visual: Visual::App(String::new()),
            kind: "Application",
            actions: Vec::new(),
        }
    }

    #[test]
    fn better_matches_score_higher() {
        let exact = text_score("kitty", "Kitty").unwrap();
        let prefix = text_score("kit", "Kitty").unwrap();
        let word = text_score("code", "Visual Studio Code").unwrap();
        let initials = text_score("vsc", "Visual Studio Code").unwrap();
        let inside = text_score("tty", "Kitty").unwrap();
        let fuzzy = text_score("ktty", "Kitty").unwrap();
        assert!(exact > prefix && prefix > word && word > initials && initials > inside && inside > fuzzy);
        assert_eq!(text_score("xyz", "Kitty"), None);
        assert_eq!(text_score("tel", "Qt V4L2 test Utility"), None);
    }

    #[test]
    fn keywords_match_but_count_less() {
        let browser = item("Firefox", &["web", "browser"]);
        let title = score("firefox", &browser).unwrap();
        let kw = score("browser", &browser).unwrap();
        assert!(kw > 0.0 && kw < title);
        assert_eq!(score("ser", &browser), None);
    }

    #[test]
    fn every_word_of_a_query_must_match() {
        let sys = item("System Monitor", &["process", "task"]);
        assert!(score("monitor process", &sys).is_some());
        assert!(score("monitor banana", &sys).is_none());
    }
}
