//! A list of the installed fonts, kept between runs. Reading every font file takes 70 ms when the
//! files are in the page cache and much longer after a boot. The list loads in a few
//! milliseconds and is made again when a font folder changes.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use cosmic_text::fontdb::{Database, FaceInfo, ID, Language, Source, Stretch, Style, Weight};

const VERSION: &str = "tether-fonts 1";

fn roots() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();
    if cfg!(target_os = "macos") {
        v.extend(
            [
                "/Library/Fonts",
                "/System/Library/Fonts",
                "/Network/Library/Fonts",
            ]
            .map(PathBuf::from),
        );
        if let Some(h) = dirs::home_dir() {
            v.push(h.join("Library/Fonts"));
        }
    } else {
        v.extend(["/usr/share/fonts", "/usr/local/share/fonts"].map(PathBuf::from));
        if let Some(h) = dirs::home_dir() {
            v.push(h.join(".fonts"));
            v.push(h.join(".local/share/fonts"));
        }
        if let Some(d) = dirs::data_dir() {
            v.push(d.join("fonts"));
        }
        // Fontconfig settings can add folders.
        v.extend(["/etc/fonts/fonts.conf", "/etc/fonts/local.conf"].map(PathBuf::from));
        if let Some(c) = dirs::config_dir() {
            v.push(c.join("fontconfig"));
        }
    }
    v.sort();
    v.dedup();
    v
}

/// Changes when a font folder, or any folder below it, gains or loses a file.
fn stamp() -> u64 {
    let mut h = DefaultHasher::new();
    VERSION.hash(&mut h);
    let mut stack = roots();
    while let Some(dir) = stack.pop() {
        let Ok(meta) = std::fs::metadata(&dir) else {
            continue;
        };
        dir.hash(&mut h);
        if let Ok(m) = meta.modified() {
            m.hash(&mut h);
        }
        if !meta.is_dir() {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                stack.push(e.path());
            }
        }
    }
    h.finish()
}

fn path() -> Option<PathBuf> {
    Some(dirs::cache_dir()?.join("tether").join("fonts"))
}

fn style_key(s: Style) -> char {
    match s {
        Style::Normal => 'n',
        Style::Italic => 'i',
        Style::Oblique => 'o',
    }
}

fn stretch_from(n: u16) -> Stretch {
    match n {
        1 => Stretch::UltraCondensed,
        2 => Stretch::ExtraCondensed,
        3 => Stretch::Condensed,
        4 => Stretch::SemiCondensed,
        6 => Stretch::SemiExpanded,
        7 => Stretch::Expanded,
        8 => Stretch::ExtraExpanded,
        9 => Stretch::UltraExpanded,
        _ => Stretch::Normal,
    }
}

fn source_path(s: &Source) -> Option<&Path> {
    match s {
        Source::File(p) => Some(p),
        Source::SharedFile(p, _) => Some(p),
        Source::Binary(_) => None,
    }
}

fn render(db: &Database, stamp: u64) -> String {
    let mut out = format!("{VERSION}\n{stamp}\n");
    for f in db.faces() {
        let Some(p) = source_path(&f.source) else {
            continue;
        };
        let fams: Vec<&str> = f.families.iter().map(|(n, _)| n.as_str()).collect();
        if fams.iter().any(|n| n.contains(['\t', '\n', '\x1f']))
            || p.to_string_lossy().contains(['\t', '\n'])
        {
            continue;
        }
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            p.display(),
            f.index,
            f.weight.0,
            style_key(f.style),
            f.stretch.to_number(),
            f.monospaced as u8,
            f.post_script_name.replace(['\t', '\n'], ""),
            fams.join("\x1f")
        ));
    }
    out
}

fn parse(text: &str, want: u64, db: &mut Database) -> bool {
    let mut lines = text.lines();
    if lines.next() != Some(VERSION)
        || lines.next().and_then(|s| s.parse::<u64>().ok()) != Some(want)
    {
        return false;
    }
    for l in lines {
        let p: Vec<&str> = l.split('\t').collect();
        if p.len() != 8 {
            return false;
        }
        let style = match p[3] {
            "i" => Style::Italic,
            "o" => Style::Oblique,
            _ => Style::Normal,
        };
        db.push_face_info(FaceInfo {
            id: ID::dummy(),
            source: Source::File(PathBuf::from(p[0])),
            index: p[1].parse().unwrap_or(0),
            families: p[7]
                .split('\x1f')
                .map(|n| (n.to_string(), Language::English_UnitedStates))
                .collect(),
            post_script_name: p[6].to_string(),
            style,
            weight: Weight(p[2].parse().unwrap_or(400)),
            stretch: stretch_from(p[4].parse().unwrap_or(5)),
            monospaced: p[5] == "1",
        });
    }
    true
}

/// Fills `db` with the system fonts, from the cache when it is current.
pub fn load_system(db: &mut Database) {
    let want = stamp();
    let file = path();
    if let Some(text) = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()) {
        let mut tmp = Database::new();
        if parse(&text, want, &mut tmp) {
            for f in tmp.faces() {
                db.push_face_info(f.clone());
            }
            return;
        }
    }
    db.load_system_fonts();
    if let Some(f) = file {
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        // Written to a side file first, so a crash never leaves half a list.
        let tmp = f.with_extension("tmp");
        if std::fs::write(&tmp, render(db, want)).is_ok() {
            let _ = std::fs::rename(&tmp, &f);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut db = Database::new();
        db.push_face_info(FaceInfo {
            id: ID::dummy(),
            source: Source::File(PathBuf::from("/fonts/A Mono.ttf")),
            index: 2,
            families: vec![
                ("A Mono".into(), Language::English_UnitedStates),
                ("A M".into(), Language::English_UnitedKingdom),
            ],
            post_script_name: "AMono-Bold".into(),
            style: Style::Italic,
            weight: Weight(700),
            stretch: Stretch::Condensed,
            monospaced: true,
        });
        let text = render(&db, 42);
        let mut back = Database::new();
        assert!(parse(&text, 42, &mut back));
        let f = back.faces().next().unwrap();
        assert_eq!(
            f.families
                .iter()
                .map(|(n, _)| n.as_str())
                .collect::<Vec<_>>(),
            ["A Mono", "A M"]
        );
        assert_eq!(
            (f.index, f.weight.0, f.style, f.stretch, f.monospaced),
            (2, 700, Style::Italic, Stretch::Condensed, true)
        );
        assert!(!parse(&text, 43, &mut Database::new()));
    }
}
