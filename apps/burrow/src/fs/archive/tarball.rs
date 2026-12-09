//! Tar files, plain or compressed, and single compressed files like `notes.txt.gz`.

use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::Path;

use super::{Codec, Counted, Fail};
use crate::fs::ops::{Progress, name_of};

fn decoder<'a>(codec: Codec, r: impl Read + 'a) -> io::Result<Box<dyn Read + 'a>> {
    Ok(match codec {
        Codec::None => Box::new(r),
        Codec::Gzip => Box::new(flate2::read::MultiGzDecoder::new(r)),
        Codec::Xz => Box::new(lzma_rust2::XzReader::new(r, true)),
        Codec::Zstd => Box::new(ruzstd::decoding::StreamingDecoder::new(r).map_err(io::Error::other)?),
        Codec::Bzip2 => Box::new(bzip2::read::MultiBzDecoder::new(r)),
        Codec::Lzip => Box::new(lzma_rust2::LzipReader::new(r)),
    })
}

/// Unpacks into `work`. `unpack_in` refuses paths with `..` and links that lead out of `work`.
pub(super) fn extract(a: &Path, codec: Codec, work: &Path, p: &mut Progress) -> Result<(), Fail> {
    let name = name_of(a);
    let file = BufReader::new(File::open(a)?);
    let mut ar = tar::Archive::new(decoder(codec, Counted { inner: file, p, name: &name })?);
    ar.set_preserve_mtime(true);
    for entry in ar.entries()? {
        entry?.unpack_in(work)?;
    }
    Ok(())
}

pub(super) fn unpack_single(a: &Path, codec: Codec, out: &Path, p: &mut Progress) -> Result<(), Fail> {
    let name = name_of(a);
    let file = BufReader::new(File::open(a)?);
    let mut r = decoder(codec, Counted { inner: file, p, name: &name })?;
    io::copy(&mut r, &mut File::create_new(out)?)?;
    Ok(())
}

pub(super) fn names(a: &Path, codec: Codec, max: usize) -> Option<Vec<String>> {
    let file = BufReader::new(File::open(a).ok()?);
    let mut ar = tar::Archive::new(decoder(codec, file).ok()?);
    let entries = ar.entries().ok()?;
    let names = entries.take(max).map_while(Result::ok).filter_map(|e| e.path().ok().map(|p| p.to_string_lossy().trim_start_matches("./").to_string()));
    Some(names.collect())
}
