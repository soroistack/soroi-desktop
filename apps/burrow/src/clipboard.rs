//! The clipboard for copied files. A copy offers the files themselves, and one image also its pixels.
//! It offers no text, so apps paste the file and not its path.
//! On macOS the general pasteboard holds file URLs, see `mac` below. It needs no helper process.
#![cfg_attr(target_os = "macos", allow(dead_code, unused_imports))]

use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Cursor, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use eframe::egui;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{DynamicImage, ImageDecoder, ImageReader};
#[cfg(target_os = "linux")]
use wl_clipboard_rs::{copy, paste};

use crate::fs::{from_uri, uri};

pub const SERVE: &str = "--serve-clipboard";
const GNOME: &str = "x-special/gnome-copied-files";
const KDE_CUT: &str = "application/x-kde-cutselection";
const URI_LIST: &str = "text/uri-list";
const MAX_IMAGE_BYTES: u64 = 80 << 20;

/// Puts files on the macOS pasteboard. A single image also goes as PNG pixels.
#[cfg(target_os = "macos")]
pub fn offer(ctx: &egui::Context, paths: &[PathBuf], cut: bool) -> Receiver<Result<(), String>> {
    let (tx, rx) = mpsc::channel();
    let paths = paths.to_vec();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let png = match (paths.as_slice(), cut) {
            ([one], false) => image_offers(one).into_iter().find(|(m, _)| m == "image/png").map(|(_, d)| d),
            _ => None,
        };
        let _ = tx.send(mac::write(&paths, png.as_deref(), cut));
        ctx.request_repaint();
    });
    rx
}

/// Puts files on the clipboard. A helper process holds them, so they stay after Burrow closes.
#[cfg(not(target_os = "macos"))]
/// The answer comes when the clipboard is set, or when the desktop does not let the helper set it.
pub fn offer(ctx: &egui::Context, paths: &[PathBuf], cut: bool) -> Receiver<Result<(), String>> {
    let (tx, rx) = mpsc::channel();
    let mut input = Vec::new();
    for p in paths {
        input.extend_from_slice(p.as_os_str().as_bytes());
        input.push(0);
    }
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let helper = start_helper(&input, cut);
        let (child, answer) = match helper {
            Ok((c, a)) => (Some(c), a),
            Err(e) => (None, Err(e.to_string())),
        };
        let _ = tx.send(answer);
        ctx.request_repaint();
        if let Some(mut c) = child {
            let _ = c.wait();
        }
    });
    rx
}

fn start_helper(input: &[u8], cut: bool) -> std::io::Result<(std::process::Child, Result<(), String>)> {
    let mut cmd = Command::new(std::env::current_exe()?);
    cmd.arg(SERVE).arg(if cut { "cut" } else { "copy" });
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    // SAFETY: setsid is async-signal-safe. Its own session keeps the helper alive when a terminal closes.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut child = cmd.spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(input)?;
    }
    let mut line = String::new();
    if let Some(out) = child.stdout.take() {
        BufReader::new(out).read_line(&mut line)?;
    }
    let answer = match line.trim() {
        "ok" => Ok(()),
        "" => Err("the clipboard helper stopped".into()),
        e => Err(e.to_string()),
    };
    Ok((child, answer))
}

/// macOS keeps the pasteboard itself, so it needs no helper process.
#[cfg(target_os = "macos")]
pub fn serve(_kind: Option<&str>) -> Result<(), String> {
    Err("macOS needs no clipboard helper".into())
}

/// The helper process: sets the clipboard, then serves it until something else is copied.
#[cfg(not(target_os = "macos"))]
pub fn serve(kind: Option<&str>) -> Result<(), String> {
    let mut input = Vec::new();
    std::io::stdin().read_to_end(&mut input).map_err(|e| e.to_string())?;
    let paths: Vec<PathBuf> = input.split(|b| *b == 0).filter(|p| !p.is_empty()).map(|p| PathBuf::from(OsStr::from_bytes(p))).collect();
    let cut = kind == Some("cut");
    let sources = offers(&paths, cut)
        .into_iter()
        .map(|(mime, data)| copy::MimeSource { source: copy::Source::Bytes(data.into()), mime_type: copy::MimeType::Specific(mime) })
        .collect();
    let mut opts = copy::Options::new();
    opts.foreground(true).omit_additional_text_mime_types(true);
    let ready = opts.prepare_copy_multi(sources).map_err(|e| e.to_string());
    let mut out = std::io::stdout();
    let _ = writeln!(out, "{}", ready.as_ref().err().map_or("ok", |e| e.as_str()));
    let _ = out.flush();
    ready?.serve().map_err(|e| e.to_string())
}

