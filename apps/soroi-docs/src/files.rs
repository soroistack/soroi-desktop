//! The system file dialog: zenity on Linux, AppleScript on macOS. Runs on a thread; the answer comes
//! back on a channel.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;

use crate::doc::Doc;
use crate::layout::PageSize;

pub enum Picked {
    Open(PathBuf),
    Saved(PathBuf),
    Failed(String),
}

fn run(cmd: &mut Command) -> Result<Option<PathBuf>, String> {
    let out = cmd.output().map_err(|_| "Install zenity to pick files, or drop a .docx or .md file on the window.".to_string())?;
    // Cancel exits with 1 and prints nothing.
    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Ok((out.status.success() && !path.is_empty()).then(|| PathBuf::from(path)))
}

fn dialog(save: Option<(&str, &str)>) -> Result<Option<PathBuf>, String> {
    if cfg!(target_os = "macos") {
        let script = match save {
            Some((name, _)) => format!("POSIX path of (choose file name default name \"{}\" default location (path to downloads folder))", name.replace('"', "")),
            None => "POSIX path of (choose file of type {\"docx\", \"md\", \"org.openxmlformats.wordprocessingml.document\", \"net.daringfireball.markdown\"})".into(),
        };
        return run(Command::new("osascript").args(["-e", &script]));
    }
    let mut cmd = Command::new("zenity");
    cmd.arg("--file-selection");
    match save {
        Some((name, ext)) => {
            let label = if ext == "pdf" { "PDF files" } else { "Word files" };
            cmd.arg(format!("--file-filter={label} | *.{ext}"));
            cmd.args(["--save", "--confirm-overwrite"]).arg(format!("--title=Save as .{ext}")).arg(format!("--filename={}", soroi_desktop_files::downloads().join(name).display()));
        }
        None => {
            cmd.args(["--file-filter=Documents | *.docx *.md *.markdown", "--file-filter=All files | *", "--title=Open a document"]);
        }
    }
    run(&mut cmd)
}

/// Reads a Word or Markdown file. Markdown goes by its extension, everything else is tried as Word.
pub fn read(path: &Path) -> Result<(Doc, Option<PageSize>), String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase());
    if matches!(ext.as_deref(), Some("md" | "markdown")) {
        return Ok((crate::md::import(&String::from_utf8_lossy(&bytes)), None));
    }
    crate::docx::import(&bytes)
}

/// Makes Docs the app for .md files, unless the person already chose one. Only packaged installs
/// have the desktop file the default points at.
pub fn claim_markdown() {
    if !Path::new("/usr/share/applications/soroi-docs.desktop").exists() {
        return;
    }
    let Some(path) = dirs::config_dir().map(|d| d.join("mimeapps.list")) else { return };
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    if let Some(next) = with_markdown_default(&text) {
        let _ = std::fs::write(&path, next);
    }
}

/// `mimeapps.list` with Docs as the default for text/markdown, or None when it has a default.
fn with_markdown_default(text: &str) -> Option<String> {
    const LINE: &str = "text/markdown=soroi-docs.desktop;";
    let mut lines: Vec<&str> = text.lines().collect();
    let Some(head) = lines.iter().position(|l| l.trim() == "[Default Applications]") else {
        let sep = if text.is_empty() || text.ends_with("\n\n") { "" } else if text.ends_with('\n') { "\n" } else { "\n\n" };
        return Some(format!("{text}{sep}[Default Applications]\n{LINE}\n"));
    };
    let section = lines[head + 1..].iter().take_while(|l| !l.trim_start().starts_with('['));
    if section.clone().any(|l| l.split('=').next().is_some_and(|k| k.trim() == "text/markdown")) {
        return None;
    }
    lines.insert(head + 1, LINE);
    Some(lines.join("\n") + "\n")
}

pub fn open(tx: Sender<Picked>, ctx: eframe::egui::Context) {
    std::thread::spawn(move || {
        match dialog(None) {
            Ok(Some(p)) => {
                let _ = tx.send(Picked::Open(p));
            }
            Ok(None) => {}
            Err(e) => {
                let _ = tx.send(Picked::Failed(e));
            }
        }
        ctx.request_repaint();
    });
}

/// Asks where to save `bytes`, then writes them there.
pub fn save(file: String, ext: &'static str, bytes: Vec<u8>, tx: Sender<Picked>, ctx: eframe::egui::Context) {
    std::thread::spawn(move || {
        match dialog(Some((&file, ext))) {
            Ok(Some(mut p)) => {
                if p.extension().is_none() {
                    p.set_extension(ext);
                }
                let msg = match std::fs::write(&p, bytes) {
                    Ok(()) => Picked::Saved(p),
                    Err(e) => Picked::Failed(format!("Cannot write {}: {e}", p.display())),
                };
                let _ = tx.send(msg);
            }
            Ok(None) => {}
            Err(e) => {
                let _ = tx.send(Picked::Failed(e));
            }
        }
        ctx.request_repaint();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claims_markdown_only_without_a_default() {
        assert_eq!(with_markdown_default("").unwrap(), "[Default Applications]\ntext/markdown=soroi-docs.desktop;\n");
        let list = "[Default Applications]\ntext/plain=nvim.desktop;\n\n[Added Associations]\ntext/markdown=code.desktop;\n";
        let out = with_markdown_default(list).unwrap();
        assert!(out.starts_with("[Default Applications]\ntext/markdown=soroi-docs.desktop;\ntext/plain=nvim.desktop;\n"));
        assert!(out.ends_with("[Added Associations]\ntext/markdown=code.desktop;\n"));
        assert_eq!(with_markdown_default(&out), None);
        assert_eq!(with_markdown_default("[Default Applications]\ntext/markdown=nvim.desktop;\n"), None);
    }
}
