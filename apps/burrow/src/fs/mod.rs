pub mod archive;
pub mod ops;
pub mod trash;

use std::cmp::Ordering;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::UNIX_EPOCH;

use eframe::egui;

/// What a file is, from its extension. Decides the icon color, the Kind column and the tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Folder,
    Image,
    Video,
    Audio,
    Document,
    Text,
    Code,
    Archive,
    Program,
    Other,
}

impl Kind {
    pub fn from_name(name: &str, exec: bool) -> Kind {
        let ext = match name.rsplit_once('.') {
            Some((stem, e)) if !stem.is_empty() => e.to_ascii_lowercase(),
            _ => return if exec { Kind::Program } else { Kind::Other },
        };
        match ext.as_str() {
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "avif" | "heic" | "ico" | "tif" | "tiff" => Kind::Image,
            "mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v" => Kind::Video,
            "mp3" | "flac" | "ogg" | "opus" | "wav" | "m4a" | "aac" => Kind::Audio,
            "pdf" | "doc" | "docx" | "odt" | "xls" | "xlsx" | "ods" | "ppt" | "pptx" | "odp" | "epub" | "csv" => Kind::Document,
            "txt" | "md" | "log" | "rst" | "org" => Kind::Text,
            "rs" | "js" | "ts" | "tsx" | "jsx" | "py" | "go" | "c" | "h" | "cpp" | "hpp" | "java" | "kt" | "rb" | "php"
            | "lua" | "sh" | "bash" | "zsh" | "fish" | "json" | "toml" | "yaml" | "yml" | "xml" | "html" | "css" | "scss"
            | "sql" | "nix" | "vue" | "svelte" | "swift" | "zig" | "conf" | "ini" | "lock" => Kind::Code,
            "zip" | "tar" | "gz" | "tgz" | "txz" | "tzst" | "tbz" | "tbz2" | "xz" | "zst" | "bz2" | "lz" | "lzma" | "7z" | "rar" | "deb" | "rpm" | "iso"
            | "cpio" | "img" => Kind::Archive,
            "appimage" | "exe" | "bin" | "run" => Kind::Program,
            _ if exec => Kind::Program,
            _ => Kind::Other,
        }
    }

