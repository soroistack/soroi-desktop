//! Formatting with the project's own tools, or with a language server.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::buffer::BufId;
use crate::editor::Editor;
use crate::lsp::program;

struct Tool {
    cmd: PathBuf,
    args: Vec<String>,
    /// Changes the file itself. The others read the text and print it.
    in_place: bool,
    dir: PathBuf,
}

/// The formatter for a kind of file, as the project sets it up.
fn tool(kind: &str, path: &Path, own: Option<&String>) -> Option<Tool> {
    let dir = path.parent()?.to_path_buf();
    let file = path.to_string_lossy().into_owned();
    let up =
        |names: &[&str]| dir.ancestors().find(|a| names.iter().any(|n| a.join(n).is_file())).map(Path::to_path_buf);
    let make = |name: &str, args: &[&str], dir: PathBuf| {
        Some(Tool {
            cmd: program(name, &dir)?,
            args: args.iter().map(|a| a.to_string()).collect(),
            in_place: false,
            dir,
        })
    };
    if let Some(cmd) = own.filter(|c| !c.is_empty()) {
        let words: Vec<String> = cmd.split_whitespace().map(|w| w.replace("{file}", &file)).collect();
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        return make(words[0], &words[1..], dir.clone());
    }
    match kind {
        "javascript" | "typescript" | "typescriptreact" | "javascriptreact" | "json" | "jsonc" | "markdown"
        | "html" | "css" | "scss" | "yaml" => {
            if let Some(root) = up(&[".oxfmtrc.json", ".oxfmtrc.jsonc", "oxfmt.config.ts"])
                && kind != "scss"
            {
                return make("oxfmt", &["--stdin-filepath", &file], root);
            }
            let root = up(&["package.json"]).unwrap_or(dir.clone());
            make("prettierd", &[&file], root)
        }
        "prisma" => make("prettierd", &[&file], up(&["package.json"]).unwrap_or(dir.clone())),
        "php" => {
            let root = up(&["vendor/bin/pint"])?;
            let args = ["--no-interaction", "--quiet", &file].map(String::from).to_vec();
            Some(Tool { cmd: root.join("vendor/bin/pint"), args, in_place: true, dir: root })
        }
        "python" => make("black", &["--stdin-filename", &file, "--quiet", "-"], dir.clone()),
        "lua" => make(
            "stylua",
            &["--search-parent-directories", "--respect-ignores", "--stdin-filepath", &file, "-"],
            dir.clone(),
        ),
        _ => None,
    }
}

impl Tool {
    fn run(&self, text: &str) -> Result<Option<String>, String> {
        let mut c = Command::new(&self.cmd)
            .args(&self.args)
            .current_dir(&self.dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        if let Some(mut w) = c.stdin.take()
            && !self.in_place
        {
            let text = text.to_string();
            std::thread::spawn(move || w.write_all(text.as_bytes()));
        }
        let out = c.wait_with_output().map_err(|e| e.to_string())?;
        if !out.status.success() {
            let name = self.cmd.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let all = [out.stderr, out.stdout].concat();
            let all = String::from_utf8_lossy(&all).into_owned();
            let line = all.lines().find(|l| !l.trim().is_empty()).unwrap_or("it failed").trim();
            return Err(format!("{name}: {line}"));
        }
        if self.in_place {
            return Ok(None);
        }
        let new = String::from_utf8(out.stdout).map_err(|e| e.to_string())?;
        // An empty answer to a full file is a tool that skipped it.
        Ok(Some(new).filter(|n| !n.is_empty() || text.trim().is_empty()))
    }
}

impl Editor {
    /// Formats a file. `saved` is true after a save, when the result goes to disk too.
    pub fn format(&mut self, id: BufId, saved: bool) {
        let Some(b) = self.bufs.get(&id).filter(|b| b.is_file() && !b.readonly) else { return };
        let kind = b.kind.lsp;
        let own = self.settings.formatters.get(kind).cloned();
        if own.as_ref().is_some_and(|c| c.is_empty()) {
            return;
        }
        let Some(t) = b.path.as_deref().and_then(|p| tool(kind, p, own.as_ref())) else {
            let ok = self.lsp_format(id, move |ed| {
                if saved {
                    ed.write(id, false);
                }
            });
            if !ok && !saved {
                self.say(format!("No formatter for {} files", b_name(kind)));
            }
            return;
        };
        let (text, version) = (b.text.text(), b.version);
        // It works on the file, so the file has to be there first.
        if t.in_place && !saved && !self.write(id, false) {
            return;
        }
        self.spawn(move || {
            let done = t.run(&text);
            Box::new(move |ed| {
                let same = ed.bufs.get(&id).is_some_and(|b| b.version == version);
                match done {
                    Err(e) => ed.warn(e),
                    Ok(None) => ed.check_disk(),
                    Ok(Some(new)) if same => {
                        ed.set_text(id, &crate::git::to_lines(&new.replace("\r\n", "\n")));
                        let changed = ed.bufs.get_mut(&id).is_some_and(|b| b.commit());
                        if saved && changed {
                            ed.write(id, false);
                        }
                    }
                    Ok(_) => {}
                }
            })
        });
    }

    pub fn format_after_save(&mut self, id: BufId) {
        let path = self.bufs.get(&id).and_then(|b| b.path.clone()).unwrap_or_default();
        if path.file_name().is_some_and(|n| n.to_string_lossy().contains("prettier"))
            && let Some(p) = program("prettierd", &path)
        {
            // It keeps the old config in memory.
            self.spawn(move || {
                let _ = Command::new(p).arg("restart").stdin(Stdio::null()).output();
                Box::new(|_| {})
            });
        }
        if self.settings.format_on_save {
            self.format(id, true);
        }
    }

    /// Formats before the editor closes. Only with a tool that prints the text, because nothing waits for a server then.
    pub fn format_now(&mut self, id: BufId) {
        let Some(b) = self.bufs.get(&id) else { return };
        let own = self.settings.formatters.get(b.kind.lsp);
        if own.is_some_and(|c| c.is_empty()) {
            return;
        }
        let Some(t) = b.path.as_deref().and_then(|p| tool(b.kind.lsp, p, own)).filter(|t| !t.in_place) else { return };
        if let Ok(Some(new)) = t.run(&b.text.text()) {
            self.set_text(id, &crate::git::to_lines(&new.replace("\r\n", "\n")));
            self.commit();
        }
    }
}

fn b_name(kind: &str) -> &str {
    if kind.is_empty() { "these" } else { kind }
}
