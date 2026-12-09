//! Archives: extract, compress and list. The work runs in bsdtar, which reads almost every format. Without it, tar,
//! unzip, 7z or unrar take over for their own formats.

use std::ffi::OsString;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::Receiver;

use eframe::egui;

use super::ops::{self, JobMsg, free_name, name_of};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Tar,
    Zip,
    SevenZip,
    Rar,
    /// Disk images and packages. Only bsdtar or 7z reads them.
    Other,
    /// One compressed file, like `notes.txt.gz`. It unpacks to one file.
    Single(&'static str),
}

const SUFFIXES: &[(&str, Format)] = &[
    (".tar.gz", Format::Tar),
    (".tar.xz", Format::Tar),
    (".tar.zst", Format::Tar),
    (".tar.bz2", Format::Tar),
    (".tar.lz", Format::Tar),
    (".tar.lzma", Format::Tar),
    (".tgz", Format::Tar),
    (".txz", Format::Tar),
    (".tzst", Format::Tar),
    (".tbz2", Format::Tar),
    (".tbz", Format::Tar),
    (".tar", Format::Tar),
    (".zip", Format::Zip),
    (".7z", Format::SevenZip),
    (".rar", Format::Rar),
    (".iso", Format::Other),
    (".deb", Format::Other),
    (".rpm", Format::Other),
    (".cpio", Format::Other),
    (".gz", Format::Single("gzip")),
    (".xz", Format::Single("xz")),
    (".zst", Format::Single("zstd")),
    (".bz2", Format::Single("bzip2")),
];

/// The format and the name without its archive ending: `photos.tar.gz` gives `photos`.
pub fn format(name: &str) -> Option<(Format, String)> {
    let lower = name.to_ascii_lowercase();
    let (suffix, f) = SUFFIXES.iter().find(|(s, _)| lower.ends_with(s) && lower.len() > s.len())?;
    Some((*f, name[..name.len() - suffix.len()].to_string()))
}

pub fn is_archive(name: &str) -> bool {
    format(name).is_some()
}

fn which(bin: &str) -> bool {
    let Some(paths) = std::env::var_os("PATH") else { return false };
    std::env::split_paths(&paths).any(|d| d.join(bin).is_file())
}

fn seven_zip() -> Option<&'static str> {
    ["7z", "7zz", "7za"].into_iter().find(|b| which(b))
}

const NEEDS_BSDTAR: &str = "Install bsdtar to open this archive (package libarchive-tools on Debian and Ubuntu)";

/// The command that unpacks `a` into the folder `into`.
fn unpack_cmd(a: &Path, f: Format, into: &Path) -> Result<Command, String> {
    if which("bsdtar") {
        let mut c = Command::new("bsdtar");
        c.arg("-xf").arg(a).arg("-C").arg(into);
        return Ok(c);
    }
    let mut c;
    match f {
        Format::Tar if which("tar") => {
            c = Command::new("tar");
            c.arg("-xf").arg(a).arg("-C").arg(into).arg("--no-same-owner");
        }
        Format::Zip if which("unzip") => {
            c = Command::new("unzip");
            c.arg("-q").arg(a).arg("-d").arg(into);
        }
        Format::Rar if which("unrar") => {
            c = Command::new("unrar");
            c.args(["x", "-y", "-idq"]).arg(a).arg(into);
        }
        Format::Zip | Format::SevenZip | Format::Rar | Format::Other if seven_zip().is_some() => {
            c = Command::new(seven_zip().unwrap_or("7z"));
            let mut out = OsString::from("-o");
            out.push(into);
            c.args(["x", "-y", "-bd"]).arg(out).arg(a);
        }
        _ => return Err(NEEDS_BSDTAR.into()),
    }
    Ok(c)
}

