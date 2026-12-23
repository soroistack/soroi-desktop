//! Standard emojis: the names for search, finding them in text, and the Noto pictures.

use std::collections::HashMap;
use std::sync::LazyLock;

use crate::model::CustomEmoji;

pub struct Emoji {
    pub char: &'static str,
    pub label: &'static str,
    /// GitHub-style names like "thumbsup", with spaces between.
    names: &'static str,
    tags: &'static str,
    pub group: u8,
}

/// The same table as the web app: emojibase data without skin tones.
static TABLE: LazyLock<Vec<Emoji>> = LazyLock::new(|| {
    include_str!("../assets/emojis.tsv")
        .lines()
        .filter_map(|l| {
            let mut f = l.split('\t');
            Some(Emoji {
                char: f.next()?,
                label: f.next()?,
                names: f.next()?,
                tags: f.next()?,
                group: f.next()?.parse().ok()?,
            })
        })
        .collect()
});

/// Emojis by their first character, the longest first.
static STARTS: LazyLock<HashMap<char, Vec<&'static str>>> = LazyLock::new(|| {
    let mut map: HashMap<char, Vec<&str>> = HashMap::new();
    for e in TABLE.iter() {
        map.entry(e.char.chars().next().unwrap_or(' ')).or_default().push(e.char);
    }
    for list in map.values_mut() {
        list.sort_by_key(|e| std::cmp::Reverse(e.len()));
    }
    map
});

pub const GROUPS: [(u8, &str); 9] = [
    (0, "Smileys and emotion"),
    (1, "People and body"),
    (3, "Animals and nature"),
    (4, "Food and drink"),
    (5, "Travel and places"),
    (6, "Activities"),
    (7, "Objects"),
    (8, "Symbols"),
    (9, "Flags"),
];

/// Pictures that ship with the app. The others come from the Chat server.
const BUNDLED: &[(&str, &[u8])] = &[
    ("1f600", include_bytes!("../assets/emoji/1f600.webp")),
    ("1f604", include_bytes!("../assets/emoji/1f604.webp")),
    ("1f602", include_bytes!("../assets/emoji/1f602.webp")),
    ("1f642", include_bytes!("../assets/emoji/1f642.webp")),
    ("1f609", include_bytes!("../assets/emoji/1f609.webp")),
    ("1f60d", include_bytes!("../assets/emoji/1f60d.webp")),
    ("1f914", include_bytes!("../assets/emoji/1f914.webp")),
    ("1f605", include_bytes!("../assets/emoji/1f605.webp")),
    ("1f60e", include_bytes!("../assets/emoji/1f60e.webp")),
    ("1f622", include_bytes!("../assets/emoji/1f622.webp")),
    ("1f62e", include_bytes!("../assets/emoji/1f62e.webp")),
    ("1f621", include_bytes!("../assets/emoji/1f621.webp")),
    ("1f44d", include_bytes!("../assets/emoji/1f44d.webp")),
    ("1f44e", include_bytes!("../assets/emoji/1f44e.webp")),
    ("1f44b", include_bytes!("../assets/emoji/1f44b.webp")),
    ("1f44f", include_bytes!("../assets/emoji/1f44f.webp")),
    ("1f64f", include_bytes!("../assets/emoji/1f64f.webp")),
    ("1f4aa", include_bytes!("../assets/emoji/1f4aa.webp")),
    ("1f440", include_bytes!("../assets/emoji/1f440.webp")),
    ("1f64c", include_bytes!("../assets/emoji/1f64c.webp")),
    ("2764", include_bytes!("../assets/emoji/2764.webp")),
    ("1f49c", include_bytes!("../assets/emoji/1f49c.webp")),
    ("1f525", include_bytes!("../assets/emoji/1f525.webp")),
    ("2728", include_bytes!("../assets/emoji/2728.webp")),
    ("1f389", include_bytes!("../assets/emoji/1f389.webp")),
    ("1f680", include_bytes!("../assets/emoji/1f680.webp")),
    ("2705", include_bytes!("../assets/emoji/2705.webp")),
    ("274c", include_bytes!("../assets/emoji/274c.webp")),
    ("26a0", include_bytes!("../assets/emoji/26a0.webp")),
    ("1f4a1", include_bytes!("../assets/emoji/1f4a1.webp")),
    ("2615", include_bytes!("../assets/emoji/2615.webp")),
    ("1f35c", include_bytes!("../assets/emoji/1f35c.webp")),
    ("1f355", include_bytes!("../assets/emoji/1f355.webp")),
    ("1f370", include_bytes!("../assets/emoji/1f370.webp")),
    ("1f331", include_bytes!("../assets/emoji/1f331.webp")),
    ("2600", include_bytes!("../assets/emoji/2600.webp")),
    ("1f327", include_bytes!("../assets/emoji/1f327.webp")),
    ("2744", include_bytes!("../assets/emoji/2744.webp")),
    ("1f384", include_bytes!("../assets/emoji/1f384.webp")),
    ("1f4cc", include_bytes!("../assets/emoji/1f4cc.webp")),
    ("1f4ce", include_bytes!("../assets/emoji/1f4ce.webp")),
    ("1f4f7", include_bytes!("../assets/emoji/1f4f7.webp")),
    ("1f4bb", include_bytes!("../assets/emoji/1f4bb.webp")),
    ("1f41b", include_bytes!("../assets/emoji/1f41b.webp")),
    ("1f527", include_bytes!("../assets/emoji/1f527.webp")),
    ("1f4e6", include_bytes!("../assets/emoji/1f4e6.webp")),
    ("23f0", include_bytes!("../assets/emoji/23f0.webp")),
    ("1f4af", include_bytes!("../assets/emoji/1f4af.webp")),
];

