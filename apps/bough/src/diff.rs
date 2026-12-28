//! Reads git's patches, and cuts one hunk out of a patch to stage or unstage it.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    /// The start of a hunk, by its place in `Diff::hunks`.
    Hunk(usize),
    Same,
    Added,
    Removed,
    /// "No newline at end of file"
    Note,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub kind: LineKind,
    /// Line numbers. 0 where the side has no such line.
    pub old: u32,
    pub new: u32,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    old: (u32, u32),
    new: (u32, u32),
    /// The lines after the `@@` line, as git wrote them. Bytes, because a file can have any encoding.
    body: Vec<u8>,
    /// Its place in `Diff::lines`.
    pub line: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diff {
    pub lines: Vec<Line>,
    pub hunks: Vec<Hunk>,
    /// The `diff --git`, `---` and `+++` lines.
    head: Vec<u8>,
    /// Why there are no lines: a binary file, or only a new file mode.
    pub note: Option<String>,
    /// The file was too large to show whole.
    pub cut: bool,
    /// One plain patch of one file, so a hunk can be staged by itself.
    pub splits: bool,
}

/// The start of `-12,3` or `+4`.
fn range(s: &str) -> Option<(u32, u32)> {
    let s = s.get(1..)?;
    match s.split_once(',') {
        Some((a, b)) => Some((a.parse().ok()?, b.parse().ok()?)),
        None => Some((s.parse().ok()?, 1)),
    }
}

impl Diff {
    pub fn parse(bytes: &[u8], cut: bool) -> Diff {
        let mut d = Diff { cut, ..Default::default() };
        let (mut files, mut merged, mut in_hunk) = (0, false, false);
        let (mut old, mut new) = (0, 0);
        // A patch of a merge has one marker column per parent.
        let mut columns = 1;
        for raw in bytes.split_inclusive(|b| *b == b'\n') {
            let text = String::from_utf8_lossy(raw);
            let text = text.trim_end_matches('\n').trim_end_matches('\r');
            if text.starts_with("diff --") {
                files += 1;
                in_hunk = false;
                merged |= !text.starts_with("diff --git ");
                d.head = raw.to_vec();
            } else if text.starts_with("@@") {
                columns = text.bytes().take_while(|b| *b == b'@').count() - 1;
                let mut parts = text.split(' ').skip(1);
                let a = parts.next().and_then(range).unwrap_or((0, 0));
                let b = parts.nth(columns - 1).and_then(range).unwrap_or((0, 0));
                (old, new) = (a.0, b.0);
                in_hunk = true;
                let at = text.splitn(3, "@@").nth(2).filter(|_| columns == 1).unwrap_or("").trim();
                d.lines.push(Line { kind: LineKind::Hunk(d.hunks.len()), old, new, text: at.into() });
                d.hunks.push(Hunk { old: a, new: b, body: Vec::new(), line: d.lines.len() - 1 });
            } else if in_hunk {
                if let Some(h) = d.hunks.last_mut() {
                    h.body.extend_from_slice(raw);
                }
                let marks = text.get(..columns).unwrap_or(text);
                let shown = text.get(columns..).unwrap_or("").replace('\t', "    ");
                let line = if text.starts_with('\\') {
                    Line { kind: LineKind::Note, old: 0, new: 0, text: "No newline at end of file".into() }
                } else if marks.contains('+') {
                    new += 1;
                    Line { kind: LineKind::Added, old: 0, new: new - 1, text: shown }
                } else if marks.contains('-') {
                    old += 1;
                    Line { kind: LineKind::Removed, old: old - 1, new: 0, text: shown }
                } else {
                    old += 1;
                    new += 1;
                    let old = if columns == 1 { old - 1 } else { 0 };
                    Line { kind: LineKind::Same, old, new: new - 1, text: shown }
                };
                d.lines.push(line);
            } else if text.starts_with("--- ") || text.starts_with("+++ ") {
                d.head.extend_from_slice(raw);
            } else if text.starts_with("Binary files ") {
                d.note = Some("A binary file. There are no lines to show.".into());
            } else if text.starts_with("new mode ") {
                d.note.get_or_insert("Only the file mode changed.".into());
            } else if text.starts_with("rename to ") {
                d.note.get_or_insert("The file moved. Its content is the same.".into());
            }
        }
        if !d.lines.is_empty() {
            d.note = None;
        } else if d.note.is_none() {
            d.note = Some("There are no lines to show.".into());
        }
        d.splits = files == 1 && !merged && !cut && !d.hunks.is_empty();
        d
    }