fn offers(paths: &[PathBuf], cut: bool) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    if let ([one], false) = (paths, cut) {
        out.extend(image_offers(one));
    }
    let uris: Vec<String> = paths.iter().map(|p| uri(p)).collect();
    out.push((URI_LIST.into(), format!("{}\r\n", uris.join("\r\n")).into_bytes()));
    out.push((GNOME.into(), format!("{}\n{}", if cut { "cut" } else { "copy" }, uris.join("\n")).into_bytes()));
    out.push((KDE_CUT.into(), if cut { b"1".to_vec() } else { b"0".to_vec() }));
    out
}

/// PNG comes first, because every app accepts it. The file's own bytes follow in their own type.
fn image_offers(path: &Path) -> Vec<(String, Vec<u8>)> {
    let Some(mime) = image_mime(path) else { return Vec::new() };
    if std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_IMAGE_BYTES) {
        return Vec::new();
    }
    let Ok(raw) = std::fs::read(path) else { return Vec::new() };
    let mut out = Vec::new();
    let is_png = image::guess_format(&raw).is_ok_and(|f| f == image::ImageFormat::Png);
    if !is_png && let Some(png) = to_png(&raw) {
        out.push(("image/png".to_string(), png));
    }
    // A wrong extension must not label the bytes, so PNG data always goes out as PNG.
    out.push((if is_png { "image/png".into() } else { mime.to_string() }, raw));
    out
}

pub fn image_mime(path: &Path) -> Option<&'static str> {
    Some(match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        "avif" => "image/avif",
        "heic" => "image/heic",
        "ico" => "image/x-icon",
        "tif" | "tiff" => "image/tiff",
        _ => return None,
    })
}

/// Decodes an image upright, as its EXIF orientation says.
pub fn decode(raw: &[u8]) -> Option<DynamicImage> {
    let mut d = ImageReader::new(Cursor::new(raw)).with_guessed_format().ok()?.into_decoder().ok()?;
    let turn = d.orientation().ok();
    let mut img = DynamicImage::from_decoder(d).ok()?;
    if let Some(o) = turn {
        img.apply_orientation(o);
    }
    Some(img)
}

fn to_png(raw: &[u8]) -> Option<Vec<u8>> {
    let img = decode(raw)?;
    let mut out = Vec::new();
    let enc = PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Adaptive);
    img.write_with_encoder(enc).ok()?;
    Some(out)
}

/// Files on the clipboard, from any file manager, and whether they were cut.
pub struct Files {
    pub paths: Vec<PathBuf>,
    pub cut: bool,
}

/// Reads the files on the clipboard. An app that does not answer within a second counts as no files.
pub fn files() -> Option<Files> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(read());
    });
    let f = rx.recv_timeout(Duration::from_secs(1)).ok().flatten()?;
    let paths: Vec<PathBuf> = f.paths.into_iter().filter(|p| p.symlink_metadata().is_ok()).collect();
    (!paths.is_empty()).then_some(Files { paths, cut: f.cut })
}

#[cfg(target_os = "macos")]
fn read() -> Option<Files> {
    let (paths, cut) = mac::read()?;
    Some(Files { paths, cut })
}

#[cfg(not(target_os = "macos"))]
fn read() -> Option<Files> {
    let types = paste::get_mime_types(paste::ClipboardType::Regular, paste::Seat::Unspecified).ok()?;
    if types.contains(GNOME) {
        return parse_gnome(&contents(GNOME)?);
    }
    if !types.contains(URI_LIST) {
        return None;
    }
    let cut = types.contains(KDE_CUT) && contents(KDE_CUT).is_some_and(|s| s.starts_with('1'));
    Some(Files { paths: parse_uris(&contents(URI_LIST)?), cut })
}

#[cfg(not(target_os = "macos"))]
fn contents(mime: &str) -> Option<String> {
    let (mut pipe, _) = paste::get_contents(paste::ClipboardType::Regular, paste::Seat::Unspecified, paste::MimeType::Specific(mime)).ok()?;
    let mut s = Vec::new();
    pipe.read_to_end(&mut s).ok()?;
    Some(String::from_utf8_lossy(&s).into_owned())
}

