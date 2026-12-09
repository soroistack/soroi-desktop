//! Archives: extract, compress and list. Zip, tar (plain, gz, xz, zst, bz2, lz), 7z and single compressed files are
//! read in Burrow, so they show progress, stop on request and ask for passwords. Rar, disk images and packages go to
//! bsdtar.

mod external;
mod sevenz;
mod tarball;
mod zipfile;

use std::ffi::OsString;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Receiver;

use eframe::egui;

use super::ops::{self, JobMsg, Progress, free_name, name_of};

/// The stream around a tar, or around a single compressed file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    None,
    Gzip,
    Xz,
    Zstd,
    Bzip2,
    Lzip,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Zip,
    Tar(Codec),
    SevenZip,
    /// One compressed file, like `notes.txt.gz`. It unpacks to one file.
    Single(Codec),
    /// Rar, disk images and packages. bsdtar reads them.
    External,
}

const SUFFIXES: &[(&str, Format)] = &[
    (".tar.gz", Format::Tar(Codec::Gzip)),
    (".tgz", Format::Tar(Codec::Gzip)),
    (".tar.xz", Format::Tar(Codec::Xz)),
    (".txz", Format::Tar(Codec::Xz)),
    (".tar.zst", Format::Tar(Codec::Zstd)),
    (".tzst", Format::Tar(Codec::Zstd)),
    (".tar.bz2", Format::Tar(Codec::Bzip2)),
    (".tbz2", Format::Tar(Codec::Bzip2)),
    (".tbz", Format::Tar(Codec::Bzip2)),
    (".tar.lz", Format::Tar(Codec::Lzip)),
    (".tar.lzma", Format::External),
    (".tar", Format::Tar(Codec::None)),
    (".zip", Format::Zip),
    (".7z", Format::SevenZip),
    (".rar", Format::External),
    (".iso", Format::External),
    (".deb", Format::External),
    (".rpm", Format::External),
    (".cpio", Format::External),
    (".gz", Format::Single(Codec::Gzip)),
    (".xz", Format::Single(Codec::Xz)),
    (".zst", Format::Single(Codec::Zstd)),
    (".bz2", Format::Single(Codec::Bzip2)),
    (".lz", Format::Single(Codec::Lzip)),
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

/// Why an archive did not extract.
#[derive(Debug)]
pub(super) enum Fail {
    /// The archive is locked. `wrong` is true when a password was given and did not fit.
    Password { wrong: bool },
    Stopped,
    Msg(String),
    /// Reading the archive failed. In a locked entry that usually means a wrong password.
    Read(String),
}

impl From<io::Error> for Fail {
    fn from(e: io::Error) -> Fail {
        Fail::Msg(e.to_string())
    }
}

impl From<String> for Fail {
    fn from(e: String) -> Fail {
        Fail::Msg(e)
    }
}

/// A path inside an archive made safe to join to the work folder: no root, no `..`. `None` skips the entry.
pub(super) fn safe_rel(name: &str) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for c in Path::new(&name.replace('\\', "/")).components() {
        match c {
            Component::Normal(s) => out.push(s),
            Component::CurDir => {}
            Component::RootDir | Component::Prefix(_) | Component::ParentDir => return None,
        }
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

/// Copies with progress and stops when the user asks.
pub(super) fn copy(r: &mut dyn Read, w: &mut dyn Write, p: &mut Progress, name: &str) -> Result<(), Fail> {
    let mut buf = vec![0; 256 << 10];
    loop {
        if p.stopped() {
            return Err(Fail::Stopped);
        }
        let n = r.read(&mut buf).map_err(|e| Fail::Read(e.to_string()))?;
        if n == 0 {
            return Ok(());
        }
        w.write_all(&buf[..n])?;
        p.add(n as u64, name);
    }
}

/// Counts the bytes read from the archive file, for progress, and fails the read after Stop.
pub(super) struct Counted<'a, R> {
    pub inner: R,
    pub p: &'a mut Progress,
    pub name: &'a str,
}

impl<R: Read> Read for Counted<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.p.stopped() {
            return Err(io::Error::other("stopped"));
        }
        let n = self.inner.read(buf)?;
        self.p.add(n as u64, self.name);
        Ok(n)
    }
}

/// The amount of work in an archive, in the unit its extractor reports: unpacked bytes for zip and 7z, file bytes
/// for the rest.
fn work_size(a: &Path, f: Format) -> u64 {
    let file = fs::metadata(a).map_or(0, |m| m.len());
    match f {
        Format::Zip => zipfile::unpacked_size(a),
        Format::SevenZip => sevenz::unpacked_size(a),
        _ => None,
    }
    .unwrap_or(file)
}

