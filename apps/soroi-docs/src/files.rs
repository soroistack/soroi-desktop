//! The system file dialog: zenity on Linux, AppleScript on macOS. Runs on a thread; the answer comes
//! back on a channel.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::mpsc::Sender;

use crate::doc::{Block, Doc, Kind, Para};
use crate::layout::PageSize;

pub enum Picked {
    Open(PathBuf),
    Saved(PathBuf),
    Failed(String),
}

fn run(cmd: &mut Command) -> Result<Option<PathBuf>, String> {
    let out = cmd.output().map_err(|_| "Install zenity to pick files, or drop a file on the window.".to_string())?;
    // Cancel exits with 1 and prints nothing.
    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Ok((out.status.success() && !path.is_empty()).then(|| PathBuf::from(path)))
}

fn dialog(save: Option<(&str, &str)>) -> Result<Option<PathBuf>, String> {
    if cfg!(target_os = "macos") {
        let script = match save {
            Some((name, _)) => format!("POSIX path of (choose file name default name \"{}\" default location (path to downloads folder))", name.replace('"', "")),
            None => "POSIX path of (choose file)".into(),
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
            cmd.args(["--file-filter=Documents and text | *.docx *.md *.markdown *.txt *.json *.yaml *.yml *.toml *.xml *.csv *.log *.ini *.conf", "--file-filter=All files | *", "--title=Open a document"]);
        }
    }
    run(&mut cmd)
}

/// Reads a Word, Markdown or text file. .docx and other zip files are tried as Word, the rest as text.
pub fn read(path: &Path) -> Result<(Doc, Option<PageSize>), String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase());
    if bytes.starts_with(b"PK") || ext.as_deref() == Some("docx") {
        return crate::docx::import(&bytes);
    }
    if bytes.contains(&0) {
        return Err("This is not a Word or text file.".into());
    }
    let text = String::from_utf8(bytes).unwrap_or_else(|e| latin1(e.as_bytes()));
    let text: String = text.trim_start_matches('\u{feff}').chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect();
    let doc = match ext.as_deref() {
        Some("md" | "markdown") => crate::md::import(&text),
        Some("txt") => lines(&text),
        ext => code(&text, ext),
    };
    Ok((doc, None))
}

fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| char::from(b)).collect()
}

fn lines(text: &str) -> Doc {
    let mut doc = Doc { blocks: text.lines().map(|l| Block::Para(Para::plain(Kind::Paragraph, l))).collect() };
    doc.ensure_editable();
    doc
}

const PAGE_ROWS: usize = 40;
const ROW_CHARS: usize = 66;

fn code(text: &str, language: Option<&str>) -> Doc {
    let mut pages = vec![Vec::new()];
    let mut rows = 0;
    for line in text.lines() {
        let chars: Vec<char> = line.chars().collect();
        let mut parts: Vec<String> = chars.chunks(PAGE_ROWS * ROW_CHARS).map(|c| c.iter().collect()).collect();
        if parts.is_empty() {
            parts.push(String::new());
        }
        for part in parts {
            let need = part.chars().count().div_ceil(ROW_CHARS).max(1);
            if rows + need > PAGE_ROWS {
                pages.push(Vec::new());
                rows = 0;
            }
            rows += need;
            pages.last_mut().unwrap().push(part);
        }
    }
    let kind = Kind::Code { language: language.map(Arc::from) };
    Doc { blocks: pages.iter().map(|p| Block::Para(Para::plain(kind.clone(), &p.join("\n")))).collect() }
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
    use crate::doc::json::{doc_json, doc_of};

    fn read_bytes(name: &str, bytes: &[u8]) -> Result<Doc, String> {
        let path = std::env::temp_dir().join(format!("soroi-docs-{}-{name}", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        let doc = read(&path).map(|(d, _)| d);
        std::fs::remove_file(path).unwrap();
        doc
    }

    #[test]
    fn opens_text_formats_and_refuses_other_files() {
        let json = "{\n  \"a\": 1,\n\n\t\"b\": [\"õ\"]\n}";
        let d = read_bytes("a.json", format!("\u{feff}{}\n", json.replace('\n', "\r\n")).as_bytes()).unwrap();
        let p = d.para(0).unwrap();
        assert_eq!((&p.kind, p.text.as_str()), (&Kind::Code { language: Some("json".into()) }, json));
        assert_eq!(doc_of(&doc_json(&d)), d);

        let d = read_bytes("a.txt", b"T\xf5nu\n\n  two").unwrap();
        let lines: Vec<&str> = d.blocks.iter().filter_map(Block::para).map(|p| p.text.as_str()).collect();
        assert_eq!(lines, ["Tõnu", "", "  two"]);
        assert_eq!(d.para(0).unwrap().kind, Kind::Paragraph);

        assert!(read_bytes("a.bin", b"\x7fELF\0\0").is_err());
        assert!(read_bytes("a.zip", b"PK\x03\x04").is_err());
    }

    #[test]
    fn long_code_is_cut_into_blocks_that_fit_a_page() {
        let text = (0..100).map(|n| n.to_string()).collect::<Vec<_>>().join("\n") + "\n" + &"x".repeat(PAGE_ROWS * ROW_CHARS * 2);
        let d = code(&text, None);
        let blocks: Vec<&str> = d.blocks.iter().filter_map(Block::para).map(|p| p.text.as_str()).collect();
        let rows = |b: &str| b.lines().map(|l| l.len().div_ceil(ROW_CHARS).max(1)).sum::<usize>();
        assert!(blocks.iter().all(|b| rows(b) <= PAGE_ROWS));
        assert_eq!(blocks.concat().replace('\n', ""), text.replace('\n', ""));
    }
}
