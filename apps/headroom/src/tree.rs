//! The scanned folder tree. A home folder can hold ten million files, so a node is kept small:
//! names live in one shared string, and children are ranges in one shared index list.

use std::path::{Path, PathBuf};

pub type Id = u32;

pub const ROOT: Id = 0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Dir,
    File,
    /// A folder on another filesystem. The scan does not go into it.
    Mount,
    /// A folder the scan could not read.
    Denied,
    /// Small items a saved scan merged into one entry. The next scan brings them back.
    Rest,
}

#[derive(Clone, Debug)]
pub struct Node {
    /// Bytes on disk: blocks, not the apparent length. Folders hold the sum of their contents.
    pub size: u64,
    pub parent: Id,
    /// Files under this node, itself included for a file.
    pub files: u32,
    /// Modification time in seconds since the epoch.
    pub mtime: u32,
    name: u32,
    name_len: u16,
    pub kind: Kind,
    first: u32,
    count: u32,
}

impl Node {
    pub fn is_dir(&self) -> bool {
        self.kind == Kind::Dir
    }
}

pub struct Tree {
    pub root_path: PathBuf,
    pub nodes: Vec<Node>,
    names: String,
    /// Children of every node, each node's run sorted largest first. Filled by `finish`.
    kids: Vec<Id>,
    /// Folders the scan could not read.
    pub denied: u64,
}

impl Tree {
    pub fn new(root_path: PathBuf) -> Tree {
        let mut t = Tree { root_path, nodes: Vec::new(), names: String::new(), kids: Vec::new(), denied: 0 };
        let name = t.root_path.to_string_lossy().into_owned();
        t.push(ROOT, &name, Kind::Dir, 0, 0);
        t
    }

    fn push(&mut self, parent: Id, name: &str, kind: Kind, size: u64, mtime: i64) -> Id {
        let id = self.nodes.len() as Id;
        // Names longer than 64 KiB do not exist on Linux filesystems, the cut only guards the u16.
        let mut end = name.len().min(u16::MAX as usize);
        while !name.is_char_boundary(end) {
            end -= 1;
        }
        let off = self.names.len() as u32;
        self.names.push_str(&name[..end]);
        self.nodes.push(Node {
            size,
            parent,
            files: u32::from(kind == Kind::File),
            mtime: mtime.clamp(0, u32::MAX as i64) as u32,
            name: off,
            name_len: end as u16,
            kind,
            first: 0,
            count: 0,
        });
        id
    }

    /// Adds a node. Children lists exist only after `finish`.
    pub fn add(&mut self, parent: Id, name: &str, kind: Kind, size: u64, mtime: i64) -> Id {
        self.push(parent, name, kind, size, mtime)
    }

    /// Sets the file count of a node a saved scan brought back.
    pub fn set_files(&mut self, id: Id, files: u32) {
        self.nodes[id as usize].files = files;
    }

    pub fn get(&self, id: Id) -> &Node {
        &self.nodes[id as usize]
    }

    pub fn root(&self) -> &Node {
        self.get(ROOT)
    }

    pub fn name(&self, id: Id) -> &str {
        let n = self.get(id);
        &self.names[n.name as usize..n.name as usize + n.name_len as usize]
    }

    pub fn children(&self, id: Id) -> &[Id] {
        let n = self.get(id);
        &self.kids[n.first as usize..(n.first + n.count) as usize]
    }

    /// Adds sizes up into the folders, then builds the children lists, largest first.
    /// Children always have higher ids than their parents, so one pass from the end is enough.
    pub fn finish(&mut self) {
        let len = self.nodes.len();
        for i in (1..len).rev() {
            let (size, files, parent) = {
                let n = &self.nodes[i];
                (n.size, n.files, n.parent as usize)
            };
            self.nodes[parent].size += size;
            self.nodes[parent].files = self.nodes[parent].files.saturating_add(files);
        }
        self.link();
    }

    /// Builds the children lists from the parent links. A loaded scan has its totals already.
    pub fn link(&mut self) {
        let len = self.nodes.len();
        for n in &mut self.nodes {
            n.count = 0;
        }
        for i in 1..len {
            let p = self.nodes[i].parent as usize;
            self.nodes[p].count += 1;
        }
        let mut at = 0u32;
        for n in &mut self.nodes {
            n.first = at;
            at += n.count;
            n.count = 0;
        }
        self.kids = vec![0; len.saturating_sub(1)];
        for i in 1..len {
            let p = self.nodes[i].parent as usize;
            let n = &mut self.nodes[p];
            self.kids[(n.first + n.count) as usize] = i as Id;
            n.count += 1;
        }
        let nodes = &self.nodes;
        let names = &self.names;
        let name = |id: Id| {
            let n = &nodes[id as usize];
            &names[n.name as usize..n.name as usize + n.name_len as usize]
        };
        for n in nodes {
            let run = &mut self.kids[n.first as usize..(n.first + n.count) as usize];
            run.sort_unstable_by(|&a, &b| nodes[b as usize].size.cmp(&nodes[a as usize].size).then_with(|| name(a).cmp(name(b))));
        }
    }

