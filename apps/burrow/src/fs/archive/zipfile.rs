//! Zip files: extract with passwords (ZipCrypto and AES), list, and make new ones.

use std::fs::{self, File};
use std::io::{BufWriter, Read};
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use zip::result::ZipError;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipArchive, ZipWriter};

use super::{Fail, copy, safe_rel};
use crate::date;
use crate::fs::ops::{Progress, name_of, tree_size};

fn fail(e: ZipError, with_password: bool) -> Fail {
    match e {
        ZipError::UnsupportedArchive(m) if m == ZipError::PASSWORD_REQUIRED => Fail::Password { wrong: false },
        ZipError::InvalidPassword => Fail::Password { wrong: true },
        ZipError::Io(e) => Fail::Msg(e.to_string()),
        _ if with_password => Fail::Password { wrong: true },
        e => Fail::Msg(e.to_string()),
    }
}

pub(super) fn unpacked_size(a: &Path) -> Option<u64> {
    let z = ZipArchive::new(File::open(a).ok()?).ok()?;
    z.decompressed_size().and_then(|n| u64::try_from(n).ok())
}

pub(super) fn names(a: &Path, max: usize) -> Option<Vec<String>> {
    let z = ZipArchive::new(File::open(a).ok()?).ok()?;
    Some(z.file_names().take(max).map_while(Result::ok).map(|n| n.into_owned()).collect())
}

fn unix_time(t: DateTime) -> Option<i64> {
    date::from_local(t.year().into(), t.month().into(), t.day().into(), t.hour().into(), t.minute().into(), t.second().into())
}

pub(super) fn extract(a: &Path, work: &Path, p: &mut Progress, password: Option<&str>) -> Result<(), Fail> {
    let name = name_of(a);
    let mut z = ZipArchive::new(File::open(a)?).map_err(|e| fail(e, false))?;
    // Links are made last, so no file is written through a link that the archive made.
    let mut links: Vec<(PathBuf, String)> = Vec::new();
    for i in 0..z.len() {
        if p.stopped() {
            return Err(Fail::Stopped);
        }
        let entry = match password {
            Some(pw) => z.by_index_decrypt(i, pw.as_bytes()),
            None => z.by_index(i),
        };
        let mut f = entry.map_err(|e| fail(e, password.is_some()))?;
        let Some(rel) = f.enclosed_name().and_then(|r| safe_rel(&r.to_string_lossy())) else { continue };
        let out = work.join(rel);
        if f.is_dir() {
            fs::create_dir_all(&out)?;
            continue;
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent)?;
        }
        if f.is_symlink() {
            let mut target = String::new();
            f.read_to_string(&mut target)?;
            links.push((out, target));
            continue;
        }
        let locked = f.encrypted();
        let mut w = File::create(&out)?;
        // ZipCrypto checks only one byte of the password. A wrong one often shows up as a bad checksum at the end.
        copy(&mut f, &mut w, p, &name).map_err(|e| match e {
            Fail::Read(_) if locked => Fail::Password { wrong: true },
            e => e,
        })?;
        if let Some(mode) = f.unix_mode() {
            let _ = w.set_permissions(fs::Permissions::from_mode(mode & 0o777));
        }
        if let Some(t) = f.last_modified().and_then(unix_time).and_then(|t| u64::try_from(t).ok()) {
            let _ = w.set_modified(UNIX_EPOCH + Duration::from_secs(t));
        }
    }
    for (out, target) in links {
        symlink(&target, &out)?;
    }
    Ok(())
}

/// Already compressed files are stored as they are. Deflate would only cost time.
fn stored(name: &str) -> bool {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    matches!(
        ext.as_str(),
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "avif" | "heic" | "mp4" | "mkv" | "webm" | "mov" | "m4v" | "mp3" | "ogg"
            | "opus" | "m4a" | "aac" | "zip" | "gz" | "tgz" | "xz" | "zst" | "bz2" | "7z" | "rar" | "docx" | "xlsx" | "pptx"
            | "odt" | "ods" | "odp" | "epub" | "jar" | "apk"
    )
}

fn zip_time(mtime: i64) -> DateTime {
    let Some((y, mo, d, h, mi, s)) = date::local(mtime) else { return DateTime::DEFAULT };
    let parts = (u16::try_from(y), u8::try_from(mo), u8::try_from(d), u8::try_from(h), u8::try_from(mi), u8::try_from(s));
    let (Ok(y), Ok(mo), Ok(d), Ok(h), Ok(mi), Ok(s)) = parts else { return DateTime::DEFAULT };
    DateTime::from_date_and_time(y, mo, d, h, mi, s).unwrap_or(DateTime::DEFAULT)
}

fn add(z: &mut ZipWriter<BufWriter<File>>, path: &Path, name: &str, p: &mut Progress) -> Result<(), Fail> {
    if p.stopped() {
        return Err(Fail::Stopped);
    }
    let m = fs::symlink_metadata(path)?;
    let method = if stored(name) { CompressionMethod::Stored } else { CompressionMethod::Deflated };
    let opts = SimpleFileOptions::default()
        .compression_method(method)
        .unix_permissions(m.mode() & 0o777)
        .last_modified_time(zip_time(m.mtime()))
        .large_file(m.len() >= u64::from(u32::MAX));
    let err = |e: zip::result::ZipError| Fail::Msg(e.to_string());
    if m.file_type().is_symlink() {
        z.add_symlink(name, fs::read_link(path)?.to_string_lossy(), opts).map_err(err)?;
    } else if m.is_dir() {
        z.add_directory(format!("{name}/"), opts).map_err(err)?;
        let mut children: Vec<_> = fs::read_dir(path)?.flatten().map(|e| e.file_name()).collect();
        children.sort();
        for c in children {
            add(z, &path.join(&c), &format!("{name}/{}", c.to_string_lossy()), p)?;
        }
    } else if m.is_file() {
        z.start_file(name, opts).map_err(err)?;
        copy(&mut File::open(path)?, z, p, name)?;
    }
    Ok(())
}

/// Packs `paths` into the new zip file `out`. Each item keeps its own name at the top of the zip.
pub(super) fn compress(paths: &[PathBuf], out: &Path, p: &mut Progress) -> Result<(), Fail> {
    p.total = paths.iter().map(|x| tree_size(x)).sum();
    let mut z = ZipWriter::new(BufWriter::new(File::create_new(out)?));
    for path in paths {
        add(&mut z, path, &name_of(path), p)?;
    }
    z.finish().map_err(|e| Fail::Msg(e.to_string()))?;
    Ok(())
}
