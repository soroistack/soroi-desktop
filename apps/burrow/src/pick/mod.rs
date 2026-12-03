//! Picker mode: Burrow as the window that opens when another app asks for a file or a place to save one.

pub mod filter;
#[cfg(target_os = "linux")]
pub mod parent;
/// Only Wayland lets a picker float over another app's window.
#[cfg(not(target_os = "linux"))]
pub mod parent {
    pub struct Parent;

    pub fn attach(_: &eframe::CreationContext<'_>, _: &str) -> Option<Parent> {
        None
    }
}
pub mod request;

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use eframe::egui::{self, Id, Key, Modifiers, ViewportCommand, vec2};

use crate::app::{App, Confirm};
use crate::format;
use crate::fs::{self, Entry, Kind, Tab, ops};
use filter::Matcher;
use parent::Parent;
use request::{Answer, Mode, Request};

pub const NAME_ID: &str = "burrow-pick-name";
pub const SIZE: [f32; 2] = [1240.0, 780.0];
const MIN_SIZE: [f32; 2] = [820.0, 520.0];

pub struct Pick {
    pub req: Request,
    matcher: Matcher,
    /// The file name to save as.
    pub name: String,
    /// Puts the focus in the name field and selects the name without its extension.
    pub focus_name: bool,
    frames: u32,
    closing: bool,
    _parent: Option<Parent>,
}

impl Pick {
    pub fn new(mut req: Request, parent: Option<Parent>) -> Pick {
        if req.filter >= req.filters.len() {
            req.filter = 0;
        }
        let matcher = req.filters.get(req.filter).map(Matcher::new).unwrap_or_default();
        Pick { name: req.name.clone(), focus_name: req.mode == Mode::Save, matcher, req, frames: 0, closing: false, _parent: parent }
    }

    /// Folders always show, so you can walk to a file.
    pub fn shows(&self, e: &Entry) -> bool {
        e.dir || (!self.req.mode.picks_folder() && self.matcher.matches(e.base()))
    }

    /// The search tab that fits what the app accepts.
    pub fn kind(&self) -> Tab {
        if self.req.mode.picks_folder() {
            return Tab::Folders;
        }
        let kinds = self.matcher.kinds();
        if !kinds.is_empty() && kinds.iter().all(|k| *k == Kind::Image) { Tab::Images } else { Tab::All }
    }

    pub fn many(&self) -> bool {
        self.req.multiple && !self.req.mode.saves()
    }

    pub fn title(&self) -> &str {
        match (self.req.title.trim(), self.req.mode) {
            ("", Mode::Open) if self.req.multiple => "Open files",
            ("", Mode::Open) => "Open a file",
            ("", Mode::Folder) => "Pick a folder",
            ("", Mode::Save) => "Save a file",
            ("", Mode::SaveMany) => "Pick a folder to save in",
            (t, _) => t,
        }
    }

    pub fn accept_label(&self) -> &str {
        match (self.req.accept.trim(), self.req.mode) {
            ("", Mode::Open) => "Open",
            ("", Mode::Folder) => "Select",
            ("", _) => "Save",
            (a, _) => a,
        }
    }
}

/// The request for `--pick`: a JSON file, or `-` for stdin.
pub fn read_request(from: &str) -> Result<Request, String> {
    let mut s = String::new();
    if from == "-" {
        std::io::stdin().read_to_string(&mut s).map_err(|e| e.to_string())?;
    } else {
        s = std::fs::read_to_string(from).map_err(|e| format!("{from}: {e}"))?;
    }
    Request::from_json(&s)
}

/// A window of one fixed size opens floating on tiling desktops, even without a parent. `unlock` ends that.
pub fn viewport(v: egui::ViewportBuilder) -> egui::ViewportBuilder {
    v.with_app_id("burrow-picker").with_inner_size(SIZE).with_min_inner_size(SIZE).with_max_inner_size(SIZE)
}

fn last_file() -> Option<PathBuf> {
    Some(dirs::state_dir()?.join("burrow/picked"))
}

fn last_key(mode: Mode) -> &'static str {
    if mode.saves() { "save" } else { "open" }
}

/// The folder of the last pick, for apps that name no folder.
fn last_dir(mode: Mode) -> Option<PathBuf> {
    let s = std::fs::read_to_string(last_file()?).ok()?;
    let uri = s.lines().find_map(|l| l.strip_prefix(last_key(mode))?.strip_prefix('='))?;
    fs::from_uri(uri).filter(|p| p.is_dir())
}

fn remember_dir(mode: Mode, dir: &Path) {
    let Some(f) = last_file() else { return };
    let key = last_key(mode);
    let old = std::fs::read_to_string(&f).unwrap_or_default();
    let mut lines: Vec<String> = old.lines().filter(|l| !l.starts_with(&format!("{key}="))).map(String::from).collect();
    lines.push(format!("{key}={}", fs::uri(dir)));
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Err(e) = std::fs::write(&f, lines.join("\n") + "\n") {
        eprintln!("burrow: cannot save the last folder: {e}");
    }
}

