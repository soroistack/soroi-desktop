use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use eframe::egui;

use super::*;

/// The job result, and the password request when there was one.
type Outcome = (Result<Vec<PathBuf>, String>, Option<(Vec<PathBuf>, bool)>);

fn wait(rx: Receiver<JobMsg>) -> Outcome {
    let mut asked = None;
    loop {
        match rx.recv().unwrap() {
            JobMsg::Done(r) => return (r, asked),
            JobMsg::Password { rest, wrong } => asked = Some((rest, wrong)),
            JobMsg::Progress { .. } => {}
        }
    }
}

fn extract(a: &Path, dest: &Path, own_folder: bool, password: Option<&str>) -> Outcome {
    let rx = spawn_extract(egui::Context::default(), Arc::default(), vec![a.to_path_buf()], dest.to_path_buf(), own_folder, password.map(String::from));
    wait(rx)
}

fn compress(paths: Vec<PathBuf>) -> PathBuf {
    wait(spawn_compress(egui::Context::default(), Arc::default(), paths)).0.unwrap().remove(0)
}

/// A temp folder with `src/inner/a.txt` ("hello") and `b.txt` ("world").
fn sample(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("burrow-archive-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src/inner")).unwrap();
    fs::create_dir_all(dir.join("out")).unwrap();
    fs::write(dir.join("src/inner/a.txt"), "hello").unwrap();
    fs::write(dir.join("b.txt"), "world").unwrap();
    dir
}

fn no_work_dirs(dir: &Path) -> bool {
    fs::read_dir(dir).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with(".burrow"))
}

#[test]
fn formats() {
    assert_eq!(format("a.tar.gz"), Some((Format::Tar(Codec::Gzip), "a".into())));
    assert_eq!(format("Photos.ZIP"), Some((Format::Zip, "Photos".into())));
    assert_eq!(format("log.txt.gz"), Some((Format::Single(Codec::Gzip), "log.txt".into())));
    assert_eq!(format("x.rar"), Some((Format::External, "x".into())));
    assert_eq!(format("disk.img"), None);
    assert_eq!(format(".zip"), None);
    assert_eq!(zip_name(&[PathBuf::from("/nowhere/report.pdf")]), "report.zip");
    assert_eq!(zip_name(&[PathBuf::from("/a"), PathBuf::from("/b")]), "Archive.zip");
    assert_eq!(safe_rel("a/./b"), Some(PathBuf::from("a/b")));
    assert_eq!(safe_rel("../etc/passwd"), None);
    assert_eq!(safe_rel("/etc/passwd"), None);
    assert_eq!(safe_rel("a\\..\\..\\b"), None);
}

