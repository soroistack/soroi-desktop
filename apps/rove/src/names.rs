//! Puts the name of Rove where Chromium shows its own. The texts are in language files (.pak), so Rove uses changed
//! copies of them.

use std::fs;
use std::io::{Error, Result};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// Copies the language files of this computer to `to` and gives that folder. The copies stay until Chromium or Rove changes.
pub fn write(from: &Path, to: &Path) -> Result<PathBuf> {
    let changed = fs::metadata(from.join("en-US.pak"))?.modified()?.duration_since(UNIX_EPOCH).unwrap_or_default();
    let dir = to.join(format!("languages-{}-{}", env!("CARGO_PKG_VERSION"), changed.as_secs()));
    let languages = languages();
    let wanted = |name: &str| languages.iter().any(|l| name.starts_with(l.as_str()));
    fs::create_dir_all(&dir)?;
    for file in fs::read_dir(from)?.flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        let copy = dir.join(&name);
        if !name.ends_with(".pak") || !wanted(&name) || copy.exists() {
            continue;
        }
        let bytes =
            rename(&fs::read(file.path())?).ok_or_else(|| Error::other(format!("{name} has an unknown format")))?;
        let draft = dir.join(format!("{name}.{}", std::process::id()));
        fs::write(&draft, bytes)?;
        fs::rename(draft, copy)?;
    }
    Ok(dir)
}

/// The first two letters of each language that Chromium can pick. English is its fallback.
fn languages() -> Vec<String> {
    let names = ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"];
    let set = names.iter().filter_map(|name| std::env::var(name).ok()).collect::<Vec<_>>().join(":");
    let mut languages: Vec<String> = set.split(':').filter_map(|l| l.get(..2)).map(str::to_lowercase).collect();
    languages.push("en".into());
    languages
}

/// The format: a header, a table with the number and the position of each text, a table of repeated texts, the texts.
fn rename(file: &[u8]) -> Option<Vec<u8>> {
    const HEADER: usize = 12;
    const ENTRY: usize = 6;
    let short = |at: usize| Some(u16::from_le_bytes(file.get(at..at + 2)?.try_into().ok()?) as usize);
    let position = |entry: usize| {
        let at = HEADER + entry * ENTRY + 2;
        Some(u32::from_le_bytes(file.get(at..at + 4)?.try_into().ok()?) as usize)
    };
    let is_version_5_with_utf8 = file.get(..5)? == [5, 0, 0, 0, 1];
    let count = short(8)?;
    let texts = position(0)?;
    if !is_version_5_with_utf8 || texts > file.len() {
        return None;
    }
    let mut out = file[..texts].to_vec();
    for entry in 0..=count {
        let at = HEADER + entry * ENTRY + 2;
        let start = u32::try_from(out.len()).ok()?;
        out[at..at + 4].copy_from_slice(&start.to_le_bytes());
        if entry < count {
            let text = file.get(position(entry)?..position(entry + 1)?)?;
            match std::str::from_utf8(text) {
                Ok(text) => out.extend(renamed(text).as_bytes()),
                Err(_) => out.extend(text),
            }
        }
    }
    Some(out)
}

fn renamed(text: &str) -> String {
    // A tip on the page of a wrong certificate. It asks to send the visited pages to Google.
    if text.contains("id=\"enhanced-protection-link\"") {
        return "<style>#enhanced-protection-message { display: none }</style>".into();
    }
    text.replace("Chromium", "Rove")
        .replace("Chrome's", "Rove's")
        .replace("Chrome’s", "Rove’s")
        // The makers of Chromium keep their name.
        .replace("The Rove Authors", "The Chromium Authors")
        .replace("Rove open source project", "Chromium open source project")
        .replace(
            ", including Google. Downloads, bookmarks and reading list items will be saved.",
            ". Downloads will be saved.",
        )
        .replace("an Incognito", "a private")
        .replace(" Incognito", " private")
        .replace(" &Incognito", " &private")
        .replace("Incognito", "Private")
        .replace("Inco&gnito", "Pri&vate")
        .replace("inco&gnito", "pri&vate")
        .replace("incognito", "private")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_language_file_gets_the_new_name() {
        let texts = ["About Chromium", "The Chromium Authors", "", "Settings"];
        let mut file = vec![5, 0, 0, 0, 1, 0, 0, 0, texts.len() as u8, 0, 0, 0];
        let mut at = 12 + 6 * (texts.len() + 1);
        for id in 0..=texts.len() {
            file.extend((id as u16 + 7).to_le_bytes());
            file.extend((at as u32).to_le_bytes());
            at += texts.get(id).map_or(0, |t| t.len());
        }
        file.extend(texts.concat().as_bytes());

        let new = rename(&file).unwrap();

        let position =
            |entry: usize| u32::from_le_bytes(new[14 + entry * 6..18 + entry * 6].try_into().unwrap()) as usize;
        let text = |entry| std::str::from_utf8(&new[position(entry)..position(entry + 1)]).unwrap();
        assert_eq!([text(0), text(1), text(2), text(3)], ["About Rove", "The Chromium Authors", "", "Settings"]);
        assert_eq!(position(4), new.len());
        assert!(rename(b"something else").is_none());
    }
}