fn unpack(a: &Path, f: Format, stem: &str, work: &Path, p: &mut Progress, password: Option<&str>) -> Result<(), Fail> {
    match f {
        Format::Zip => zipfile::extract(a, work, p, password),
        Format::Tar(c) => tarball::extract(a, c, work, p),
        Format::Single(c) => tarball::unpack_single(a, c, &work.join(stem), p),
        Format::SevenZip => sevenz::extract(a, work, p, password),
        Format::External => external::extract(a, work, p),
    }
}

/// A new hidden folder in `dest`. The archive unpacks there first, so a failure leaves nothing half done.
fn work_dir(dest: &Path) -> Result<PathBuf, String> {
    for n in 0..1000 {
        let p = dest.join(format!(".burrow-extract-{}-{n}", std::process::id()));
        match fs::create_dir(&p) {
            Ok(()) => return Ok(p),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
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

fn extract_one(a: &Path, dest: &Path, own_folder: bool, password: Option<&str>, p: &mut Progress) -> Result<PathBuf, Fail> {
    let (f, stem) = format(&name_of(a)).ok_or_else(|| Fail::Msg("Burrow cannot open this kind of archive".into()))?;
    let work = work_dir(dest)?;
    let r = unpack(a, f, &stem, &work, p, password).and_then(|()| place(&work, dest, &stem, own_folder).map_err(Fail::Msg));
    if r.is_err() {
        let _ = fs::remove_dir_all(&work);
    }
    // A read that failed because of Stop reports a read error. The flag tells the truth.
    if p.stopped() && r.is_err() {
        return Err(Fail::Stopped);
    }
    r
}

/// Extracts each archive into `dest`. Nothing already there is overwritten. `password` is for the first archive.
/// A locked archive ends the job with `JobMsg::Password`, so the view can ask and start again from that one.
pub fn spawn_extract(
    ctx: egui::Context,
    stop: Arc<AtomicBool>,
    archives: Vec<PathBuf>,
    dest: PathBuf,
    own_folder: bool,
    password: Option<String>,
) -> Receiver<JobMsg> {
    ops::spawn_stoppable(ctx, stop, move |p| {
        p.total = archives.iter().filter_map(|a| Some(work_size(a, format(&name_of(a))?.0))).sum();
        let mut made = Vec::new();
        for (i, a) in archives.iter().enumerate() {
            let pw = if i == 0 { password.as_deref() } else { None };
            match extract_one(a, &dest, own_folder, pw, p) {
                Ok(m) => made.push(m),
                Err(Fail::Password { wrong }) => {
                    p.send(JobMsg::Password { rest: archives[i..].to_vec(), wrong });
                    return Ok(made);
                }
                Err(Fail::Stopped) => return Err("The half-done files were removed".into()),
                Err(Fail::Msg(e) | Fail::Read(e)) => return Err(format!("{}: {e}", name_of(a))),
            }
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
pub fn spawn_compress(ctx: egui::Context, stop: Arc<AtomicBool>, paths: Vec<PathBuf>) -> Receiver<JobMsg> {
    ops::spawn_stoppable(ctx, stop, move |p| {
        let dir = paths.first().and_then(|f| f.parent()).ok_or("Nothing to compress")?.to_path_buf();
        let out = free_name(&dir, &zip_name(&paths), false);
        match zipfile::compress(&paths, &out, p) {
            Ok(()) => Ok(vec![out]),
            Err(e) => {
                let _ = fs::remove_file(&out);
                Err(match e {
                    Fail::Stopped => "The half-done zip was removed".into(),
                    Fail::Password { .. } => String::new(),
                    Fail::Msg(m) | Fail::Read(m) => m,
                })
            }
        }
    })
}

/// Compressed tars must be read to the end to list them. Bigger ones get no list in the details panel.
const MAX_LIST_BYTES: u64 = 1 << 30;

/// The first `max` paths inside an archive, and whether there are more.
pub fn contents(a: &Path, size: u64, max: usize) -> Option<(Vec<String>, bool)> {
    let (f, _) = format(&name_of(a))?;
    let mut names = match f {
        Format::Zip => zipfile::names(a, max + 1),
        Format::SevenZip => sevenz::names(a, max + 1),
        Format::Tar(_) | Format::External if size > MAX_LIST_BYTES => None,
        Format::Tar(c) => tarball::names(a, c, max + 1),
        Format::External => external::names(a, max + 1),
        Format::Single(_) => None,
    }?;
    names.retain(|n| !n.is_empty());
    let more = names.len() > max;
    names.truncate(max);
    if names.is_empty() { None } else { Some((names, more)) }
}

#[cfg(test)]
mod tests;