pub fn start_dir(req: &Request) -> Option<PathBuf> {
    req.folder.clone().filter(|p| p.is_dir()).or_else(|| last_dir(req.mode))
}

/// A path in `dir` that no file has yet, like a pasted copy gets.
fn free_path(dir: &Path, name: &str) -> PathBuf {
    let name = Path::new(name).file_name().map_or("file".into(), |n| n.to_string_lossy().into_owned());
    let first = dir.join(&name);
    if first.symlink_metadata().is_err() {
        return first;
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => name.split_at(i),
        _ => (name.as_str(), ""),
    };
    (2..).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|p| p.symlink_metadata().is_err()).unwrap_or(first)
}

impl App {
    pub fn picking(&self) -> bool {
        self.pick.is_some()
    }

    /// Runs each frame. The window is mapped after a few frames, and can then take any size.
    pub fn pick_frame(&mut self, ctx: &egui::Context) {
        let Some(p) = &mut self.pick else { return };
        p.frames += 1;
        if p.frames == 4 {
            ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(MIN_SIZE.into()));
            ctx.send_viewport_cmd(ViewportCommand::MaxInnerSize(vec2(16384.0, 16384.0)));
        }
        if p.frames < 5 {
            ctx.request_repaint();
        }
    }

    pub fn set_pick_filter(&mut self, i: usize) {
        if let Some(p) = &mut self.pick
            && let Some(f) = p.req.filters.get(i)
        {
            p.matcher = Matcher::new(f);
            p.req.filter = i;
            self.table.dirty = true;
            self.ask_search();
        }
    }

    pub fn pick_shows(&self, e: &Entry) -> bool {
        self.pick.as_ref().is_none_or(|p| p.shows(e))
    }

    /// Enter or a double click on an entry.
    pub fn pick_open(&mut self, ctx: &egui::Context, e: &Entry) {
        if e.dir {
            self.go(ctx, e.path.clone(), true);
        } else {
            self.sel.only(&e.name);
            self.pick_clicked();
            self.pick_accept(ctx);
        }
    }

    /// A picked file gives its name to the save field.
    pub fn pick_clicked(&mut self) {
        let Some(e) = self.cursor_entry() else { return };
        let (dir, name) = (e.dir, e.base().to_string());
        if let Some(p) = &mut self.pick
            && p.req.mode == Mode::Save
            && !dir
        {
            p.name = name;
        }
    }

    pub fn pick_cancel(&mut self, ctx: &egui::Context) {
        if let Some(p) = &mut self.pick {
            p.closing = true;
        }
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    /// The accept button.
    pub fn pick_accept(&mut self, ctx: &egui::Context) {
        let Some(p) = &self.pick else { return };
        let picked: Vec<Entry> = self.selected().into_iter().cloned().collect();
        match p.req.mode {
            Mode::Open => {
                let files: Vec<PathBuf> = picked.iter().filter(|e| !e.dir).map(|e| e.path.clone()).collect();
                match picked.as_slice() {
                    [e] if e.dir => self.go(ctx, e.path.clone(), true),
                    _ if files.is_empty() => self.toast(false, "Pick a file first", ""),
                    _ => self.pick_done(ctx, &files),
                }
            }
            Mode::Folder | Mode::SaveMany => {
                let mut dirs: Vec<PathBuf> = picked.iter().filter(|e| e.dir).map(|e| e.path.clone()).collect();
                if dirs.is_empty() && self.search.is_none() {
                    dirs.push(self.dir.clone());
                }
                let Some(first) = dirs.first().cloned() else {
                    self.toast(false, "Pick a folder first", "");
                    return;
                };
                if p.req.mode == Mode::Folder {
                    self.pick_done(ctx, &dirs);
                } else {
                    let files: Vec<PathBuf> = p.req.names.iter().map(|n| free_path(&first, n)).collect();
                    self.pick_done(ctx, &files);
                }
            }
            Mode::Save => self.pick_save(ctx),
        }
    }

    /// Saves under the typed name. A name with a folder in it counts from the open folder.
    fn pick_save(&mut self, ctx: &egui::Context) {
        let name = self.pick.as_ref().map(|p| p.name.trim().to_string()).unwrap_or_default();
        if name.is_empty() {
            self.toast(false, "Type a name first", "");
            return;
        }
        let to = fs::expand(&name, &self.home, &self.dir);
        if to.is_dir() {
            self.go(ctx, to, true);
            if let Some(p) = &mut self.pick {
                p.name = p.req.name.clone();
            }
            return;
        }
        let folder = to.parent().map(Path::to_path_buf).unwrap_or_default();
        if !folder.is_dir() {
            self.toast(false, "No such folder", &fs::tilde(&folder, &self.home));
        } else if to.symlink_metadata().is_ok() {
            self.confirm = Some(Confirm::Replace(to));
        } else {
            self.pick_done(ctx, &[to]);
        }
    }

    /// Prints the answer for the portal service and closes.
    pub fn pick_done(&mut self, ctx: &egui::Context, paths: &[PathBuf]) {
        let Some(p) = &mut self.pick else { return };
        if p.closing || paths.is_empty() {
            return;
        }
        p.closing = true;
        let answer = Answer {
            uris: paths.iter().map(|f| fs::uri(f)).collect(),
            filter: (!p.req.filters.is_empty()).then_some(p.req.filter),
            choices: p.req.choices.iter().map(|c| (c.id.clone(), c.value.clone())).collect(),
        };
        // Both the chosen folder and the folder of a chosen file are where the next pick starts.
        let dir = if p.req.mode == Mode::Folder { paths[0].clone() } else { paths[0].parent().map(Path::to_path_buf).unwrap_or_default() };
        if !self.demo {
            remember_dir(p.req.mode, &dir);
        }
        let mut out = std::io::stdout();
        if let Err(e) = writeln!(out, "{}", answer.to_json()).and_then(|()| out.flush()) {
            eprintln!("burrow: cannot send the answer: {e}");
        }
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    /// Keys of the save name field. True when the field used the key.
    pub fn pick_name_keys(&mut self, ctx: &egui::Context, tab: bool) -> bool {
        let Some(p) = &mut self.pick else { return false };
        if p.req.mode != Mode::Save {
            return false;
        }
        let id = Id::unique(NAME_ID);
        let focused = ctx.memory(|m| m.has_focus(id));
        if tab && focused {
            ctx.memory_mut(|m| m.surrender_focus(id));
            return true;
        }
        if tab && !App::typing(ctx) {
            p.focus_name = true;
            return true;
        }
        if !focused {
            return false;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.pick_cancel(ctx);
            return true;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
            self.pick_accept(ctx);
            return true;
        }
        false
    }

    /// The line beside the buttons: what the accept button returns.
    pub fn pick_summary(&self) -> String {
        let Some(p) = &self.pick else { return String::new() };
        let picked = self.selected();
        let here = || fs::tilde(&self.dir, &self.home);
        let this = || if self.dir == self.home { "Home".to_string() } else { here() };
        match p.req.mode {
            Mode::Open => {
                let files: Vec<&&Entry> = picked.iter().filter(|e| !e.dir).collect();
                match files.as_slice() {
                    [] if p.req.multiple => "Pick one or more files".into(),
                    [] => "Pick a file".into(),
                    [e] => format!("{}, {}", e.base(), format::size(e.size)),
                    many => format!("{}, {}", format::count(many.len(), "file", "files"), format::size(many.iter().map(|e| e.size).sum())),
                }
            }
            Mode::Folder | Mode::SaveMany => {
                let dirs: Vec<&&Entry> = picked.iter().filter(|e| e.dir).collect();
                let into = match dirs.as_slice() {
                    [] => this(),
                    [e] => fs::tilde(&e.path, &self.home),
                    many => format::count(many.len(), "folder", "folders"),
                };
                if p.req.mode == Mode::SaveMany { format!("{} to {into}", format::count(p.req.names.len(), "file", "files")) } else { into }
            }
            Mode::Save => here(),
        }
    }
}

/// The name of a file to replace, for the question.
pub fn replace_text(to: &Path, home: &Path) -> (String, String) {
    let dir = to.parent().map(|p| fs::tilde(p, home)).unwrap_or_default();
    (format!("Replace \u{201c}{}\u{201d}?", ops::name_of(to)), format!("A file with this name is already in {dir}. Saving replaces what is in it."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use filter::Filter;

    #[test]
    fn a_taken_name_gets_a_number() {
        let d = std::env::temp_dir().join(format!("burrow-pick-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(free_path(&d, "a.txt"), d.join("a.txt"));
        std::fs::write(d.join("a.txt"), "").unwrap();
        std::fs::write(d.join("a (2).txt"), "").unwrap();
        assert_eq!(free_path(&d, "a.txt"), d.join("a (3).txt"));
        // The app's name cannot leave the folder.
        assert_eq!(free_path(&d, "../../x"), d.join("x"));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn filters_hide_files_but_not_folders() {
        let d = std::env::temp_dir().join(format!("burrow-shows-{}", std::process::id()));
        std::fs::create_dir_all(d.join("dir.txt")).unwrap();
        std::fs::write(d.join("a.txt"), "").unwrap();
        std::fs::write(d.join("a.png"), "").unwrap();
        let e = |n: &str| Entry::from_path(&d.join(n)).unwrap();
        let png = Filter { name: "PNG".into(), globs: vec!["*.png".into()], mimes: Vec::new() };
        let open = Pick::new(Request { filters: vec![png], filter: 7, ..Default::default() }, None);
        assert!(open.shows(&e("a.png")) && open.shows(&e("dir.txt")) && !open.shows(&e("a.txt")));
        let folder = Pick::new(Request { mode: Mode::Folder, ..Default::default() }, None);
        assert!(folder.shows(&e("dir.txt")) && !folder.shows(&e("a.png")));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
