//! What Nib keeps between runs: the open files of each folder, the command history and unsaved text after a crash.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::buffer::{Buffer, Role, write_file};
use crate::editor::Editor;
use crate::settings::state_dir;
use crate::text::pos;
use crate::window::{Node, Tab};

/// Folders that hold many projects get no session.
fn skipped(dir: &Path) -> bool {
    let home = dirs::home_dir().unwrap_or_default();
    dir == Path::new("/") || dir == home || dir == home.join("Code") || dir == home.join("Downloads")
}

/// A file with something about a folder.
pub fn state_file(kind: &str, dir: &Path) -> PathBuf {
    state_dir().join(kind).join(format!("{}.json", dir.to_string_lossy().replace('/', "%")))
}

fn file_of(dir: &Path) -> PathBuf {
    state_file("sessions", dir)
}

pub fn save_json(f: &Path, v: &Value) {
    let _ = f.parent().map(std::fs::create_dir_all);
    let _ = write_file(f, v.to_string().as_bytes());
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(f, std::fs::Permissions::from_mode(0o600));
}

pub fn read_json(f: &Path) -> Value {
    std::fs::read_to_string(f).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null)
}

impl Editor {
    fn keeps_session(&self) -> bool {
        self.settings.sessions && !skipped(&self.cwd)
    }

