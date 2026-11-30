//! File filters that apps send: globs, and MIME types turned into globs with the shared MIME database.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::OnceLock;

use crate::fs::Kind;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    pub name: String,
    pub globs: Vec<String>,
    pub mimes: Vec<String>,
}

/// A filter that is ready to test names. No patterns means that every file matches.
#[derive(Clone, Debug, Default)]
pub struct Matcher {
    globs: Vec<Vec<char>>,
}

impl Matcher {
    pub fn new(f: &Filter) -> Matcher {
        let mut globs = f.globs.clone();
        for m in &f.mimes {
            // A type the database does not know cannot hide files.
            match mime_globs(m) {
                Some(g) => globs.extend(g),
                None => return Matcher::default(),
            }
        }
        Matcher { globs: globs.iter().map(|g| g.to_lowercase().chars().collect()).collect() }
    }

    pub fn matches(&self, name: &str) -> bool {
        if self.globs.is_empty() {
            return true;
        }
        let name: Vec<char> = name.to_lowercase().chars().collect();
        self.globs.iter().any(|g| glob(g, &name))
    }
}

impl Matcher {
    /// The kinds of the `*.ext` globs, without the unknown ones.
    pub fn kinds(&self) -> Vec<Kind> {
        self.globs.iter().map(|g| Kind::from_name(&plain(g), false)).filter(|k| *k != Kind::Other).collect()
    }
}

/// `*.[pp][nn][gg]` as `*.png`: each class becomes its first letter.
fn plain(g: &[char]) -> String {
    let mut out = String::new();
    let mut it = g.iter();
    while let Some(&c) = it.next() {
        if c != '[' {
            out.push(c);
            continue;
        }
        out.extend(it.next());
        it.find(|&&x| x == ']');
    }
    out
}

/// `*`, `?` and `[...]`, for lower-case text.
fn glob(p: &[char], s: &[char]) -> bool {
    let Some(&c) = p.first() else { return s.is_empty() };
    match c {
        '*' => (0..=s.len()).any(|i| glob(&p[1..], &s[i..])),
        '?' => !s.is_empty() && glob(&p[1..], &s[1..]),
        '[' => {
            let Some(end) = p.iter().skip(2).position(|&x| x == ']').map(|i| i + 2) else {
                return s.first() == Some(&'[') && glob(&p[1..], &s[1..]);
            };
            let Some(&x) = s.first() else { return false };
            let (not, set) = match p[1] {
                '!' | '^' => (true, &p[2..end]),
                _ => (false, &p[1..end]),
            };
            let mut hit = false;
            let mut i = 0;
            while i < set.len() {
                if i + 2 < set.len() && set[i + 1] == '-' {
                    hit |= (set[i]..=set[i + 2]).contains(&x);
                    i += 3;
                } else {
                    hit |= set[i] == x;
                    i += 1;
                }
            }
            hit != not && glob(&p[end + 1..], &s[1..])
        }
        _ => s.first() == Some(&c) && glob(&p[1..], &s[1..]),
    }
}

#[derive(Default)]
struct MimeDb {
    /// MIME type and glob.
    globs: Vec<(String, String)>,
    /// Parent to children, `text/plain` to `text/x-python`.
    children: HashMap<String, Vec<String>>,
    aliases: HashMap<String, String>,
}

impl MimeDb {
    fn load() -> MimeDb {
        let mut dirs: Vec<PathBuf> = dirs::data_dir().into_iter().collect();
        let system = std::env::var("XDG_DATA_DIRS").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        dirs.extend(system.split(':').map(PathBuf::from));
        let mut db = MimeDb::default();
        for d in dirs {
            let read = |f: &str| std::fs::read_to_string(d.join("mime").join(f)).unwrap_or_default();
            db.add(&read("globs2"), &read("subclasses"), &read("aliases"));
        }
        db
    }

    fn add(&mut self, globs2: &str, subclasses: &str, aliases: &str) {
        for l in globs2.lines().filter(|l| !l.starts_with('#')) {
            let mut f = l.splitn(4, ':').skip(1);
            if let (Some(m), Some(g)) = (f.next(), f.next()) {
                self.globs.push((m.to_string(), g.to_string()));
            }
        }
        for l in subclasses.lines() {
            if let Some((child, parent)) = l.split_once(' ') {
                self.children.entry(parent.to_string()).or_default().push(child.to_string());
            }
        }
        for l in aliases.lines() {
            if let Some((alias, real)) = l.split_once(' ') {
                self.aliases.insert(alias.to_string(), real.to_string());
            }
        }
    }

    /// The globs of a type and its subtypes. `image/*` is every image type. `None` for a type without globs.
    fn find(&self, mime: &str) -> Option<Vec<String>> {
        let mime = self.aliases.get(mime).map_or(mime, String::as_str);
        let hits: Vec<String> = if let Some(prefix) = mime.strip_suffix('*') {
            self.globs.iter().filter(|(m, _)| m.starts_with(prefix)).map(|(_, g)| g.clone()).collect()
        } else {
            let mut family: HashSet<&str> = HashSet::new();
            let mut todo = vec![mime];
            while let Some(m) = todo.pop() {
                if family.insert(m) {
                    todo.extend(self.children.get(m).into_iter().flatten().map(String::as_str));
                }
            }
            self.globs.iter().filter(|(m, _)| family.contains(m.as_str())).map(|(_, g)| g.clone()).collect()
        };
        (!hits.is_empty()).then_some(hits)
    }
}

fn mime_globs(mime: &str) -> Option<Vec<String>> {
    static DB: OnceLock<MimeDb> = OnceLock::new();
    DB.get_or_init(MimeDb::load).find(mime)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(globs: &[&str]) -> Matcher {
        Matcher::new(&Filter { name: String::new(), globs: globs.iter().map(|s| s.to_string()).collect(), mimes: Vec::new() })
    }

    #[test]
    fn globs_match_without_case() {
        // Chromium sends a class for each letter.
        let png = m(&["*.[pP][nN][gG]", "*.jp?g"]);
        assert!(png.matches("a.png") && png.matches("A.PNG") && png.matches("x.y.JPEG"));
        assert!(!png.matches("a.pdf") && !png.matches("png"));
        assert!(m(&[]).matches("anything"));
        assert!(m(&["*"]).matches("") && m(&["[a-c]*.txt"]).matches("bee.txt"));
        assert!(!m(&["[!a]*"]).matches("abc") && m(&["[!a]*"]).matches("xbc"));
        assert_eq!(png.kinds(), [Kind::Image]);
        assert!(m(&["[x"]).matches("[x"));
    }

    #[test]
    fn mime_types_become_globs() {
        let mut db = MimeDb::default();
        db.add("50:image/png:*.png\n50:image/jpeg:*.jpg\n50:text/plain:*.txt\n50:text/x-python:*.py:cs\n", "text/x-python text/plain\n", "image/x-png image/png\n");
        assert_eq!(db.find("image/*").unwrap(), ["*.png", "*.jpg"]);
        assert_eq!(db.find("image/x-png").unwrap(), ["*.png"]);
        assert_eq!(db.find("text/plain").unwrap(), ["*.txt", "*.py"]);
        assert_eq!(db.find("chemical/x"), None);
    }
}