pub fn bundled(key: &str) -> Option<&'static [u8]> {
    BUNDLED.iter().find(|(k, _)| *k == key).map(|(_, b)| *b)
}

pub fn all() -> &'static [Emoji] {
    &TABLE
}

/// The Noto file name of one emoji: code points in hex, without U+FE0F.
pub fn noto_key(emoji: &str) -> String {
    let points: Vec<String> = emoji
        .chars()
        .filter(|c| *c != '\u{fe0f}')
        .map(|c| format!("{:04x}", c as u32))
        .collect();
    points.join("_")
}

/// The length of the emoji at the start of `s`, with its skin tone, or None.
pub fn at_start(s: &str) -> Option<usize> {
    let found = STARTS.get(&s.chars().next()?)?.iter().find(|e| s.starts_with(**e))?;
    let tone = s[found.len()..].chars().next().filter(|c| ('\u{1f3fb}'..='\u{1f3ff}').contains(c));
    Some(found.len() + tone.map_or(0, char::len_utf8))
}

/// True for a body of up to 12 emojis and nothing else. Those show big.
pub fn only_emojis(s: &str) -> bool {
    let mut rest = s.trim();
    let mut count = 0;
    while !rest.is_empty() {
        let Some(len) = at_start(rest) else { return false };
        rest = rest[len..].trim_start();
        count += 1;
    }
    (1..=12).contains(&count)
}

/// A picked emoji: a character, or a workspace emoji as ":name:".
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub emoji: String,
    pub label: String,
}

pub fn custom_choice(e: &CustomEmoji) -> Choice {
    let name = format!(":{}:", e.name);
    Choice {
        emoji: name.clone(),
        label: name,
    }
}

pub fn choice(e: &Emoji) -> Choice {
    Choice {
        emoji: e.char.into(),
        label: e.label.into(),
    }
}

/// Best first: an exact name, an exact word, a name that starts with the query, a word that does,
/// then a name that contains it. Workspace emojis go first at each level, like in the web app.
pub fn search(query: &str, custom: &[CustomEmoji], limit: usize) -> Vec<Choice> {
    let wanted = query.trim().trim_matches(':').to_lowercase();
    if wanted.is_empty() {
        return Vec::new();
    }
    let rank = |names: &[&str], words: &[&str]| {
        if names.contains(&wanted.as_str()) {
            Some(0)
        } else if words.contains(&wanted.as_str()) {
            Some(1)
        } else if names.iter().any(|n| n.starts_with(&wanted)) {
            Some(2)
        } else if words.iter().any(|n| n.starts_with(&wanted)) {
            Some(3)
        } else {
            names.iter().any(|n| n.contains(&wanted)).then_some(4)
        }
    };
    let mut levels: [Vec<Choice>; 5] = Default::default();
    for e in custom {
        if let Some(l) = rank(&[&e.name], &[]) {
            levels[l].push(custom_choice(e));
        }
    }
    for e in TABLE.iter() {
        let names: Vec<&str> = std::iter::once(e.label)
            .chain(e.names.split(' ').filter(|n| !n.is_empty()))
            .collect();
        let words: Vec<&str> = e.label.split(' ').chain(e.tags.split(' ')).collect();
        if let Some(l) = rank(&names, &words) {
            levels[l].push(choice(e));
        }
    }
    levels.into_iter().flatten().take(limit).collect()
}

fn recent_path() -> Option<std::path::PathBuf> {
    Some(dirs::config_dir()?.join("soroi-chat").join("recent-emojis"))
}

pub fn load_recent() -> Vec<String> {
    let text = recent_path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    text.lines().map(str::to_string).collect()
}

pub fn save_recent(list: &[String]) {
    if let Some(p) = recent_path() {
        let _ = p.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(p, list.join("\n"));
    }
}

/// The list names emojis of the workspace, so it goes with the sign-in.
pub fn forget_recent() {
    if let Some(p) = recent_path() {
        let _ = std::fs::remove_file(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_whole_emojis() {
        assert_eq!(at_start("👨‍👩‍👧 x"), Some("👨‍👩‍👧".len()));
        assert_eq!(at_start("👍🏽!"), Some("👍🏽".len()));
        assert_eq!(at_start("1 a"), None);
        assert!(only_emojis("🎉 ❤️"));
        assert!(!only_emojis("🎉 a") && !only_emojis(""));
        assert_eq!(noto_key("❤️"), "2764");
        assert!(BUNDLED.iter().all(|(k, _)| TABLE.iter().any(|e| noto_key(e.char) == *k)));
    }

    #[test]
    fn search_puts_exact_names_first() {
        let custom = [CustomEmoji {
            id: "1".into(),
            name: "tada_cat".into(),
        }];
        let found = search("tada", &custom, 5);
        assert_eq!(found[0].emoji, "🎉");
        assert!(found.iter().any(|c| c.emoji == ":tada_cat:"));
    }
}