    /// Kind column text. Common formats get their own name, the rest their extension.
    pub fn describe(self, name: &str) -> String {
        let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
        let named = match ext.as_str() {
            "md" => Some("Markdown"),
            "txt" => Some("Plain text"),
            "pdf" => Some("PDF document"),
            "rs" => Some("Rust source"),
            "py" => Some("Python script"),
            "js" | "jsx" => Some("JavaScript"),
            "ts" | "tsx" => Some("TypeScript"),
            "sh" | "bash" | "zsh" => Some("Shell script"),
            "json" => Some("JSON"),
            "toml" => Some("TOML"),
            "yaml" | "yml" => Some("YAML"),
            "html" => Some("HTML page"),
            "css" | "scss" => Some("Stylesheet"),
            "csv" => Some("Spreadsheet (CSV)"),
            "xlsx" | "xls" | "ods" => Some("Spreadsheet"),
            "docx" | "doc" | "odt" => Some("Text document"),
            "pptx" | "ppt" | "odp" => Some("Presentation"),
            "iso" | "img" => Some("Disk image"),
            _ => None,
        };
        if let Some(n) = named {
            return n.to_string();
        }
        let up = ext.to_ascii_uppercase();
        match self {
            Kind::Folder => "Folder".into(),
            Kind::Image => format!("{up} image"),
            Kind::Video => format!("{up} video"),
            Kind::Audio => format!("{up} audio"),
            Kind::Archive => format!("{up} archive"),
            Kind::Program => "Program".into(),
            Kind::Document | Kind::Text | Kind::Code if !up.is_empty() => format!("{up} file"),
            _ if up.is_empty() => "File".into(),
            _ => format!("{up} file"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub dir: bool,
    pub link: bool,
    /// A link whose target is gone.
    pub broken: bool,
    pub size: u64,
    pub modified: i64,
    pub mode: u32,
    pub uid: u32,
    pub kind: Kind,
    /// Item count for folders. `None` until the second pass counts it, or when the folder cannot be read.
    pub items: Option<usize>,
}

impl Entry {
    pub fn hidden(&self) -> bool {
        self.base().starts_with('.')
    }

    /// The last part of the name. Search results have their whole path as the name.
    pub fn base(&self) -> &str {
        self.name.rsplit('/').next().unwrap_or(&self.name)
    }

    pub fn from_path(path: &Path) -> Option<Entry> {
        let name = path.file_name()?.to_string_lossy().into_owned();
        let lmeta = std::fs::symlink_metadata(path).ok()?;
        let link = lmeta.file_type().is_symlink();
        // A link shows what it points to. A broken link shows the link itself.
        let (meta, broken) = if link {
            match std::fs::metadata(path) {
                Ok(m) => (m, false),
                Err(_) => (lmeta, true),
            }
        } else {
            (lmeta, false)
        };
        let dir = meta.is_dir();
        let mode = meta.permissions().mode();
        let exec = !dir && mode & 0o111 != 0;
        let modified = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
        Some(Entry {
            kind: if dir { Kind::Folder } else { Kind::from_name(&name, exec) },
            name,
            path: path.to_path_buf(),
            dir,
            link,
            broken,
            size: if dir { 0 } else { meta.len() },
            modified,
            mode,
            uid: meta.uid(),
            items: None,
        })
    }
}

pub enum Msg {
    Listed { seq: u64, result: Result<Vec<Entry>, String> },
    Counts { seq: u64, counts: Vec<(usize, Option<usize>)> },
}

/// Lists `dir` on a thread. Sends the entries first, then the item count of each subfolder.
pub fn spawn_list(ctx: egui::Context, dir: PathBuf, seq: u64) -> Receiver<Msg> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let result = list(&dir);
        let dirs: Vec<(usize, PathBuf)> = match &result {
            Ok(v) => v.iter().enumerate().filter(|(_, e)| e.dir).map(|(i, e)| (i, e.path.clone())).collect(),
            Err(_) => Vec::new(),
        };
        if tx.send(Msg::Listed { seq, result }).is_err() {
            return;
        }
        ctx.request_repaint();
        if dirs.is_empty() {
            return;
        }
        let counts = dirs.into_iter().map(|(i, p)| (i, std::fs::read_dir(p).ok().map(Iterator::count))).collect();
        let _ = tx.send(Msg::Counts { seq, counts });
        ctx.request_repaint();
    });
    rx
}

pub fn list(dir: &Path) -> Result<Vec<Entry>, String> {
    let rd = std::fs::read_dir(dir).map_err(|e| describe_err(&e))?;
    Ok(rd.filter_map(Result::ok).filter_map(|d| Entry::from_path(&d.path())).collect())
}

pub fn describe_err(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::PermissionDenied => "You do not have permission to open this folder.".into(),
        std::io::ErrorKind::NotFound => "This folder does not exist any more.".into(),
        _ => e.to_string(),
    }
}

