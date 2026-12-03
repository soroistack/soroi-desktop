//! Copies an image to the clipboard as PNG, upright and turned like the view.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use eframe::egui::ColorImage;
use image::DynamicImage;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};

use crate::picture::{to_color, upright};

pub enum Copied {
    /// wl-copy holds the image. It stays on the clipboard after Pinhole closes.
    Done,
    /// No wl-copy: the caller hands the pixels to egui's clipboard.
    Pixels(ColorImage),
}

/// Runs on a worker thread. PNG is the type every app accepts on paste.
pub fn prepare(path: &Path, turns: u8) -> Result<Copied, String> {
    let img = turn(upright(path)?, turns);
    #[cfg(target_os = "macos")]
    {
        soroi_desktop_mac::copy_png(&png(&img)?)?;
        return Ok(Copied::Done);
    }
    #[allow(unreachable_code)]
    let wayland = cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some();
    if wayland {
        match wl_copy(&png(&img)?) {
            Ok(()) => return Ok(Copied::Done),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("wl-copy failed: {e}")),
        }
    }
    Ok(Copied::Pixels(to_color(img)))
}

fn turn(img: DynamicImage, turns: u8) -> DynamicImage {
    match turns % 4 {
        1 => img.rotate90(),
        2 => img.rotate180(),
        3 => img.rotate270(),
        _ => img,
    }
}

fn png(img: &DynamicImage) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let enc = PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Adaptive);
    img.write_with_encoder(enc).map_err(|e| e.to_string())?;
    Ok(out)
}

/// wl-copy forks a helper that serves the clipboard, then the parent exits.
fn wl_copy(bytes: &[u8]) -> std::io::Result<()> {
    let mut child = Command::new("wl-copy")
        .arg("--type")
        .arg("image/png")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(bytes)?;
    }
    let status = child.wait()?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(format!("exit {status}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_follow_the_view() {
        let img = DynamicImage::new_rgba8(4, 2);
        assert_eq!(turn(img.clone(), 1).width(), 2);
        assert_eq!(turn(img.clone(), 2).width(), 4);
        assert_eq!(turn(img, 3).height(), 4);
    }

    #[test]
    fn encodes_png() {
        let bytes = png(&DynamicImage::new_rgb8(3, 3)).unwrap();
        assert_eq!(&bytes[1..4], b"PNG");
    }
}
