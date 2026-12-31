//! What the person has read of a change, and the comments that go back to the agent.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::buffer::BufId;
use crate::editor::Editor;
use crate::register::{Reg, Shape};
use crate::session::{read_json, save_json, state_file};
use crate::text::Text;

#[derive(Default)]
pub struct Review {
    root: PathBuf,
    /// The text each file had when it was marked as reviewed.
    marks: BTreeMap<String, String>,
    pub comments: Vec<Comment>,
    /// Goes up when a comment changes.
    pub version: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Comment {
    pub path: String,
    line: usize,
    /// The lines it is about. They find the place again after edits.
    code: Vec<String>,
    pub text: String,
    /// The agent has it. It goes away when its lines change.
    pub sent: bool,
}

impl Comment {
    /// The first and the last line it is about now.
    pub fn place(&self, t: &Text) -> Option<(usize, usize)> {
        let n = self.code.len();
        let fits = |i: usize| t.lines.get(i..i + n).is_some_and(|l| l == self.code);
        let at = if fits(self.line) {
            self.line
        } else {
            (0..t.len()).filter(|i| fits(*i)).min_by_key(|i| i.abs_diff(self.line))?
        };
        Some((at, at + n - 1))
    }

    /// The lines for people, counted from 1.
    fn range(&self) -> String {
        let (a, b) = (self.line + 1, self.line + self.code.len());
        if a == b { a.to_string() } else { format!("{a}-{b}") }
    }
}

/// The text the agent gets.
fn message(comments: &[Comment]) -> String {
    let mut s = String::from("Review comments on the changes. Work through each one:\n");
    for (i, c) in comments.iter().enumerate() {
        let lang = Path::new(&c.path).extension().unwrap_or_default().to_string_lossy().into_owned();
        s += &format!(
            "\n{}. `{}:{}`\n\n```{lang}\n{}\n```\n\n{}\n",
            i + 1,
            c.path,
            c.range(),
            c.code.join("\n"),
            c.text
        );
    }
    s
}

/// A short form of the text on disk.
fn print(path: &Path) -> String {
    match std::fs::read(path) {
        Ok(b) => Sha256::digest(b).iter().take(10).map(|b| format!("{b:02x}")).collect(),
        Err(_) => "gone".into(),
    }
}

/// The name and the text of a mark. A commit does not change, so its name is enough.
fn mark(root: &Path, path: &Path, commit: Option<&str>) -> (String, String) {
    match commit {
        Some(c) => (format!("{c}:{}", path.display()), c.into()),
        None => (path.display().to_string(), print(&root.join(path))),
    }
}

impl Editor {
    pub fn load_review(&mut self, root: &Path) {
        if self.review.root == root {
            return;
        }
        let v = read_json(&state_file("reviews", root));
        let text = |v: &Value| v.as_str().unwrap_or("").to_string();
        let comment = |c: &Value| Comment {
            path: text(&c["path"]),
            line: c["line"].as_u64().unwrap_or(0) as usize,
            code: c["code"].as_array().into_iter().flatten().map(text).collect(),
            text: text(&c["text"]),
            sent: c["sent"] == true,
        };
        self.review = Review {
            root: root.into(),
            marks: v["marks"].as_object().into_iter().flatten().map(|(k, v)| (k.clone(), text(v))).collect(),
            comments: v["comments"]
                .as_array()
                .into_iter()
                .flatten()
                .map(comment)
                .filter(|c| !c.code.is_empty())
                .collect(),
            version: self.review.version + 1,
        };
    }

    fn save_review(&mut self) {
        self.review.version += 1;
        let comment =
            |c: &Comment| json!({ "path": c.path, "line": c.line, "code": c.code, "text": c.text, "sent": c.sent });
        let comments: Vec<Value> = self.review.comments.iter().map(comment).collect();
        save_json(
            &state_file("reviews", &self.review.root),
            &json!({ "marks": self.review.marks, "comments": comments }),
        );
        self.fill_files();
        self.dirty = true;
    }

    /// The person has read the file as it is now.
    pub fn is_reviewed(&self, root: &Path, path: &Path, commit: Option<&str>) -> bool {
        let key = commit.map_or(path.display().to_string(), |c| format!("{c}:{}", path.display()));
        self.review.root == root && self.review.marks.get(&key).is_some_and(|m| *m == mark(root, path, commit).1)
    }

    /// Marks the file, and in a diff goes to the next one that is not marked.
    pub fn toggle_reviewed(&mut self) {
        let Some((root, path, commit)) = self.reviewed_file() else {
            return self.say("Only files in a git repository can be reviewed");
        };
        self.load_review(&root);
        let (key, now) = mark(&root, &path, commit.as_deref());
        let on = self.review.marks.get(&key) != Some(&now);
        if on {
            self.review.marks.insert(key, now);
        } else {
            self.review.marks.remove(&key);
        }
        self.save_review();
        if self.diff().is_none() {
            self.say(format!("{}: {}", path.display(), if on { "reviewed" } else { "not reviewed" }));
        } else if on && !self.next_to_review() {
            let n = self.review.comments.iter().filter(|c| !c.sent).count();
            let more = if n > 0 { ". Space y copies your comments for the agent" } else { "" };
            self.say(format!("Every file is reviewed{more}"));
        }
    }