fn parse_gnome(s: &str) -> Option<Files> {
    let (head, rest) = s.split_once('\n')?;
    Some(Files { paths: parse_uris(rest), cut: head.trim() == "cut" })
}

fn parse_uris(s: &str) -> Vec<PathBuf> {
    s.lines().filter_map(from_uri).collect()
}

#[cfg(target_os = "macos")]
mod mac {
    use std::path::PathBuf;

    use objc2::rc::Retained;
    use objc2::runtime::ProtocolObject;
    use objc2_app_kit::{NSPasteboard, NSPasteboardItem, NSPasteboardTypeFileURL, NSPasteboardTypePNG, NSPasteboardWriting};
    use objc2_foundation::{NSArray, NSData, NSString};

    use crate::fs::{from_uri, uri};

    /// Finder has no "cut" for files, so Burrow marks its own cut with a private type.
    const CUT: &str = "dev.soroi.burrow.cut";

    pub fn write(paths: &[PathBuf], png: Option<&[u8]>, cut: bool) -> Result<(), String> {
        // SAFETY: the pasteboard type names are immutable statics in AppKit.
        let (file_url, png_type) = unsafe { (NSPasteboardTypeFileURL, NSPasteboardTypePNG) };
        let cut_type = NSString::from_str(CUT);
        let items: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> = paths
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let item = NSPasteboardItem::new();
                item.setString_forType(&NSString::from_str(&uri(p)), file_url);
                if i == 0 {
                    if let Some(png) = png {
                        item.setData_forType(&NSData::with_bytes(png), png_type);
                    }
                    if cut {
                        item.setString_forType(&NSString::from_str("1"), &cut_type);
                    }
                }
                ProtocolObject::from_retained(item)
            })
            .collect();
        let pb = NSPasteboard::generalPasteboard();
        pb.clearContents();
        if pb.writeObjects(&NSArray::from_retained_slice(&items)) {
            Ok(())
        } else {
            Err("macOS did not take the files".into())
        }
    }

    pub fn read() -> Option<(Vec<PathBuf>, bool)> {
        // SAFETY: see `write`.
        let file_url = unsafe { NSPasteboardTypeFileURL };
        let cut_type = NSString::from_str(CUT);
        let items = NSPasteboard::generalPasteboard().pasteboardItems()?;
        let mut paths = Vec::new();
        let mut cut = false;
        for item in items.iter() {
            if let Some(u) = item.stringForType(file_url).and_then(|u| from_uri(&u.to_string())) {
                paths.push(u);
            }
            cut |= item.stringForType(&cut_type).is_some();
        }
        Some((paths, cut))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn types(o: &[(String, Vec<u8>)]) -> Vec<&str> {
        o.iter().map(|(m, _)| m.as_str()).collect()
    }

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("burrow-clip-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn one_image_offers_pixels_and_the_file_but_no_text() {
        let d = folder("image");
        let jpg = d.join("a b.jpg");
        DynamicImage::new_rgb8(6, 4).save(&jpg).unwrap();
        let o = offers(std::slice::from_ref(&jpg), false);
        assert_eq!(types(&o), ["image/png", "image/jpeg", URI_LIST, GNOME, KDE_CUT]);
        assert_eq!(decode(&o[0].1).unwrap().width(), 6);
        assert_eq!(o[1].1, std::fs::read(&jpg).unwrap());
        assert!(String::from_utf8_lossy(&o[2].1).ends_with("a%20b.jpg\r\n"));

        let png = d.join("c.png");
        DynamicImage::new_rgb8(2, 2).save(&png).unwrap();
        assert_eq!(types(&offers(std::slice::from_ref(&png), false)), ["image/png", URI_LIST, GNOME, KDE_CUT]);
        // Cut files and several files go as files only.
        assert_eq!(types(&offers(std::slice::from_ref(&png), true)), [URI_LIST, GNOME, KDE_CUT]);
        assert_eq!(types(&offers(&[png, jpg], false)), [URI_LIST, GNOME, KDE_CUT]);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn reads_what_other_file_managers_copy() {
        let f = parse_gnome("cut\nfile:///tmp/a%20b\nfile:///tmp/c").unwrap();
        assert!(f.cut);
        assert_eq!(f.paths, [PathBuf::from("/tmp/a b"), PathBuf::from("/tmp/c")]);
        assert_eq!(parse_uris("# comment\r\nfile://host/x\r\nhttps://a/b\r\n"), [PathBuf::from("/x")]);
    }
}