    pub fn save_session(&self) {
        if !self.keeps_session() {
            return;
        }
        let mut files: Vec<&Buffer> = self.bufs.values().filter(|b| b.is_file() && b.path.is_some()).collect();
        files.sort_by_key(|b| std::cmp::Reverse(b.used));
        files.truncate(50);
        files.reverse();
        let tabs: Vec<Value> = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| t.diff.is_none())
            .filter_map(|(i, t)| Some(json!({ "root": self.pack(&t.root)?, "now": i == self.tab })))
            .collect();
        let paths: Vec<_> = files.iter().filter_map(|b| b.path.as_deref()).collect();
        if paths.is_empty() {
            let _ = std::fs::remove_file(file_of(&self.cwd));
            return;
        }
        let tree = self.panel_window(crate::buffer::Role::Tree).is_some();
        save_json(&file_of(&self.cwd), &json!({ "files": paths, "tabs": tabs, "tree": tree }));
    }

    /// The windows with files. The panels are left out.
    fn pack(&self, n: &Node) -> Option<Value> {
        match n {
            Node::Leaf(w) => {
                let w = &self.wins[w];
                let path = self.bufs[&w.buf].path.as_ref().filter(|_| self.bufs[&w.buf].is_file())?;
                let now = self
                    .tabs
                    .iter()
                    .any(|t| t.focus == w.id || (self.wins[&t.focus].fixed.is_some() && t.prev == w.id));
                Some(json!({ "file": path, "line": w.cur.line, "col": w.cur.col, "top": w.top, "now": now }))
            }
            Node::Split { across, parts } => {
                let mut v: Vec<Value> = parts.iter().filter_map(|(n, w)| Some(json!([self.pack(n)?, w]))).collect();
                match v.len() {
                    0 => None,
                    1 => Some(v.remove(0)[0].take()),
                    _ => Some(json!({ "across": across, "parts": v })),
                }
            }
        }
    }

    /// Opens the files of last time. False when there is no session.
    pub fn load_session(&mut self) -> bool {
        if !self.keeps_session() {
            return false;
        }
        let v = read_json(&file_of(&self.cwd));
        let mut tabs = Vec::new();
        let mut now = 0;
        for t in v["tabs"].as_array().into_iter().flatten() {
            let mut focus = None;
            let Some(root) = self.unpack(&t["root"], &mut focus) else { continue };
            let mut tab = Tab::new(root, 0);
            tab.focus = focus.unwrap_or(tab.windows()[0]);
            tab.prev = tab.focus;
            if t["now"] == true {
                now = tabs.len();
            }
            tabs.push(tab);
        }
        if tabs.is_empty() {
            return false;
        }
        for w in self.tabs[0].windows() {
            if let Some(w) = self.wins.remove(&w) {
                self.bufs.remove(&w.buf);
            }
        }
        self.tabs = tabs;
        (self.tab, self.last_tab) = (now, now);
        self.layout();
        for p in v["files"].as_array().into_iter().flatten().filter_map(|p| p.as_str()).map(Path::new) {
            if self.find_buffer(p).is_none()
                && p.is_file()
                && let Ok(mut b) = Buffer::open(0, p)
            {
                self.add_buffer(|id| {
                    (b.id, b.asleep) = (id, true);
                    b
                });
            }
        }
        for w in self.tabs[self.tab].windows() {
            self.lsp_open(self.wins[&w].buf);
        }
        let id = self.buf_id();
        self.clock += 1;
        self.buf_mut().used = self.clock;
        self.recent = self.bufs[&id].path.clone().into_iter().chain(std::mem::take(&mut self.recent)).collect();
        if v["tree"] == true {
            self.open_tree();
            self.tree_follow();
        }
        true
    }

    fn unpack(&mut self, v: &Value, focus: &mut Option<usize>) -> Option<Node> {
        if let Some(parts) = v["parts"].as_array() {
            let mut out: Vec<(Node, f32)> = Vec::new();
            for p in parts {
                if let Some(n) = self.unpack(&p[0], focus) {
                    out.push((n, p[1].as_f64().unwrap_or(1.0) as f32));
                }
            }
            return match out.len() {
                0 => None,
                1 => Some(out.remove(0).0),
                _ => Some(Node::Split { across: v["across"] == true, parts: out }),
            };
        }
        let path = Path::new(v["file"].as_str()?);
        if !path.is_file() {
            return None;
        }
        let buf = self.load(path)?;
        let id = self.add_window(buf);
        let n = |k: &str| v[k].as_u64().unwrap_or(0) as usize;
        let at = self.bufs[&buf].text.clamp(pos(n("line"), n("col")));
        if let Some(w) = self.wins.get_mut(&id) {
            (w.cur, w.top) = (at, n("top"));
        }
        if v["now"] == true {
            *focus = Some(id);
        }
        Some(Node::Leaf(id))
    }

    /// Reads the command history and the recent files.
    pub fn load_history(&mut self) {
        let v = read_json(&state_dir().join("history.json"));
        let list = |k: &str| v[k].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(String::from));
        for k in [':', '/'] {
            self.history.insert(k, list(&k.to_string()).collect());
        }
        self.recent = list("recent").map(PathBuf::from).collect();
    }

    /// Another Nib can have written since the start, so its lines stay.
    pub fn save_history(&self) {
        let f = state_dir().join("history.json");
        let v = read_json(&f);
        let old = |k: &str, own: &[String]| -> Vec<String> {
            let all = v[k].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(String::from));
            all.filter(|s| !own.contains(s)).collect()
        };
        let lines = |k: char| {
            let own = self.history.get(&k).cloned().unwrap_or_default();
            let mut all = old(&k.to_string(), &own);
            all.extend(own);
            all.split_off(all.len().saturating_sub(500))
        };
        let mut recent: Vec<String> = self.recent.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        let more = old("recent", &recent);
        recent.extend(more);
        recent.truncate(200);
        save_json(&f, &json!({ ":": lines(':'), "/": lines('/'), "recent": recent }));
    }

    /// Keeps the files, the history and the texts that are not saved. Runs before Nib ends.
    pub fn leave(&mut self) {
        let open: Vec<usize> = self.bufs.keys().copied().collect();
        open.into_iter().for_each(|b| self.autosave(b));
        if self.keep {
            self.save_session();
        }
        self.save_history();
        self.rescue();
    }

    /// Writes the texts that are not saved to the state folder.
    pub fn rescue(&self) {
        let lost = |b: &&Buffer| b.is_file() && b.modified() && !(b.path.is_none() && b.text.text().trim().is_empty());
        let texts: Vec<Value> =
            self.bufs.values().filter(lost).map(|b| json!({ "path": b.path, "text": b.text.lines })).collect();
        if !texts.is_empty() {
            let f = state_dir().join("recovery").join(format!("{}.json", std::process::id()));
            save_json(&f, &json!({ "folder": self.cwd, "texts": texts }));
        }
    }

    /// Brings back the texts of this folder that were not saved last time.
    pub fn take_rescued(&mut self) {
        let mut n = 0;
        for f in std::fs::read_dir(state_dir().join("recovery")).into_iter().flatten().flatten() {
            let v = read_json(&f.path());
            if v["folder"].as_str().map(Path::new) != Some(&self.cwd) {
                continue;
            }
            for t in v["texts"].as_array().into_iter().flatten() {
                let lines: Vec<String> =
                    t["text"].as_array().into_iter().flatten().filter_map(|l| l.as_str().map(String::from)).collect();
                let file = t["path"].as_str().and_then(|p| self.load(Path::new(p)));
                let id = file.unwrap_or_else(|| self.add_buffer(|id| Buffer::new(id, Role::File, "", "")));
                self.set_text(id, &lines);
                self.show(id);
                n += 1;
            }
            let _ = std::fs::remove_file(f.path());
        }
        if n > 0 {
            self.say(format!("Brought back text that was not saved ({n})"));
        }
    }
}