/// Modification time of a folder, to see when its listing is out of date.
pub fn stamp(dir: &Path) -> Option<(i64, i64)> {
    let m = std::fs::metadata(dir).ok()?;
    Some((m.mtime(), m.mtime_nsec()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey {
    Name,
    Size,
    Kind,
    Modified,
}

impl SortKey {
    pub fn key(self) -> &'static str {
        match self {
            SortKey::Name => "name",
            SortKey::Size => "size",
            SortKey::Kind => "kind",
            SortKey::Modified => "modified",
        }
    }

    pub fn from_key(s: &str) -> Option<SortKey> {
        [SortKey::Name, SortKey::Size, SortKey::Kind, SortKey::Modified].into_iter().find(|k| k.key() == s)
    }

    /// Size and date read best newest or largest first.
    pub fn default_desc(self) -> bool {
        matches!(self, SortKey::Size | SortKey::Modified)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    All,
    Folders,
    Images,
    Documents,
    Media,
    Code,
}

impl Tab {
    pub const ALL: [Tab; 6] = [Tab::All, Tab::Folders, Tab::Images, Tab::Documents, Tab::Media, Tab::Code];

    pub fn label(self) -> &'static str {
        match self {
            Tab::All => "All",
            Tab::Folders => "Folders",
            Tab::Images => "Images",
            Tab::Documents => "Documents",
            Tab::Media => "Media",
            Tab::Code => "Code",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Tab::All => "all",
            Tab::Folders => "folders",
            Tab::Images => "images",
            Tab::Documents => "documents",
            Tab::Media => "media",
            Tab::Code => "code",
        }
    }

    pub fn from_key(s: &str) -> Option<Tab> {
        Tab::ALL.into_iter().find(|t| t.key() == s)
    }

    pub fn shows(self, e: &Entry) -> bool {
        match self {
            Tab::Folders => e.dir,
            _ => self.shows_kind(e.kind),
        }
    }

    pub fn shows_kind(self, k: Kind) -> bool {
        match self {
            Tab::All => true,
            Tab::Folders => k == Kind::Folder,
            Tab::Images => k == Kind::Image,
            Tab::Documents => matches!(k, Kind::Document | Kind::Text),
            Tab::Media => matches!(k, Kind::Video | Kind::Audio),
            Tab::Code => k == Kind::Code,
        }
    }
}

/// Visible rows as indexes into `entries`. Folders always come first.
pub fn rows(entries: &[Entry], tab: Tab, filter: &str, hidden: bool, sort: SortKey, desc: bool) -> Vec<usize> {
    let needle = filter.trim().to_lowercase();
    let mut v: Vec<usize> = (0..entries.len())
        .filter(|&i| {
            let e = &entries[i];
            (hidden || !e.hidden()) && tab.shows(e) && (needle.is_empty() || e.name.to_lowercase().contains(&needle))
        })
        .collect();
    v.sort_by(|&a, &b| {
        let (x, y) = (&entries[a], &entries[b]);
        y.dir.cmp(&x.dir).then_with(|| {
            let o = match sort {
                SortKey::Name => Ordering::Equal,
                SortKey::Size if x.dir => x.items.unwrap_or(0).cmp(&y.items.unwrap_or(0)),
                SortKey::Size => x.size.cmp(&y.size),
                SortKey::Kind => x.kind.describe(&x.name).cmp(&y.kind.describe(&y.name)),
                SortKey::Modified => x.modified.cmp(&y.modified),
            };
            let o = o.then_with(|| natural(&x.name, &y.name));
            if desc { o.reverse() } else { o }
        })
    });
    v
}

/// Case-insensitive order that reads numbers as numbers: `file2` comes before `file10`. Leading dots are ignored.
pub fn natural(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.trim_start_matches('.'), b.trim_start_matches('.'));
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        s.push(c);
                        it.next();
                    }
                    s
                };
                let (n, m) = (take(&mut x), take(&mut y));
                let (nt, mt) = (n.trim_start_matches('0'), m.trim_start_matches('0'));
                let o = nt.len().cmp(&mt.len()).then_with(|| nt.cmp(mt));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(c), Some(d)) => {
                let o = c.to_lowercase().cmp(d.to_lowercase());
                if o != Ordering::Equal {
                    return o;
                }
                x.next();
                y.next();
            }
        }
    }
}

/// `rwxr-xr-x` from a mode.
pub fn perms(mode: u32) -> String {
    let mut s = String::with_capacity(9);
    for shift in [6, 3, 0] {
        let b = (mode >> shift) & 7;
        s.push(if b & 4 != 0 { 'r' } else { '-' });
        s.push(if b & 2 != 0 { 'w' } else { '-' });
        s.push(if b & 1 != 0 { 'x' } else { '-' });
    }
    s
}

/// User name for a uid, from /etc/passwd. Falls back to the number.
pub fn owner(uid: u32) -> String {
    let passwd = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
    passwd
        .lines()
        .find_map(|l| {
            let mut f = l.split(':');
            let name = f.next()?;
            f.next()?;
            (f.next()?.parse::<u32>().ok()? == uid).then(|| name.to_string())
        })
        .unwrap_or_else(|| uid.to_string())
}