#[test]
fn zip_round_trip() {
    let dir = sample("zip");
    let out = dir.join("out");

    // One folder: the zip has one top item, so Extract here gives the folder back.
    let zip = compress(vec![dir.join("src")]);
    assert_eq!(zip, dir.join("src.zip"));
    assert_eq!(extract(&zip, &out, false, None).0.unwrap(), vec![out.join("src")]);
    assert_eq!(fs::read_to_string(out.join("src/inner/a.txt")).unwrap(), "hello");

    // Again: the name is taken, so it gets a copy name and nothing is overwritten.
    assert_eq!(extract(&zip, &out, false, None).0.unwrap(), vec![out.join("src (copy)")]);

    // Two items go into a folder named after the archive.
    let two = compress(vec![dir.join("src"), dir.join("b.txt")]);
    assert_eq!(two, dir.join("Archive.zip"));
    assert_eq!(extract(&two, &out, false, None).0.unwrap(), vec![out.join("Archive")]);
    assert_eq!(fs::read_to_string(out.join("Archive/b.txt")).unwrap(), "world");

    // Extract to a folder keeps even one item in its own folder.
    assert_eq!(extract(&zip, &out, true, None).0.unwrap(), vec![out.join("src (copy 2)")]);
    assert!(out.join("src (copy 2)/src/inner/a.txt").exists());

    let (list, more) = contents(&zip, 1, 100).unwrap();
    assert!(list.iter().any(|l| l == "src/inner/a.txt"));
    assert!(!more);

    // A broken archive leaves no work folder behind.
    fs::write(dir.join("bad.zip"), "not a zip").unwrap();
    assert!(extract(&dir.join("bad.zip"), &out, false, None).0.is_err());
    assert!(no_work_dirs(&out));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn zip_password() {
    let dir = sample("zip-pw");
    let out = dir.join("out");
    let a = dir.join("secret.zip");
    let mut z = zip::ZipWriter::new(fs::File::create(&a).unwrap());
    let opts = zip::write::SimpleFileOptions::default().with_aes_encryption(zip::AesMode::Aes256, "hunter2");
    z.start_file("note.txt", opts).unwrap();
    z.write_all(b"top secret").unwrap();
    z.finish().unwrap();

    let (r, asked) = extract(&a, &out, false, None);
    assert_eq!(r.unwrap(), Vec::<PathBuf>::new());
    assert_eq!(asked, Some((vec![a.clone()], false)));
    assert_eq!(extract(&a, &out, false, Some("nope")).1, Some((vec![a.clone()], true)));
    assert_eq!(extract(&a, &out, false, Some("hunter2")).0.unwrap(), vec![out.join("note.txt")]);
    assert_eq!(fs::read_to_string(out.join("note.txt")).unwrap(), "top secret");
    assert!(no_work_dirs(&out));
    fs::remove_dir_all(&dir).unwrap();
}

fn tar_bytes(dir: &Path) -> Vec<u8> {
    let mut b = tar::Builder::new(Vec::new());
    b.append_dir_all("src", dir.join("src")).unwrap();
    b.append_path_with_name(dir.join("b.txt"), "b.txt").unwrap();
    b.into_inner().unwrap()
}

#[test]
fn tar_codecs() {
    let dir = sample("tar");
    let out = dir.join("out");
    let raw = tar_bytes(&dir);
    let gz = {
        let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        e.write_all(&raw).unwrap();
        e.finish().unwrap()
    };
    let xz = {
        let mut w = lzma_rust2::XzWriter::new(Vec::new(), lzma_rust2::XzOptions::with_preset(1)).unwrap();
        w.write_all(&raw).unwrap();
        w.finish().unwrap()
    };
    let lz = {
        let mut w = lzma_rust2::LzipWriter::new(Vec::new(), lzma_rust2::LzipOptions::with_preset(1));
        w.write_all(&raw).unwrap();
        w.finish().unwrap()
    };
    let bz = {
        let mut e = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::fast());
        e.write_all(&raw).unwrap();
        e.finish().unwrap()
    };
    let zst = ruzstd::encoding::compress_to_vec(raw.as_slice(), ruzstd::encoding::CompressionLevel::Fastest);
    for (name, bytes) in [("t.tar", &raw), ("t.tar.gz", &gz), ("t.txz", &xz), ("t.tar.lz", &lz), ("t.tar.bz2", &bz), ("t.tar.zst", &zst)] {
        let a = dir.join(name);
        fs::write(&a, bytes).unwrap();
        let made = extract(&a, &out, false, None).0.unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(made, vec![out.join("t")], "{name}");
        assert_eq!(fs::read_to_string(out.join("t/src/inner/a.txt")).unwrap(), "hello", "{name}");
        assert!(contents(&a, bytes.len() as u64, 10).unwrap().0.iter().any(|l| l.ends_with("a.txt")), "{name}");
        fs::remove_dir_all(out.join("t")).unwrap();
    }

    // A single compressed file unpacks to the file inside.
    let mut e = flate2::write::GzEncoder::new(fs::File::create(dir.join("b.txt.gz")).unwrap(), flate2::Compression::fast());
    e.write_all(b"world").unwrap();
    e.finish().unwrap();
    assert_eq!(extract(&dir.join("b.txt.gz"), &out, false, None).0.unwrap(), vec![out.join("b.txt")]);
    assert_eq!(fs::read_to_string(out.join("b.txt")).unwrap(), "world");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn seven_zip() {
    let dir = sample("7z");
    let out = dir.join("out");
    let plain = dir.join("plain.7z");
    sevenz_rust2::compress_to_path(dir.join("src"), &plain).unwrap();
    let made = extract(&plain, &out, true, None).0.unwrap();
    assert_eq!(made, vec![out.join("plain")]);
    assert!(fs::read_dir(out.join("plain")).unwrap().count() > 0);
    let found = |root: &Path| walk(root).iter().any(|p| p.ends_with("a.txt") && fs::read_to_string(p).unwrap() == "hello");
    assert!(found(&out.join("plain")));

    let locked = dir.join("locked.7z");
    sevenz_rust2::compress_to_path_encrypted(dir.join("src"), &locked, "hunter2".into()).unwrap();
    assert_eq!(extract(&locked, &out, true, None).1, Some((vec![locked.clone()], false)));
    assert_eq!(extract(&locked, &out, true, Some("nope")).1, Some((vec![locked.clone()], true)));
    assert_eq!(extract(&locked, &out, true, Some("hunter2")).0.unwrap(), vec![out.join("locked")]);
    assert!(found(&out.join("locked")));
    assert!(no_work_dirs(&out));
    fs::remove_dir_all(&dir).unwrap();
}

fn walk(p: &Path) -> Vec<PathBuf> {
    let mut v = Vec::new();
    for e in fs::read_dir(p).unwrap().flatten() {
        let path = e.path();
        if path.is_dir() { v.extend(walk(&path)) } else { v.push(path) }
    }
    v
}

#[test]
fn stop_removes_half_done_work() {
    let dir = sample("stop");
    let out = dir.join("out");
    let zip = compress(vec![dir.join("src")]);
    let stop = Arc::new(AtomicBool::new(false));
    stop.store(true, Ordering::Relaxed);
    let rx = spawn_extract(egui::Context::default(), stop.clone(), vec![zip], out.clone(), false, None);
    assert!(wait(rx).0.is_err());
    assert!(no_work_dirs(&out));
    assert_eq!(fs::read_dir(&out).unwrap().count(), 0);

    let rx = spawn_compress(egui::Context::default(), stop, vec![dir.join("b.txt")]);
    assert!(wait(rx).0.is_err());
    assert!(!dir.join("b.zip").exists());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn tar_stays_inside() {
    let dir = sample("evil");
    let out = dir.join("out");
    let outside = dir.join("outside");
    fs::create_dir_all(&outside).unwrap();
    let mut b = tar::Builder::new(Vec::new());
    // tar refuses ".." in set_path, so the name goes into the header bytes by hand.
    let mut h = tar::Header::new_old();
    h.as_old_mut().name[..9].copy_from_slice(b"../evil.t");
    h.set_size(4);
    h.set_mode(0o644);
    h.set_cksum();
    b.append(&h, &b"evil"[..]).unwrap();
    let mut l = tar::Header::new_gnu();
    l.set_entry_type(tar::EntryType::Symlink);
    l.set_size(0);
    b.append_link(&mut l, "link", &outside).unwrap();
    let mut f = tar::Header::new_gnu();
    f.set_size(4);
    f.set_mode(0o644);
    b.append_data(&mut f, "link/x.txt", &b"evil"[..]).unwrap();
    fs::write(dir.join("evil.tar"), b.into_inner().unwrap()).unwrap();

    let names = tarball::names(&dir.join("evil.tar"), Codec::None, 10).unwrap();
    assert_eq!(names, ["../evil.t", "link", "link/x.txt"]);
    let _ = extract(&dir.join("evil.tar"), &out, false, None);
    // The work folder sits in `out`, so `../evil.t` would land in `out`.
    assert!(!out.join("evil.t").exists());
    assert!(!dir.join("evil.t").exists());
    assert!(!outside.join("x.txt").exists());
    assert!(no_work_dirs(&out));
    fs::remove_dir_all(&dir).unwrap();
}
