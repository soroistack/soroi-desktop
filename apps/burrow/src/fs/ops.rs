//! File changes. Copies, moves and deletes run on a thread and report progress. The rest is quick and runs in place.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui;

pub enum JobMsg {
    Progress { done: u64, total: u64, name: String },
    /// The paths the job made, so the view can select them.
    Done(Result<Vec<PathBuf>, String>),
    /// The first archive in `rest` is locked. The job ends after this, so the view can ask and start again.
    Password { rest: Vec<PathBuf>, wrong: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobKind {
    Copy,
    Move,
    Delete,
    Extract,
    Compress,
}

impl JobKind {
    pub fn verb(self) -> &'static str {
        match self {
            JobKind::Copy => "Copying",
            JobKind::Move => "Moving",
            JobKind::Delete => "Deleting",
            JobKind::Extract => "Extracting",
            JobKind::Compress => "Compressing",
        }
    }
}

pub(super) struct Progress {
    tx: Sender<JobMsg>,
    ctx: egui::Context,
    done: u64,
    pub(super) total: u64,
    last: Instant,
    pub(super) stop: Arc<AtomicBool>,
}

impl Progress {
    pub(super) fn add(&mut self, n: u64, name: &str) {
        self.done += n;
        // A message per chunk would flood the channel. Ten updates a second is smooth enough.
        if self.last.elapsed() > Duration::from_millis(100) {
            self.last = Instant::now();
            let _ = self.tx.send(JobMsg::Progress { done: self.done, total: self.total, name: name.to_string() });
            self.ctx.request_repaint();
        }
    }

    /// True after the user clicked Stop.
    pub(super) fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    pub(super) fn send(&self, m: JobMsg) {
        let _ = self.tx.send(m);
    }
}

pub(super) fn spawn(ctx: egui::Context, work: impl FnOnce(&mut Progress) -> Result<Vec<PathBuf>, String> + Send + 'static) -> Receiver<JobMsg> {
    spawn_stoppable(ctx, Arc::default(), work)
}

/// Like `spawn`. Setting `stop` asks the work to end early.
pub(super) fn spawn_stoppable(
    ctx: egui::Context,
    stop: Arc<AtomicBool>,
    work: impl FnOnce(&mut Progress) -> Result<Vec<PathBuf>, String> + Send + 'static,
) -> Receiver<JobMsg> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut p = Progress { tx: tx.clone(), ctx: ctx.clone(), done: 0, total: 0, last: Instant::now(), stop };
        let r = work(&mut p);
        let _ = tx.send(JobMsg::Done(r));
        ctx.request_repaint();
    });
    rx
}

/// Copies or moves `srcs` into `dest`. A name that is taken gets ` (copy)` added, so nothing is overwritten.
pub fn spawn_paste(ctx: egui::Context, srcs: Vec<PathBuf>, dest: PathBuf, cut: bool) -> Receiver<JobMsg> {
    spawn(ctx, move |p| {
        for s in &srcs {
            if s.is_dir() && dest.starts_with(s) {
                return Err(format!("Cannot put {} inside itself", name_of(s)));
            }
        }
        p.total = srcs.iter().map(|s| tree_size(s)).sum();
        let mut made = Vec::new();
        for s in &srcs {
            if cut && s.parent() == Some(dest.as_path()) {
                made.push(s.clone());
                continue;
            }
            let target = free_name(&dest, &name_of(s), !cut && s.parent() == Some(dest.as_path()));
            if cut {
                match fs::rename(s, &target) {
                    Ok(()) => {
                        p.add(tree_size(&target), &name_of(s));
                        made.push(target);
                        continue;
                    }
                    // Another drive: copy, then delete the original.
                    Err(e) if e.raw_os_error() == Some(libc::EXDEV) => {}
                    Err(e) => return Err(format!("{}: {e}", name_of(s))),
                }
            }
            copy_tree(s, &target, p).map_err(|e| format!("{}: {e}", name_of(s)))?;
            if cut {
                remove(s).map_err(|e| format!("{}: {e}", name_of(s)))?;
            }
            made.push(target);
        }
        Ok(made)
    })
}

/// Deletes for good, without the trash.
pub fn spawn_delete(ctx: egui::Context, paths: Vec<PathBuf>) -> Receiver<JobMsg> {
    spawn(ctx, move |p| {
        p.total = paths.len() as u64;
        for path in &paths {
            remove(path).map_err(|e| format!("{}: {e}", name_of(path)))?;
            p.add(1, &name_of(path));
        }
        Ok(Vec::new())
    })
}

pub(super) fn remove(p: &Path) -> std::io::Result<()> {
    let m = fs::symlink_metadata(p)?;
    if m.is_dir() { fs::remove_dir_all(p) } else { fs::remove_file(p) }
}