    /// Ids from the root down to `id`, both included.
    pub fn chain(&self, id: Id) -> Vec<Id> {
        let mut out = vec![id];
        let mut cur = id;
        while cur != ROOT {
            cur = self.get(cur).parent;
            out.push(cur);
        }
        out.reverse();
        out
    }

    pub fn path(&self, id: Id) -> PathBuf {
        let mut p = self.root_path.clone();
        for &i in self.chain(id).iter().skip(1) {
            p.push(self.name(i));
        }
        p
    }

    /// The path of `id` below the root, `.` for the root itself.
    pub fn rel(&self, id: Id) -> String {
        if id == ROOT {
            return ".".into();
        }
        let parts: Vec<&str> = self.chain(id).iter().skip(1).map(|&i| self.name(i)).collect();
        parts.join("/")
    }

    /// Finds a node by its path below the root, like `.cache/yay`.
    pub fn find(&self, rel: &str) -> Option<Id> {
        let mut cur = ROOT;
        for part in Path::new(rel).iter() {
            let part = part.to_str()?;
            if part == "." {
                continue;
            }
            cur = *self.children(cur).iter().find(|&&c| self.name(c) == part)?;
        }
        Some(cur)
    }

    /// Takes a node out of its parent after it went to the trash, and subtracts its size up to the root.
    /// The node stays in the list, so other ids keep their meaning.
    pub fn detach(&mut self, id: Id) {
        if id == ROOT {
            return;
        }
        let (size, files, parent) = (self.get(id).size, self.get(id).files, self.get(id).parent);
        let p = &self.nodes[parent as usize];
        let (first, count) = (p.first as usize, p.count as usize);
        let run = &mut self.kids[first..first + count];
        if let Some(i) = run.iter().position(|&c| c == id) {
            run[i..].rotate_left(1);
            self.nodes[parent as usize].count -= 1;
        }
        for &i in &self.chain(parent) {
            let n = &mut self.nodes[i as usize];
            n.size = n.size.saturating_sub(size);
            n.files = n.files.saturating_sub(files);
        }
    }

    /// True when `id` sits in the subtree of `ancestor`, or is it.
    pub fn is_under(&self, id: Id, ancestor: Id) -> bool {
        let mut cur = id;
        loop {
            if cur == ancestor {
                return true;
            }
            if cur == ROOT {
                return false;
            }
            cur = self.get(cur).parent;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Tree {
        let mut t = Tree::new(PathBuf::from("/home/a"));
        let docs = t.add(ROOT, "docs", Kind::Dir, 4096, 0);
        t.add(docs, "a.pdf", Kind::File, 1000, 0);
        let code = t.add(ROOT, "code", Kind::Dir, 4096, 0);
        t.add(docs, "b.pdf", Kind::File, 3000, 0);
        t.add(code, "main.rs", Kind::File, 500, 0);
        t.finish();
        t
    }

    #[test]
    fn sizes_add_up_and_sort() {
        let t = sample();
        assert_eq!(t.root().size, 4096 * 2 + 1000 + 3000 + 500);
        assert_eq!(t.root().files, 3);
        let first = t.children(ROOT)[0];
        assert_eq!(t.name(first), "docs");
        assert_eq!(t.name(t.children(first)[0]), "b.pdf");
        assert_eq!(t.children(first).len(), 2);
    }

    #[test]
    fn paths_and_find() {
        let t = sample();
        let id = t.find("docs/a.pdf").unwrap();
        assert_eq!(t.path(id), PathBuf::from("/home/a/docs/a.pdf"));
        assert_eq!(t.rel(id), "docs/a.pdf");
        assert_eq!(t.find("."), Some(ROOT));
        assert_eq!(t.find("nope"), None);
        assert!(t.is_under(id, t.find("docs").unwrap()));
        assert!(!t.is_under(id, t.find("code").unwrap()));
    }

    #[test]
    fn detach_subtracts_up_the_chain() {
        let mut t = sample();
        let docs = t.find("docs").unwrap();
        let before = t.root().size;
        t.detach(t.find("docs/b.pdf").unwrap());
        assert_eq!(t.root().size, before - 3000);
        assert_eq!(t.get(docs).size, 4096 + 1000);
        assert_eq!(t.root().files, 2);
        assert_eq!(t.children(docs).len(), 1);
        assert_eq!(t.name(t.children(docs)[0]), "a.pdf");
    }

    #[test]
    fn nodes_stay_small() {
        assert!(std::mem::size_of::<Node>() <= 40, "{}", std::mem::size_of::<Node>());
    }
}