/// Runs `c` and turns a failure into its last error line.
fn run(mut c: Command, stdout: Stdio) -> Result<(), String> {
    let prog = c.get_program().to_string_lossy().into_owned();
    let out = c.stdin(Stdio::null()).stdout(stdout).stderr(Stdio::piped()).output().map_err(|e| format!("{prog}: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let line = err.lines().map(str::trim).rfind(|l| !l.is_empty()).map(str::to_string);
    Err(line.unwrap_or_else(|| format!("{prog} failed ({})", out.status)))
}

fn unpack(a: &Path, f: Format, stem: &str, into: &Path) -> Result<(), String> {
    match f {
        Format::Single(bin) => {
            if !which(bin) {
                return Err(format!("Install {bin} to open this file"));
            }
            let out = fs::File::create(into.join(stem)).map_err(|e| e.to_string())?;
            let mut c = Command::new(bin);
            c.arg("-dc").arg(a);
            run(c, out.into())
        }
        _ => run(unpack_cmd(a, f, into)?, Stdio::null()),
    }
}

/// A new hidden folder in `dest`. The archive unpacks there first, so a failure leaves nothing half done.
fn work_dir(dest: &Path) -> Result<PathBuf, String> {
    for n in 0..1000 {
        let p = dest.join(format!(".burrow-extract-{}-{n}", std::process::id()));
        match fs::create_dir(&p) {
            Ok(()) => return Ok(p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("Cannot make a work folder".into())
}

/// Moves the unpacked files out of `work`. One top item goes straight into `dest`, unless `own_folder` asks for a
/// folder. More items go into a folder named after the archive. Taken names get ` (copy)`.
fn place(work: &Path, dest: &Path, stem: &str, own_folder: bool) -> Result<PathBuf, String> {
    let items: Vec<OsString> = fs::read_dir(work).map_err(|e| e.to_string())?.flatten().map(|e| e.file_name()).collect();
    match items.as_slice() {
        [] => Err("The archive is empty".into()),
        [only] if !own_folder => {
            let to = free_name(dest, &only.to_string_lossy(), false);
            fs::rename(work.join(only), &to).map_err(|e| e.to_string())?;
            let _ = fs::remove_dir(work);
            Ok(to)
        }
        _ => {
            let to = free_name(dest, stem, false);
            fs::rename(work, &to).map_err(|e| e.to_string())?;
            Ok(to)
        }
    }
}

fn extract_one(a: &Path, dest: &Path, own_folder: bool) -> Result<PathBuf, String> {
    let (f, stem) = format(&name_of(a)).ok_or("Burrow cannot open this kind of archive")?;
    let work = work_dir(dest)?;
    let r = unpack(a, f, &stem, &work).and_then(|()| place(&work, dest, &stem, own_folder));
    if r.is_err() {
        let _ = fs::remove_dir_all(&work);
    }
    r
}

/// Extracts each archive into `dest`. Nothing already there is overwritten.
pub fn spawn_extract(ctx: egui::Context, archives: Vec<PathBuf>, dest: PathBuf, own_folder: bool) -> Receiver<JobMsg> {
    ops::spawn(ctx, move |p| {
        p.total = archives.len() as u64;
        let mut made = Vec::new();
        for a in &archives {
            made.push(extract_one(a, &dest, own_folder).map_err(|e| format!("{}: {e}", name_of(a)))?);
            p.add(1, &name_of(a));
        }
        Ok(made)
    })
}

/// `report.pdf` gives `report.zip`, a folder keeps its whole name. Many items give `Archive.zip`.
pub fn zip_name(paths: &[PathBuf]) -> String {
    match paths {
        [one] if one.is_dir() => format!("{}.zip", name_of(one)),
        [one] => format!("{}.zip", ops::split_ext(&name_of(one)).0),
        _ => "Archive.zip".into(),
    }
}

/// Packs `paths`, which share one folder, into a new zip file there.
pub fn spawn_compress(ctx: egui::Context, paths: Vec<PathBuf>) -> Receiver<JobMsg> {
    ops::spawn(ctx, move |p| {
        p.total = 1;
        let dir = paths.first().and_then(|f| f.parent()).ok_or("Nothing to compress")?.to_path_buf();
        let out = free_name(&dir, &zip_name(&paths), false);
        let names: Vec<OsString> = paths.iter().filter_map(|f| f.file_name().map(OsString::from)).collect();
        let c = if which("bsdtar") {
            let mut c = Command::new("bsdtar");
            c.arg("-a").arg("-cf").arg(&out).arg("-C").arg(&dir).arg("--").args(&names);
            c
        } else if which("zip") {
            let mut c = Command::new("zip");
            c.args(["-r", "-q", "-y"]).arg(&out).arg("--").args(&names).current_dir(&dir);
            c
        } else {
            return Err("Install bsdtar or zip to make zip files".into());
        };
        if let Err(e) = run(c, Stdio::null()) {
            let _ = fs::remove_file(&out);
            return Err(e);
        }
        p.add(1, &name_of(&out));
        Ok(vec![out])
    })
}

/// Compressed tars must be read to the end to list them. Bigger ones get no list in the details panel.
const MAX_LIST_BYTES: u64 = 1 << 30;

/// The first `max` paths inside an archive, and whether there are more.
pub fn contents(a: &Path, size: u64, max: usize) -> Option<(Vec<String>, bool)> {
    let (f, _) = format(&name_of(a))?;
    if matches!(f, Format::Single(_)) || (f != Format::Zip && size > MAX_LIST_BYTES) {
        return None;
    }
    let (bin, flag) = match f {
        _ if which("bsdtar") => ("bsdtar", "-tf"),
        Format::Tar if which("tar") => ("tar", "-tf"),
        Format::Zip if which("unzip") => ("unzip", "-Z1"),
        _ => return None,
    };
    let mut c = Command::new(bin);
    c.arg(flag).arg(a);
    let mut child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let reader = BufReader::new(child.stdout.take()?);
    let mut lines = Vec::new();
    let mut more = false;
    for l in reader.lines() {
        let Ok(l) = l else { break };
        if lines.len() == max {
            more = true;
            break;
        }
        lines.push(l.trim_start_matches("./").to_string());
    }
    let _ = child.kill();
    let _ = child.wait();
    lines.retain(|l| !l.is_empty());
    if lines.is_empty() { None } else { Some((lines, more)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(format("a.tar.gz"), Some((Format::Tar, "a".into())));
        assert_eq!(format("Photos.ZIP"), Some((Format::Zip, "Photos".into())));
        assert_eq!(format("log.txt.gz"), Some((Format::Single("gzip"), "log.txt".into())));
        assert_eq!(format("disk.img"), None);
        assert_eq!(format(".zip"), None);
        assert_eq!(zip_name(&[PathBuf::from("/nowhere/report.pdf")]), "report.zip");
        assert_eq!(zip_name(&[PathBuf::from("/a"), PathBuf::from("/b")]), "Archive.zip");
    }

    fn wait(rx: Receiver<JobMsg>) -> Result<Vec<PathBuf>, String> {
        loop {
            if let JobMsg::Done(r) = rx.recv().unwrap() {
                return r;
            }
        }
    }

    #[test]
    fn compress_then_extract() {
        if !which("bsdtar") {
            return;
        }
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir().join(format!("burrow-archive-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src/inner")).unwrap();
        fs::write(dir.join("src/inner/a.txt"), "hello").unwrap();
        fs::write(dir.join("b.txt"), "world").unwrap();

        // One folder: the zip has one top item, so Extract here gives the folder back.
        let zip = wait(spawn_compress(ctx.clone(), vec![dir.join("src")])).unwrap().remove(0);
        assert_eq!(zip, dir.join("src.zip"));
        let out = fs::create_dir(dir.join("out")).map(|()| dir.join("out")).unwrap();
        let made = wait(spawn_extract(ctx.clone(), vec![zip.clone()], out.clone(), false)).unwrap();
        assert_eq!(made, vec![out.join("src")]);
        assert_eq!(fs::read_to_string(out.join("src/inner/a.txt")).unwrap(), "hello");

        // Again: the name is taken, so it gets a copy name and nothing is overwritten.
        let made = wait(spawn_extract(ctx.clone(), vec![zip.clone()], out.clone(), false)).unwrap();
        assert_eq!(made, vec![out.join("src (copy)")]);

        // Two items: they go into a folder named after the archive.
        let two = wait(spawn_compress(ctx.clone(), vec![dir.join("src"), dir.join("b.txt")])).unwrap().remove(0);
        assert_eq!(two, dir.join("Archive.zip"));
        let made = wait(spawn_extract(ctx.clone(), vec![two], out.clone(), false)).unwrap();
        assert_eq!(made, vec![out.join("Archive")]);
        assert_eq!(fs::read_to_string(out.join("Archive/b.txt")).unwrap(), "world");

        // Extract to a folder keeps even one item in its own folder.
        let made = wait(spawn_extract(ctx.clone(), vec![zip.clone()], out.clone(), true)).unwrap();
        assert_eq!(made, vec![out.join("src (copy 2)")]);
        assert!(out.join("src (copy 2)/src/inner/a.txt").exists());

        let (list, more) = contents(&zip, 1, 100).unwrap();
        assert!(list.iter().any(|l| l == "src/inner/a.txt"));
        assert!(!more);

        // A broken archive leaves no work folder behind.
        fs::write(dir.join("bad.zip"), "not a zip").unwrap();
        assert!(wait(spawn_extract(ctx, vec![dir.join("bad.zip")], out.clone(), false)).is_err());
        assert!(fs::read_dir(&out).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with(".burrow")));
        fs::remove_dir_all(&dir).unwrap();
    }
}