pub fn name_of(p: &Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// Bytes in a file or folder. Links count as nothing, because they are copied as links.
pub fn tree_size(p: &Path) -> u64 {
    let Ok(m) = fs::symlink_metadata(p) else { return 0 };
    if m.is_dir() {
        fs::read_dir(p).map_or(0, |rd| rd.flatten().map(|e| tree_size(&e.path())).sum())
    } else if m.is_file() {
        m.len()
    } else {
        0
    }
}

/// `dir/name` if it is free. Else `name (copy).ext`, `name (copy 2).ext` and so on.
pub fn free_name(dir: &Path, name: &str, force_copy: bool) -> PathBuf {
    let plain = dir.join(name);
    if !force_copy && plain.symlink_metadata().is_err() {
        return plain;
    }
    let (stem, ext) = split_ext(name);
    for n in 1.. {
        let tag = if n == 1 { " (copy)".to_string() } else { format!(" (copy {n})") };
        let p = dir.join(format!("{stem}{tag}{ext}"));
        if p.symlink_metadata().is_err() {
            return p;
        }
    }
    unreachable!()
}

/// `photo.tar.gz` splits as `photo` and `.tar.gz`, `.bashrc` keeps its dot.
pub(super) fn split_ext(name: &str) -> (&str, &str) {
    let cut = if let Some(i) = name.find(".tar.") {
        Some(i)
    } else {
        name.rfind('.').filter(|&i| i > 0)
    };
    match cut {
        Some(i) => (&name[..i], &name[i..]),
        None => (name, ""),
    }
}

fn copy_tree(src: &Path, dst: &Path, p: &mut Progress) -> std::io::Result<()> {
    let m = fs::symlink_metadata(src)?;
    let name = name_of(src);
    if m.file_type().is_symlink() {
        symlink(fs::read_link(src)?, dst)?;
    } else if m.is_dir() {
        fs::create_dir(dst)?;
        for e in fs::read_dir(src)? {
            let e = e?;
            copy_tree(&e.path(), &dst.join(e.file_name()), p)?;
        }
        fs::set_permissions(dst, fs::Permissions::from_mode(m.mode()))?;
    } else {
        let mut from = File::open(src)?;
        let mut to = File::create(dst)?;
        let mut buf = vec![0; 1 << 20];
        loop {
            let n = from.read(&mut buf)?;
            if n == 0 {
                break;
            }
            to.write_all(&buf[..n])?;
            p.add(n as u64, &name);
        }
        to.set_permissions(fs::Permissions::from_mode(m.mode()))?;
        if let Ok(t) = m.modified() {
            let _ = to.set_modified(t);
        }
    }
    Ok(())
}

/// Checks a new name typed by the user. Returns the reason when it cannot be used.
pub fn check_name(dir: &Path, old: Option<&str>, new: &str) -> Result<(), String> {
    let new = new.trim();
    if new.is_empty() {
        return Err("The name is empty".into());
    }
    if new.contains('/') {
        return Err("A name cannot contain /".into());
    }
    if new == "." || new == ".." {
        return Err("This name is reserved".into());
    }
    if Some(new) != old && dir.join(new).symlink_metadata().is_ok() {
        return Err(format!("{new} already exists"));
    }
    Ok(())
}

pub fn rename(dir: &Path, old: &str, new: &str) -> Result<PathBuf, String> {
    check_name(dir, Some(old), new)?;
    let to = dir.join(new.trim());
    fs::rename(dir.join(old), &to).map_err(|e| e.to_string())?;
    Ok(to)
}

/// Makes `New folder`, or `New folder 2` when that is taken.
pub fn new_folder(dir: &Path) -> Result<PathBuf, String> {
    for n in 1..1000 {
        let name = if n == 1 { "New folder".to_string() } else { format!("New folder {n}") };
        let p = dir.join(&name);
        match fs::create_dir(&p) {
            Ok(()) => return Ok(p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("Too many new folders here".into())
}

/// Runs a program without a window of its own and waits for it on a thread, so it leaves no zombie.
fn detach(mut cmd: Command) -> Result<(), String> {
    let name = cmd.get_program().to_string_lossy().into_owned();
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("{name}: {e}"))?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Image types that Pinhole can optimize or convert.
const CONVERTIBLE: [&str; 10] = ["jpg", "jpeg", "jfif", "png", "gif", "webp", "bmp", "tif", "tiff", "ico"];

pub fn convertible(name: &str) -> bool {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    CONVERTIBLE.contains(&ext.as_str())
}

/// Pinhole, the Soroi image viewer, if it is installed. Apps started from the macOS Dock do not get Homebrew's PATH.
pub fn pinhole() -> Option<PathBuf> {
    let paths = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect::<Vec<_>>()).unwrap_or_default();
    let brew = [PathBuf::from("/opt/homebrew/bin"), PathBuf::from("/usr/local/bin")];
    paths.into_iter().chain(brew).map(|d| d.join("pinhole")).find(|p| p.is_file())
}

/// Opens Pinhole's optimize dialog for the images. Pinhole writes the new files.
pub fn optimize_images(bin: &Path, paths: &[PathBuf]) -> Result<(), String> {
    let mut cmd = Command::new(bin);
    cmd.arg("--export").args(paths);
    detach(cmd)
}

/// Opens a file in its default app.
pub fn open(path: &Path) -> Result<(), String> {
    let mut cmd = Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" });
    cmd.arg(path);
    detach(cmd)
}

/// The terminal app to open. Terminal ships with every Mac.
#[cfg(target_os = "macos")]
pub fn terminal() -> Option<String> {
    let apps = ["Ghostty", "iTerm", "WezTerm", "kitty", "Alacritty"];
    let found = apps.iter().find(|a| Path::new(&format!("/Applications/{a}.app")).exists());
    Some(found.map_or("Terminal", |a| a).to_string())
}

#[cfg(target_os = "macos")]
pub fn open_terminal(dir: &Path) -> Result<String, String> {
    let term = terminal().unwrap_or_default();
    let mut cmd = Command::new("open");
    cmd.args(["-a", &term]).arg(dir);
    detach(cmd)?;
    Ok(term)
}

/// The terminal to open: `$TERMINAL` first, then common ones in order.
#[cfg(not(target_os = "macos"))]
pub fn terminal() -> Option<String> {
    let env = std::env::var("TERMINAL").ok().filter(|t| !t.is_empty());
    let known = ["kitty", "foot", "alacritty", "wezterm", "ghostty", "gnome-terminal", "konsole", "xfce4-terminal", "xterm"];
    env.into_iter().chain(known.iter().map(|s| s.to_string())).find(|t| on_path(t))
}

#[cfg(not(target_os = "macos"))]
fn on_path(bin: &str) -> bool {
    let Some(paths) = std::env::var_os("PATH") else { return false };
    std::env::split_paths(&paths).any(|d| d.join(bin).is_file())
}

#[cfg(not(target_os = "macos"))]
pub fn open_terminal(dir: &Path) -> Result<String, String> {
    let term = terminal().ok_or("No terminal found. Set $TERMINAL.")?;
    let mut cmd = Command::new(&term);
    cmd.current_dir(dir);
    detach(cmd)?;
    Ok(term)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn convertible_images() {
        assert!(convertible("Photo.JPG"));
        assert!(convertible("a.webp"));
        assert!(!convertible("a.heic"));
        assert!(!convertible("README"));
    }

    #[test]
    fn names() {
        assert_eq!(split_ext("a.tar.gz"), ("a", ".tar.gz"));
        assert_eq!(split_ext(".bashrc"), (".bashrc", ""));
        assert_eq!(split_ext("Makefile"), ("Makefile", ""));
        let dir = std::env::temp_dir().join(format!("burrow-ops-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("a.txt"), "x").unwrap();
        assert_eq!(free_name(&dir, "a.txt", false), dir.join("a (copy).txt"));
        assert_eq!(free_name(&dir, "b.txt", false), dir.join("b.txt"));
        assert!(check_name(&dir, None, "a.txt").is_err());
        assert!(check_name(&dir, Some("a.txt"), "a.txt").is_ok());
        assert!(check_name(&dir, None, "x/y").is_err());
        assert_eq!(new_folder(&dir).unwrap(), dir.join("New folder"));
        assert_eq!(new_folder(&dir).unwrap(), dir.join("New folder 2"));
        fs::remove_dir_all(&dir).unwrap();
    }

    fn wait(rx: Receiver<JobMsg>) -> Result<Vec<PathBuf>, String> {
        loop {
            if let JobMsg::Done(r) = rx.recv().unwrap() {
                return r;
            }
        }
    }

    #[test]
    fn paste_copies_moves_and_refuses_loops() {
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir().join(format!("burrow-paste-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src/deep")).unwrap();
        fs::create_dir_all(dir.join("dst")).unwrap();
        fs::write(dir.join("src/deep/a.txt"), "hello").unwrap();
        symlink("deep/a.txt", dir.join("src/link")).unwrap();

        let made = wait(spawn_paste(ctx.clone(), vec![dir.join("src")], dir.join("dst"), false)).unwrap();
        assert_eq!(made, vec![dir.join("dst/src")]);
        assert_eq!(fs::read_to_string(dir.join("dst/src/deep/a.txt")).unwrap(), "hello");
        assert_eq!(fs::read_link(dir.join("dst/src/link")).unwrap(), PathBuf::from("deep/a.txt"));

        // A second paste does not overwrite the first copy.
        let made = wait(spawn_paste(ctx.clone(), vec![dir.join("src")], dir.join("dst"), false)).unwrap();
        assert_eq!(made, vec![dir.join("dst/src (copy)")]);

        let made = wait(spawn_paste(ctx.clone(), vec![dir.join("src/deep/a.txt")], dir.clone(), true)).unwrap();
        assert_eq!(made, vec![dir.join("a.txt")]);
        assert!(!dir.join("src/deep/a.txt").exists());

        assert!(wait(spawn_paste(ctx.clone(), vec![dir.join("src")], dir.join("src/deep"), false)).is_err());
        wait(spawn_delete(ctx, vec![dir.join("dst")])).unwrap();
        assert!(!dir.join("dst").exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}
