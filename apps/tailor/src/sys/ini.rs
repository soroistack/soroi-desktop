//! Small INI reader and in-place writer. Writes keep comments, order and keys Tailor does not own.

use std::path::Path;

/// The value of `key` in `[section]`. Quotes around the value stay.
pub fn get(text: &str, section: &str, key: &str) -> Option<String> {
    let mut cur = String::new();
    for line in text.lines() {
        let l = line.trim();
        if let Some(name) = l.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            cur = name.to_string();
        } else if cur == section
            && let Some((k, v)) = l.split_once('=')
            && k.trim() == key
        {
            return Some(v.trim().to_string());
        }
    }
    None
}

/// Sets keys in `[section]`. Replaces the first line of each key, adds missing keys at the end of the
/// section, and adds the section when it is missing. `sep` is "=" or " = ", as the file uses.
pub fn set(text: &str, section: &str, pairs: &[(&str, String)], sep: &str) -> String {
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    let mut done = vec![false; pairs.len()];
    let mut cur = String::new();
    let mut end_of_section = None;
    for (i, line) in lines.iter_mut().enumerate() {
        let l = line.trim().to_string();
        if let Some(name) = l.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            cur = name.to_string();
            continue;
        }
        if cur != section {
            continue;
        }
        if !l.is_empty() {
            end_of_section = Some(i + 1);
        }
        let Some((k, _)) = l.split_once('=') else { continue };
        if let Some(j) = pairs.iter().position(|(key, _)| *key == k.trim())
            && !done[j]
        {
            *line = format!("{}{sep}{}", pairs[j].0, pairs[j].1);
            done[j] = true;
        }
    }
    let missing: Vec<String> =
        pairs.iter().zip(&done).filter(|(_, d)| !**d).map(|((k, v), _)| format!("{k}{sep}{v}")).collect();
    if !missing.is_empty() {
        let has_section = text.lines().any(|l| l.trim() == format!("[{section}]"));
        match (has_section, end_of_section) {
            (true, Some(at)) => {
                for (n, m) in missing.into_iter().enumerate() {
                    lines.insert(at + n, m);
                }
            }
            (true, None) => {
                let head = lines.iter().position(|l| l.trim() == format!("[{section}]")).unwrap_or(0);
                for (n, m) in missing.into_iter().enumerate() {
                    lines.insert(head + 1 + n, m);
                }
            }
            (false, _) => {
                if lines.last().is_some_and(|l| !l.trim().is_empty()) {
                    lines.push(String::new());
                }
                lines.push(format!("[{section}]"));
                lines.extend(missing);
            }
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// Reads, updates and writes back one section. Creates the file and its folder when missing.
pub fn update(path: &Path, section: &str, pairs: &[(&str, String)], sep: &str) -> Result<(), String> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let next = set(&text, section, pairs, sep);
    if next == text {
        return Ok(());
    }
    write(path, &next)
}

/// Writes through a temp file, so a crash never leaves half a config.
pub fn write(path: &Path, text: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    // A symlinked config (dotfiles) keeps its link: write to the file it points at.
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let tmp = target.with_extension("tailor-tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &target).map_err(|e| format!("{}: {e}", target.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_adds_and_keeps_the_rest() {
        let text = "# hi\n[Settings]\ngtk-theme-name=Old\ngtk-font-name=Sans 10\n\n[Other]\na=1\n";
        let out = set(text, "Settings", &[("gtk-theme-name", "New".into()), ("gtk-icon-theme-name", "Papirus".into())], "=");
        assert_eq!(out, "# hi\n[Settings]\ngtk-theme-name=New\ngtk-font-name=Sans 10\ngtk-icon-theme-name=Papirus\n\n[Other]\na=1\n");
        assert_eq!(get(&out, "Settings", "gtk-icon-theme-name").as_deref(), Some("Papirus"));
        assert_eq!(get(&out, "Other", "gtk-theme-name"), None);
    }

    #[test]
    fn adds_a_missing_section() {
        assert_eq!(set("", "General", &[("theme", "KvArc".into())], "="), "[General]\ntheme=KvArc\n");
        assert_eq!(set("[A]\nx=1\n", "B", &[("y", "2".into())], " = "), "[A]\nx=1\n\n[B]\ny = 2\n");
    }
}