/// A path for display: the home folder becomes `~`.
pub fn tilde(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

/// Reads what the user typed in the path field: `~`, `~/x`, `file://` URIs and relative paths.
pub fn expand(input: &str, home: &Path, cwd: &Path) -> PathBuf {
    let s = input.trim();
    let s = s.strip_prefix("file://").map(percent_decode).unwrap_or_else(|| s.to_string());
    let p = if s == "~" {
        home.to_path_buf()
    } else if let Some(rest) = s.strip_prefix("~/") {
        home.join(rest)
    } else {
        cwd.join(&s)
    };
    normalize(&p)
}

/// Files listed in clipboard text, one per line, as absolute paths, `~/` paths or `file://` URIs.
/// `None` unless every line names a file that exists, so ordinary text never pastes as files.
pub fn clipboard_paths(text: &str, home: &Path) -> Option<Vec<PathBuf>> {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    if lines.is_empty() {
        return None;
    }
    lines
        .iter()
        .map(|l| {
            let pathlike = l.starts_with('/') || l.starts_with("~/") || l.starts_with("file://");
            let p = expand(l, home, Path::new("/"));
            (pathlike && p.symlink_metadata().is_ok()).then_some(p)
        })
        .collect()
}

/// Removes `.` and `..` without touching the disk, so links keep the path the user came by.
pub fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    if out.as_os_str().is_empty() { PathBuf::from("/") } else { out }
}

pub fn percent_decode(s: &str) -> String {
    String::from_utf8_lossy(&percent_bytes(s)).into_owned()
}

/// A `file://` URI as a path, byte for byte, so names that are not UTF-8 stay whole.
pub fn from_uri(u: &str) -> Option<PathBuf> {
    let rest = u.trim().strip_prefix("file://")?;
    let path = &rest[rest.find('/')?..];
    Some(PathBuf::from(std::ffi::OsString::from_vec(percent_bytes(path))))
}

pub fn uri(p: &Path) -> String {
    let mut out = String::from("file://");
    for &b in p.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn percent_bytes(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && b[i + 1].is_ascii_hexdigit()
            && b[i + 2].is_ascii_hexdigit()
            && let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uris_round_trip() {
        for p in ["/tmp/a b/100%.png", "/tmp/täht#1?.txt"] {
            assert_eq!(from_uri(&uri(Path::new(p))), Some(PathBuf::from(p)));
        }
        assert_eq!(uri(Path::new("/a b")), "file:///a%20b");
        let odd = PathBuf::from(std::ffi::OsString::from_vec(b"/tmp/\xff".to_vec()));
        assert_eq!(from_uri(&uri(&odd)), Some(odd));
        assert_eq!(from_uri("https://a/b"), None);
    }

    #[test]
    fn natural_order() {
        let mut v = vec!["file10", "File2", "file1", ".bashrc", "alpha"];
        v.sort_by(|a, b| natural(a, b));
        assert_eq!(v, vec!["alpha", ".bashrc", "file1", "File2", "file10"]);
        assert_eq!(natural("a01", "a1"), Ordering::Less);
    }

    #[test]
    fn kinds() {
        assert_eq!(Kind::from_name("photo.JPG", false), Kind::Image);
        assert_eq!(Kind::from_name(".bashrc", false), Kind::Other);
        assert_eq!(Kind::from_name("run", true), Kind::Program);
        assert_eq!(Kind::Image.describe("a.png"), "PNG image");
        assert_eq!(Kind::Other.describe("Makefile"), "File");
    }

    #[test]
    fn paths() {
        let home = Path::new("/home/u");
        assert_eq!(expand("~/Documents/../Music", home, Path::new("/")), PathBuf::from("/home/u/Music"));
        assert_eq!(expand("file:///tmp/a%20b", home, Path::new("/")), PathBuf::from("/tmp/a b"));
        assert_eq!(expand("sub", home, Path::new("/etc")), PathBuf::from("/etc/sub"));
        assert_eq!(tilde(Path::new("/home/u/x"), home), "~/x");
        assert_eq!(perms(0o754), "rwxr-xr--");
        assert_eq!(clipboard_paths("/etc/hostname\n", home), Some(vec![PathBuf::from("/etc/hostname")]));
        assert_eq!(clipboard_paths("2115", home), None);
        assert_eq!(clipboard_paths("/etc/hostname\n/no/such/file", home), None);
    }
}