    /// A patch with only hunk `i`. `undo` makes one for `git apply --reverse`.
    ///
    /// Without the other hunks the two sides have the same line offset. Git looks for the hunk where the
    /// header says, so an old offset could put it at a look-alike place further down.
    pub fn patch(&self, i: usize, undo: bool) -> Vec<u8> {
        let h = &self.hunks[i];
        // A side with no lines counts from the line before it, so its start is one less.
        let first = |(at, n): (u32, u32)| if n == 0 { at + 1 } else { at };
        let start = |first: u32, n: u32| if n == 0 { first - 1 } else { first };
        let (mut old, mut new) = (h.old, h.new);
        if undo {
            old.0 = start(first(new), old.1);
        } else {
            new.0 = start(first(old), new.1);
        }
        let mut out = self.head.clone();
        out.extend(format!("@@ -{},{} +{},{} @@\n", old.0, old.1, new.0, new.1).into_bytes());
        out.extend_from_slice(&h.body);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO: &str = "diff --git a/a.txt b/a.txt\nindex 1..2 100644\n--- a/a.txt\n+++ b/a.txt\n@@ -1,2 +1,4 @@ fn top\n one\n+x\n+y\n two\n@@ -10,2 +12,1 @@\n-ten\n eleven\n\\ No newline at end of file\n";

    #[test]
    fn reads_lines_and_numbers() {
        let d = Diff::parse(TWO.as_bytes(), false);
        assert!(d.splits);
        assert_eq!(d.hunks.len(), 2);
        assert_eq!(d.lines[0].text, "fn top");
        let nums: Vec<(u32, u32)> = d.lines.iter().skip(1).take(4).map(|l| (l.old, l.new)).collect();
        assert_eq!(nums, [(1, 1), (0, 2), (0, 3), (2, 4)]);
        assert_eq!(d.lines.last().unwrap().kind, LineKind::Note);
    }

    #[test]
    fn a_lone_hunk_gets_its_own_line_offset() {
        let d = Diff::parse(TWO.as_bytes(), false);
        let head = |b: Vec<u8>| String::from_utf8(b).unwrap().lines().nth(3).unwrap().to_string();
        assert_eq!(head(d.patch(1, false)), "@@ -10,2 +10,1 @@");
        assert_eq!(head(d.patch(1, true)), "@@ -12,2 +12,1 @@");
    }

    #[test]
    fn a_conflict_shows_both_sides_and_does_not_split() {
        let cc = "diff --cc a.txt\nindex 1,2..0\n--- a/a.txt\n+++ b/a.txt\n@@@ -1,1 -1,1 +1,5 @@@\n++<<<<<<< HEAD\n +ours\n++=======\n+ theirs\n++>>>>>>> x\n";
        let d = Diff::parse(cc.as_bytes(), false);
        assert!(!d.splits);
        assert_eq!(d.lines[2].text, "ours");
        assert_eq!(d.lines[5].new, 5);
        assert!(d.lines[1..].iter().all(|l| l.kind == LineKind::Added));
    }

    #[test]
    fn binary_files_have_a_note() {
        let d = Diff::parse(b"diff --git a/i b/i\nindex 1..2\nBinary files a/i and b/i differ\n", false);
        assert!(d.note.unwrap().contains("binary"));
    }
}
