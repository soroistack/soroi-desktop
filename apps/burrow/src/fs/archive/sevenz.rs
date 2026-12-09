//! 7z files, with AES passwords.

use std::fs::{self, File};
use std::path::Path;
use std::time::SystemTime;

use sevenz_rust2::{Archive, ArchiveReader, Error, Password};

use super::{Fail, copy, safe_rel};
use crate::fs::ops::{Progress, name_of};

pub(super) fn unpacked_size(a: &Path) -> Option<u64> {
    Some(Archive::open(a).ok()?.files.iter().map(|f| f.size()).sum())
}

pub(super) fn names(a: &Path, max: usize) -> Option<Vec<String>> {
    Some(Archive::open(a).ok()?.files.iter().take(max).map(|f| f.name().to_string()).collect())
}

fn fail(e: Error, with_password: bool) -> Fail {
    match e {
        Error::PasswordRequired => Fail::Password { wrong: false },
        Error::MaybeBadPassword(_) => Fail::Password { wrong: with_password },
        Error::ChecksumVerificationFailed if with_password => Fail::Password { wrong: true },
        e => Fail::Msg(e.to_string()),
    }
}

pub(super) fn extract(a: &Path, work: &Path, p: &mut Progress, password: Option<&str>) -> Result<(), Fail> {
    let name = name_of(a);
    let pw = password.map_or_else(Password::empty, Password::from);
    let mut reader = ArchiveReader::new(File::open(a)?, pw).map_err(|e| fail(e, password.is_some()))?;
    // The callback can only return the crate's error. The real reason waits here.
    let mut why: Option<Fail> = None;
    let r = reader.for_each_entries(|entry, data| {
        let mut step = || -> Result<(), Fail> {
            if entry.is_anti_item() {
                return Ok(());
            }
            let Some(rel) = safe_rel(entry.name()) else { return Ok(()) };
            let out = work.join(rel);
            if entry.is_directory() {
                fs::create_dir_all(&out)?;
                return Ok(());
            }
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut w = File::create(&out)?;
            copy(data, &mut w, p, &name)?;
            if entry.has_last_modified_date {
                let _ = w.set_modified(SystemTime::from(entry.last_modified_date()));
            }
            Ok(())
        };
        match step() {
            Ok(()) => Ok(true),
            Err(f) => {
                why = Some(f);
                Err(Error::Other("stopped".into()))
            }
        }
    });
    match (r, why) {
        (Ok(()), _) => Ok(()),
        (Err(_), Some(Fail::Read(_))) if password.is_some() => Err(Fail::Password { wrong: true }),
        (Err(_), Some(f)) => Err(f),
        (Err(e), None) => Err(fail(e, password.is_some())),
    }
}
