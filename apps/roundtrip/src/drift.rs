//! Finds the files that changed after the description was written. No model is needed for that: the
//! description keeps a hash of every version it covers.

use std::path::Path;

use crate::model::Api;

const GONE: &str = "gone";
const VERSIONS: usize = 20;
const MAX_FILES: usize = 3000;
const SKIP: [&str; 7] = ["node_modules", "target", "vendor", "dist", "build", "__pycache__", "coverage"];

/// FNV-1a. It only has to notice a change, and it stays the same in every version of Rust.
fn hash(bytes: &[u8]) -> String {
    let h = bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3));
    format!("{h:016x}")
}

fn version(root: &Path, file: &str) -> String {
    std::fs::read(root.join(file)).map_or(GONE.into(), |b| hash(&b))
}

fn walk(root: &Path, rel: &str, out: &mut Vec<String>) {
    let p = root.join(rel);
    if p.is_file() {
        out.push(rel.to_string());
        return;
    }
    let mut names: Vec<String> =
        std::fs::read_dir(p).into_iter().flatten().flatten().filter_map(|d| d.file_name().into_string().ok()).collect();
    names.sort();
    for n in names {
        if !n.starts_with('.') && !SKIP.contains(&n.as_str()) && out.len() < MAX_FILES {
            walk(root, &format!("{}/{n}", rel.trim_end_matches('/')), out);
        }
    }
}

/// The watched files that exist and the source files of the endpoints.
fn files(api: &Api, root: &Path) -> Vec<String> {
    let mut all = Vec::new();
    for w in &api.watch {
        walk(root, w.trim_start_matches("./"), &mut all);
    }
    all.extend(api.endpoints.iter().map(|e| e.file().to_string()).filter(|f| !f.is_empty()));
    all.sort();
    all.dedup();
    all
}

/// The files with a version that the description does not cover.
pub fn changed(api: &Api, root: &Path) -> Vec<String> {
    if api.folder.is_empty() || !root.is_dir() {
        return Vec::new();
    }
    let known = |f: &String| api.known.get(f).is_some_and(|v| v.contains(&version(root, f)));
    files(api, root).into_iter().filter(|f| !known(f)).collect()
}

/// The description covers these files as they are under `root`.
/// `root` can be a worktree. The main checkout has the old version until the merge, and that is no news either.
pub fn mark(api: &mut Api, root: &Path, seen: &[String]) {
    let main = Path::new(&api.folder).to_path_buf();
    for f in seen.iter().filter(|f| !f.is_empty()) {
        let f = f.trim_start_matches("./").to_string();
        let list = api.known.entry(f.clone()).or_default();
        for v in [version(&main, &f), version(root, &f)] {
            list.retain(|x| *x != v);
            list.push(v);
        }
        if list.len() > VERSIONS {
            list.drain(..list.len() - VERSIONS);
        }
    }
}
