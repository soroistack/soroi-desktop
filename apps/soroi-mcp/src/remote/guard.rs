//! Decides on this computer whether a request from another device may run.

use std::path::{Component, Path, PathBuf};

use serde_json::{Value, json};

use super::settings::Settings;
use crate::apps;
use crate::tools::{self, Remote};

/// The arguments to run the tool with, or why it may not run. Paths come back resolved, so a link
/// that changes later leads nowhere else.
pub fn check(s: &Settings, tool: &str, args: &Value, may_change: bool) -> Result<Value, String> {
    let t = tools::find(tool).ok_or_else(|| format!("unknown tool {tool}"))?;
    if t.remote == Remote::Never || !s.allowed.iter().any(|a| a == tool) {
        return Err(format!("The person did not allow {tool} on this computer. They can allow it in Tailor, Claude."));
    }
    if t.changes && !may_change {
        return Err(
            "This agent may only read on this computer. The person can allow changes in Soroi Account, MCP.".into()
        );
    }
    let mut args = args.clone();
    if let Remote::Paths(keys) = t.remote {
        for key in keys {
            args[key] = match &args[key] {
                Value::Array(paths) => paths.iter().map(|p| resolve(s, p)).collect::<Result<Vec<_>, _>>()?.into(),
                path => resolve(s, path)?,
            };
        }
    }
    Ok(args)
}

fn resolve(s: &Settings, path: &Value) -> Result<Value, String> {
    let asked = path.as_str().unwrap_or_default();
    // The same answer for a missing file and a private one, so nobody can probe for files.
    inside(&s.folders, &apps::path(asked)).map(|p| json!(p)).ok_or_else(|| {
        let folders: Vec<String> = s.folders.iter().map(|f| f.display().to_string()).collect();
        let folders = if folders.is_empty() { "none yet".into() } else { folders.join(", ") };
        format!("\"{asked}\" is not a file or folder that the person shares. Shared folders: {folders}.")
    })
}

/// The real path, when it is in one of the folders and no part below the folder is hidden.
fn inside(folders: &[PathBuf], path: &Path) -> Option<PathBuf> {
    let real = path.canonicalize().ok()?;
    let hidden = |c: Component| c.as_os_str().to_string_lossy().starts_with('.');
    let shared = |f: &PathBuf| {
        let Ok(root) = f.canonicalize() else { return false };
        real.strip_prefix(root).is_ok_and(|rest| !rest.components().any(hidden))
    };
    folders.iter().any(shared).then_some(real)
}

/// True for a line of `burrow --find` (a path) or `burrow --grep` (path:line: text) that may go out.
pub fn may_show(s: &Settings, line: &str) -> bool {
    let grep = line.match_indices(':').find_map(|(i, _)| {
        let (number, _) = line[i + 1..].split_once(": ")?;
        (!number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())).then_some(&line[..i])
    });
    inside(&s.folders, Path::new(grep.unwrap_or(line))).is_some()
}

/// A folder the person may share: a real one, not hidden, and not the whole home folder.
pub fn shareable(path: &Path) -> Result<PathBuf, String> {
    let real = path.canonicalize().map_err(|e| format!("{}: {e}", path.display()))?;
    if !real.is_dir() {
        return Err(format!("{} is not a folder", path.display()));
    }
    if dirs::home_dir().and_then(|h| h.canonicalize().ok()).is_some_and(|h| h.starts_with(&real)) {
        return Err("Pick folders in your home folder, not all of it".into());
    }
    if real.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.')) {
        return Err("Hidden folders hold keys and passwords, so they cannot be shared".into());
    }
    Ok(real)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shared folder with a file, a hidden file and a link to a private file next to the folder.
    fn shared(name: &str) -> (PathBuf, Settings) {
        let dir = std::env::temp_dir().join(format!("soroi-mcp-{name}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("docs/.git")).unwrap();
        std::fs::create_dir_all(dir.join("docs-private")).unwrap();
        for f in ["docs/a.pdf", "docs/.env", "docs/.git/config", "docs-private/key.pdf"] {
            std::fs::write(dir.join(f), "x").unwrap();
        }
        let _ = std::os::unix::fs::symlink(dir.join("docs-private/key.pdf"), dir.join("docs/link.pdf"));
        let s = Settings {
            allowed: ["pdf_read", "burrow_trash", "tether_open", "headroom_disk_usage"].map(String::from).to_vec(),
            folders: vec![dir.join("docs")],
            ..Default::default()
        };
        (dir.canonicalize().unwrap(), s)
    }

    #[test]
    fn only_allowed_tools_run() {
        let (dir, s) = shared("tools");
        let a = json!({ "path": dir.join("docs/a.pdf") });
        assert_eq!(check(&s, "pdf_read", &a, false).unwrap(), a);
        assert!(check(&s, "docs_read", &a, true).unwrap_err().contains("did not allow"));
        // Not even with a hand-written settings file.
        assert!(check(&s, "tether_open", &json!({ "command": "id" }), true).is_err());
        let gone = json!({ "paths": [dir.join("docs/a.pdf")] });
        assert!(check(&s, "burrow_trash", &gone, false).unwrap_err().contains("only read"));
        assert!(check(&s, "burrow_trash", &gone, true).is_ok());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_shared_paths_go_in() {
        let (dir, s) = shared("paths");
        for bad in [
            "docs/.env",
            "docs/.git/config",
            "docs/link.pdf",
            "docs/../docs-private/key.pdf",
            "docs-private/key.pdf",
            "docs/none.pdf",
            "",
        ] {
            assert!(check(&s, "pdf_read", &json!({ "path": dir.join(bad) }), true).is_err(), "{bad}");
        }
        let one_bad = json!({ "paths": [dir.join("docs/a.pdf"), dir.join("docs-private/key.pdf")] });
        assert!(check(&s, "burrow_trash", &one_bad, true).is_err());
        // Without a folder this tool scans the home folder.
        assert!(check(&s, "headroom_disk_usage", &json!({}), true).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_shared_lines_go_out() {
        let (dir, s) = shared("lines");
        let line = |f: &str, rest: &str| format!("{}{rest}", dir.join(f).display());
        assert!(may_show(&s, &line("docs/a.pdf", "")));
        assert!(may_show(&s, &line("docs/a.pdf", ":3: a: 4: b")));
        assert!(!may_show(&s, &line("docs/.env", ":1: KEY=1")));
        assert!(!may_show(&s, &line("docs-private/key.pdf", "")));
        assert!(!may_show(&s, &line("docs/link.pdf", "")));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn home_and_hidden_folders_cannot_be_shared() {
        let home = dirs::home_dir().unwrap();
        assert!(shareable(&home).is_err());
        assert!(shareable(Path::new("/")).is_err());
        let (dir, _) = shared("folders");
        assert!(shareable(&dir.join("docs/.git")).is_err());
        assert!(shareable(&dir.join("docs/a.pdf")).is_err());
        assert!(shareable(&dir.join("docs")).is_ok());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