    /// Asks for a comment on lines, or shows the one that is there.
    pub fn edit_comment(&mut self, lines: Option<(usize, usize)>) {
        let Some((root, path, buf, a, b)) = self.comment_lines(lines) else {
            return self.say("Comments go on the lines of a file in git");
        };
        self.load_review(&root);
        let path = path.display().to_string();
        let t = &self.bufs[&buf].text;
        let on = |c: &Comment| c.path == path && c.place(t).is_some_and(|(x, y)| x <= b && a <= y);
        let old = self.review.comments.iter().position(on);
        let code = t.lines[a..=b].to_vec();
        let start = old.map(|i| self.review.comments[i].text.clone()).unwrap_or_default();
        self.prompt("Comment for the agent", &start, move |ed, s| {
            let list = &mut ed.review.comments;
            match (old, s.is_empty()) {
                (Some(i), true) => drop(list.remove(i)),
                (Some(i), false) => (list[i].text, list[i].sent) = (s, false),
                (None, true) => return,
                (None, false) => list.push(Comment { path, line: a, code, text: s, sent: false }),
            }
            ed.save_review();
        });
        if let Some(l) = &mut self.cmdline {
            l.kind = 'c';
        }
    }

    /// Puts the comments on the clipboard, to paste them to the agent.
    pub fn copy_comments(&mut self) {
        let Some((root, ..)) =
            self.reviewed_file().or_else(|| Some((self.repo.as_ref()?.root.clone(), PathBuf::new(), None)))
        else {
            return self.say("Not in a git repository");
        };
        self.load_review(&root);
        let mut list = self.review.comments.clone();
        if list.is_empty() {
            return self.say("No comments yet. Space a puts one on the line or the selection");
        }
        for c in &mut list {
            // The line numbers can have moved since.
            if let Some((a, _)) = self.find_buffer(&root.join(&c.path)).and_then(|b| c.place(&self.bufs[&b].text)) {
                c.line = a;
            }
            c.sent = true;
        }
        list.sort_by(|a, b| (&a.path, a.line).cmp(&(&b.path, b.line)));
        self.regs.yank(Some('+'), Reg { text: message(&list), shape: Shape::Chars });
        let n = list.len();
        self.review.comments = list;
        self.save_review();
        self.say(format!("Copied {n} {}. Paste to your agent", if n == 1 { "comment" } else { "comments" }));
    }

    pub fn drop_comments(&mut self) {
        let n = self.review.comments.len();
        if n == 0 {
            return self.say("No comments");
        }
        self.ask(format!("Delete all comments ({n})?"), &[('y', "Delete"), ('n', "Keep")], |ed, c| {
            if c == 'y' {
                ed.review.comments.clear();
                ed.save_review();
            }
        });
    }

    /// The comments on a buffer: the last line of each and the comment.
    pub fn comments_on(&self, id: BufId, path: &Path) -> Vec<(usize, &Comment)> {
        let Ok(rel) = path.strip_prefix(&self.review.root) else { return vec![] };
        let rel = rel.display().to_string();
        let t = &self.bufs[&id].text;
        let on = self.review.comments.iter().filter(|c| c.path == rel);
        on.filter_map(|c| Some((c.place(t)?.1, c))).collect()
    }

    /// Drops comments the agent has answered: it got them and changed their lines.
    pub fn drop_answered(&mut self) {
        let root = self.review.root.clone();
        let answered = |c: &Comment| {
            let b = self.find_buffer(&root.join(&c.path)).filter(|_| c.sent);
            b.is_some_and(|b| c.place(&self.bufs[&b].text).is_none())
        };
        let keep: Vec<bool> = self.review.comments.iter().map(|c| !answered(c)).collect();
        if keep.contains(&false) {
            let mut k = keep.into_iter();
            self.review.comments.retain(|_| k.next() == Some(true));
            self.save_review();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_comment_follows_its_lines_and_reads_well() {
        let c = Comment {
            path: "src/a.rs".into(),
            line: 1,
            code: vec!["b".into(), "c".into()],
            text: "Why twice?".into(),
            sent: false,
        };
        assert_eq!(c.place(&Text::new("a\nb\nc")), Some((1, 2)));
        assert_eq!(c.place(&Text::new("x\ny\na\nb\nc")), Some((3, 4)));
        assert_eq!(c.place(&Text::new("a\nb\nd")), None);
        assert!(message(&[c]).ends_with("1. `src/a.rs:2-3`\n\n```rs\nb\nc\n```\n\nWhy twice?\n"));
    }
}
