//! The emoji picker: names and keywords from assets/emoji, the last used emojis and the skin tone.

pub mod page;

use std::path::PathBuf;
use std::sync::LazyLock;

use crate::items::{Accent, Action, Item, Page, Run, Visual};
use crate::theme::parts::Icon;

const MAX_RECENT: usize = 2 * page::COLS;

/// Settings key, name and Unicode modifier. The first one is the plain yellow emoji.
pub const TONES: [(&str, &str, &str); 6] = [
    ("default", "Default", ""),
    ("light", "Light", "\u{1f3fb}"),
    ("medium-light", "Medium Light", "\u{1f3fc}"),
    ("medium", "Medium", "\u{1f3fd}"),
    ("medium-dark", "Medium Dark", "\u{1f3fe}"),
    ("dark", "Dark", "\u{1f3ff}"),
];

#[derive(Debug)]
pub struct Emoji {
    pub text: &'static str,
    /// The emoji with "_" where the skin tone modifier goes. Empty when it has no skin tones.
    toned: &'static str,
    pub name: &'static str,
    /// Names like "thumbsup", separated by spaces.
    pub codes: &'static str,
    tags: &'static str,
    pub group: &'static str,
}

impl Emoji {
    pub fn with_tone(&self, tone: usize) -> String {
        match TONES[tone].2 {
            "" => self.text.into(),
            _ if self.toned.is_empty() => self.text.into(),
            modifier => self.toned.replace('_', modifier),
        }
    }
}

/// Every emoji, in the usual keyboard order.
pub static ALL: LazyLock<Vec<Emoji>> =
    LazyLock::new(|| include_str!("../../../assets/emoji/emoji.tsv").lines().filter_map(parse).collect());

fn parse(line: &'static str) -> Option<Emoji> {
    let mut f = line.split('\t');
    let group = match f.next()? {
        "0" => "Smileys",
        "1" => "People",
        "3" => "Animals and Nature",
        "4" => "Food and Drink",
        "5" => "Travel and Places",
        "6" => "Activities",
        "7" => "Objects",
        "8" => "Symbols",
        _ => "Flags",
    };
    Some(Emoji { group, text: f.next()?, toned: f.next()?, name: f.next()?, codes: f.next()?, tags: f.next()? })
}

/// How well one lower case word matches, 0 is best. None when it does not match.
fn level(word: &str, e: &Emoji) -> Option<u8> {
    let name = e.name.to_lowercase();
    let mut names = name.split([' ', '-', ':', ',']).chain(e.codes.split([' ', '_']));
    if name == word || e.codes.split(' ').any(|c| c == word) {
        Some(0)
    } else if names.clone().any(|n| n == word) {
        Some(1)
    } else if e.tags.split(' ').any(|t| t == word) {
        Some(2)
    } else if names.any(|n| n.starts_with(word)) {
        Some(3)
    } else if e.tags.split(' ').any(|t| t.starts_with(word)) {
        Some(4)
    } else {
        name.contains(word).then_some(5)
    }
}

/// The emojis that match every word of the query. The ones used last come first, then the best matches.
pub fn search(query: &str, all: &[&'static Emoji], recent: &[&'static Emoji]) -> Vec<&'static Emoji> {
    let q = query.trim().trim_matches(':').to_lowercase();
    let mut found: Vec<_> = all
        .iter()
        .filter_map(|&e| {
            let whole = level(&q, e).filter(|&l| l == 0);
            let l = whole.or_else(|| q.split_whitespace().map(|w| level(w, e)).try_fold(0, |a, l| Some(l?.max(a))))?;
            // A match inside a word, like "cat" in "location", is too weak to jump the queue.
            let used = recent.iter().position(|r| r.text == e.text).filter(|_| l < 5).unwrap_or(usize::MAX);
            Some(((used, l), e))
        })
        .collect();
    found.sort_by_key(|(key, _)| *key);
    found.into_iter().map(|(_, e)| e).collect()
}

fn path() -> Option<PathBuf> {
    Some(dirs::state_dir().or_else(dirs::data_dir)?.join("beacon").join("emoji"))
}

/// The last used emojis, newest first, without a skin tone.
fn recent() -> Vec<&'static Emoji> {
    let text = path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    text.lines().filter_map(|l| ALL.iter().find(|e| e.text == l)).collect()
}

/// Puts the emoji first in the list of used ones.
pub fn remember(text: &str) {
    let Some(p) = path() else { return };
    let mut list: Vec<&str> = recent().iter().map(|e| e.text).filter(|&t| t != text).collect();
    list.insert(0, text);
    list.truncate(MAX_RECENT);
    let write = || -> std::io::Result<()> {
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&p, list.join("\n") + "\n")
    };
    if let Err(e) = write() {
        eprintln!("beacon: cannot save the used emojis to {}: {e}", p.display());
    }
}

pub fn item() -> Item {
    Item {
        id: "emoji:picker".into(),
        title: "Emoji Picker".into(),
        subtitle: "Beacon".into(),
        keywords: ["emoji", "emoticon", "smiley", "symbols"].map(String::from).to_vec(),
        visual: Visual::Glyph(Icon::Smile, Accent::Gold),
        kind: "Command",
        actions: vec![Action::new("Emoji Picker", Icon::Smile, Run::Page(Page::Emoji)).hint("Enter")],
    }
}

/// What Ctrl+K lists for an emoji.
pub fn actions(e: &'static Emoji, tone: usize) -> Vec<Action> {
    let next = (tone + 1) % TONES.len();
    let pick = |paste| Run::Emoji { base: e.text, text: e.with_tone(tone), paste };
    vec![
        Action::new("Paste", Icon::Clipboard, pick(true)).hint("Enter"),
        Action::new("Copy", Icon::Copy, pick(false)).hint("Ctrl Enter"),
        Action::new(format!("Next Skin Tone: {}", TONES[next].1), Icon::Palette, Run::SkinTone(next)).hint("Ctrl T"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(q: &str, recent: &[&'static Emoji]) -> Vec<&'static str> {
        search(q, &ALL.iter().collect::<Vec<_>>(), recent).iter().map(|e| e.text).collect()
    }

    #[test]
    fn finds_names_and_keywords() {
        assert_eq!(find("thumbs", &[])[..2], ["👍", "👎"]);
        assert_eq!(find("heart", &[])[0], "❤️");
        assert!(find("laugh", &[]).contains(&"😂"));
        assert_eq!(find(":thumbsup:", &[])[0], "👍");
        assert_eq!(find("Thumbs DOWN", &[])[0], "👎");
        assert!(find("qqzz", &[]).is_empty());
    }

    #[test]
    fn used_emojis_come_first() {
        let blue = ALL.iter().find(|e| e.text == "💙").unwrap();
        assert_eq!(find("heart", &[blue])[..2], ["💙", "❤️"]);
        assert!(!find("thumbs", &[blue]).contains(&"💙"));
    }

    #[test]
    fn skin_tone_goes_where_unicode_wants_it() {
        let get = |t: &str| ALL.iter().find(|e| e.text == t).unwrap();
        assert_eq!(get("👍").with_tone(3), "👍🏽");
        assert_eq!(get("👩‍💻").with_tone(5), "👩🏿‍💻");
        assert_eq!(get("🧑‍🤝‍🧑").with_tone(1), "🧑🏻‍🤝‍🧑🏻");
        assert_eq!(get("👍").with_tone(0), "👍");
        assert_eq!(get("🔥").with_tone(3), "🔥");
    }
}
