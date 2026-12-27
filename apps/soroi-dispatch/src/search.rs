//! Finds tasks by the words you type: in the title, ticket, folder, first message and chat.

use std::ops::Range;

use crate::model::{Kind, Task};

/// Where a hit's words were found. A lower place ranks higher.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Place {
    Title,
    Ticket,
    Folder,
    Prompt,
    Chat,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub id: u64,
    pub place: Place,
    /// One line from where the words are, cut around the first one. Empty for a title hit.
    pub snippet: String,
    pub archived: bool,
    /// How many of the words the best field holds. The whole phrase counts one more.
    pub strength: usize,
}

const MAX_HITS: usize = 200;
/// Characters a snippet keeps before the first match.
const BEFORE: usize = 30;
const SNIPPET: usize = 160;
/// About how many title characters a search row shows.
const TITLE_SHOWN: usize = 60;

/// The query's words, lower case. Every one must be somewhere in a task for it to match.
pub fn words(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

/// Tasks that hold every word, best first: by place, then open tasks before archived ones,
/// then the last changed first. No words: the open tasks, last changed first.
pub fn find(tasks: &[Task], query: &str) -> Vec<Hit> {
    let words = words(query);
    let mut hits: Vec<(Hit, i64)> = if words.is_empty() {
        tasks
            .iter()
            .filter(|t| !t.archived)
            .map(|t| {
                (Hit { id: t.id, place: Place::Title, snippet: String::new(), archived: false, strength: 0 }, t.updated)
            })
            .collect()
    } else {
        let phrase = words.join(" ");
        tasks.iter().filter_map(|t| hit(t, &words, &phrase).map(|h| (h, t.updated))).collect()
    };
    hits.sort_by_key(|(h, updated)| {
        (std::cmp::Reverse(h.strength), h.place, h.archived, std::cmp::Reverse(*updated), std::cmp::Reverse(h.id))
    });
    hits.truncate(MAX_HITS);
    hits.into_iter().map(|(h, _)| h).collect()
}

fn fields(t: &Task) -> Vec<(Place, String)> {
    let mut v = vec![
        (Place::Title, t.title.clone()),
        (Place::Ticket, t.ticket.clone()),
        (Place::Folder, crate::format::tilde(&t.cwd)),
        (Place::Prompt, t.prompt.clone()),
    ];
    // The newest chat first, so the snippet shows the latest place the words came up.
    v.extend(t.log.iter().rev().filter(|e| e.kind != Kind::Outcome).map(|e| (Place::Chat, e.text.clone())));
    v
}

fn hit(t: &Task, words: &[String], phrase: &str) -> Option<Hit> {
    let fields = fields(t);
    let lower: Vec<String> = fields.iter().map(|(_, s)| s.to_lowercase()).collect();
    if !words.iter().all(|w| lower.iter().any(|f| f.contains(w.as_str()))) {
        return None;
    }
    // The best field holds the most words, the whole phrase most of all. Fields come best place first.
    let strength =
        |f: &String| words.iter().filter(|w| f.contains(w.as_str())).count() + usize::from(f.contains(phrase));
    let (at, best) = lower.iter().enumerate().map(|(i, f)| (i, strength(f))).rev().max_by_key(|(_, k)| *k)?;
    let (place, text) = &fields[at];
    // A title match past what the row shows gets a snippet too, so you see why it matched.
    let hidden =
        |title: &str| marks(title, words).first().is_some_and(|r| title[..r.start].chars().count() > TITLE_SHOWN);
    let snippet = if *place == Place::Title && !hidden(text) { String::new() } else { snippet(text, words) };
    Some(Hit { id: t.id, place: *place, snippet, archived: t.archived, strength: best })
}

/// One line of `text` around the first of `words` it holds, with "…" where it was cut.
pub fn snippet(text: &str, words: &[String]) -> String {
    let one = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let first = words.iter().filter_map(|w| ranges(&one, w).into_iter().next()).map(|r| r.start).min().unwrap_or(0);
    let chars: Vec<(usize, char)> = one.char_indices().collect();
    let at = chars.iter().position(|(i, _)| *i >= first).unwrap_or(0);
    let start = at.saturating_sub(BEFORE);
    let end = (start + SNIPPET).min(chars.len());
    let mut s: String = chars[start..end].iter().map(|(_, c)| c).collect();
    if start > 0 {
        s = format!("\u{2026}{}", s.trim_start());
    }
    if end < chars.len() {
        s = format!("{}\u{2026}", s.trim_end());
    }
    s
}

/// Where `word` (lower case) is in `text`, ignoring case. Byte ranges in `text`, not overlapping.
pub fn ranges(text: &str, word: &str) -> Vec<Range<usize>> {
    let needle: Vec<char> = word.chars().collect();
    let mut out = Vec::new();
    if needle.is_empty() {
        return out;
    }
    let mut from = 0;
    while from < text.len() {
        let found =
            text[from..].char_indices().find_map(|(i, _)| match_at(text, from + i, &needle).map(|e| from + i..e));
        let Some(r) = found else { break };
        from = r.end;
        out.push(r);
    }
    out
}

/// The end of `needle` when `text` has it at `start`, ignoring case.
fn match_at(text: &str, start: usize, needle: &[char]) -> Option<usize> {
    let mut want = needle.iter().peekable();
    for (i, c) in text[start..].char_indices() {
        for l in c.to_lowercase() {
            match want.next() {
                Some(w) if *w == l => {}
                _ => return None,
            }
        }
        if want.peek().is_none() {
            return Some(start + i + c.len_utf8());
        }
    }
    None
}

/// The ranges of every word in `text`, sorted and merged, for highlighting.
pub fn marks(text: &str, words: &[String]) -> Vec<Range<usize>> {
    let mut all: Vec<Range<usize>> = words.iter().flat_map(|w| ranges(text, w)).collect();
    all.sort_by_key(|r| r.start);
    let mut out: Vec<Range<usize>> = Vec::new();
    for r in all {
        match out.last_mut() {
            Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
            _ => out.push(r),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Entry;

    fn task(id: u64, title: &str, chat: &[&str]) -> Task {
        let mut t = Task::new(id, title, "/home/me/Code/soroi".into(), "first message");
        t.log = chat.iter().map(|s| Entry { kind: Kind::Claude, text: s.to_string(), at: 0 }).collect();
        t.updated = id as i64;
        t
    }

    #[test]
    fn every_word_must_match_somewhere() {
        let tasks = vec![task(1, "Fix login bug", &["the token expired"]), task(2, "Fix layout", &[])];
        let hits = find(&tasks, "fix token");
        assert_eq!(hits.iter().map(|h| h.id).collect::<Vec<_>>(), vec![1]);
    }

    #[test]
    fn title_hits_rank_above_chat_hits_and_archived_go_last() {
        let mut old = task(3, "Deploy notes", &[]);
        old.archived = true;
        let tasks = vec![task(1, "Other", &["deploy it now"]), task(2, "Deploy app", &[]), old];
        let hits = find(&tasks, "DEPLOY");
        assert_eq!(hits.iter().map(|h| h.id).collect::<Vec<_>>(), vec![2, 3, 1]);
        assert_eq!(hits[2].place, Place::Chat);
        assert_eq!(hits[2].snippet, "deploy it now");
    }

    #[test]
    fn words_together_in_one_field_rank_first() {
        let scattered = task(5, "Deploy app", &["the soroi part"]);
        let together = task(1, "Other", &["soroi deploy went fine"]);
        let hits = find(&[scattered, together], "soroi deploy");
        assert_eq!(hits.iter().map(|h| h.id).collect::<Vec<_>>(), vec![1, 5]);
    }

    #[test]
    fn empty_query_lists_open_tasks_newest_first() {
        let mut gone = task(3, "Gone", &[]);
        gone.archived = true;
        let tasks = vec![task(1, "A", &[]), task(2, "B", &[]), gone];
        assert_eq!(find(&tasks, "  ").iter().map(|h| h.id).collect::<Vec<_>>(), vec![2, 1]);
    }

    #[test]
    fn snippet_cuts_around_the_match() {
        let text = format!("{} needle {}", "a ".repeat(40), "b ".repeat(100));
        let s = snippet(&text, &["needle".into()]);
        assert!(s.starts_with('\u{2026}') && s.ends_with('\u{2026}'));
        assert!(s.contains("needle"));
    }

    #[test]
    fn ranges_ignore_case_and_keep_byte_offsets() {
        let text = "Õun ja ÕUN";
        let r = ranges(text, "õun");
        assert_eq!(r.len(), 2);
        assert_eq!(&text[r[1].clone()], "ÕUN");
        assert_eq!(marks("abcd", &["ab".into(), "bc".into()]), vec![0..3]);
    }
}
