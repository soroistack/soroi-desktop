//! Cursor themes. XCursor themes work in every app. Hyprcursor themes are sharper, but only
//! Hyprland draws them, so the picker shows them as an extra for Hyprland itself.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct CursorTheme {
    pub name: String,
    pub label: String,
    pub dir: PathBuf,
    pub xcursor: bool,
    pub hyprcursor: bool,
}

pub fn themes(home: &Path) -> Vec<CursorTheme> {
    let mut v = Vec::new();
    for base in super::icons::bases(home) {
        for (name, dir) in super::subdirs(&base) {
            if name == "default" {
                continue;
            }
            let xcursor = dir.join("cursors").is_dir();
            let hyprcursor = dir.join("manifest.hl").is_file() || dir.join("manifest.toml").is_file();
            if !xcursor && !hyprcursor {
                continue;
            }
            let label = std::fs::read_to_string(dir.join("index.theme"))
                .ok()
                .and_then(|t| super::ini::get(&t, "Icon Theme", "Name"))
                .unwrap_or_else(|| name.clone());
            v.push(CursorTheme { name, label, dir, xcursor, hyprcursor });
        }
    }
    super::sort_unique(&mut v, |t| &t.name);
    v
}

/// Cursor shapes the preview shows, each with the old X11 name as a fallback.
pub const PREVIEW: [(&str, &str); 4] = [("default", "left_ptr"), ("pointer", "hand2"), ("text", "xterm"), ("wait", "watch")];

/// One cursor image in premultiplied RGBA.
#[derive(Clone, Debug)]
pub struct Image {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
}

pub fn shape(dir: &Path, names: (&str, &str), want: u32) -> Option<Image> {
    [names.0, names.1].iter().find_map(|n| std::fs::read(dir.join("cursors").join(n)).ok()).and_then(|d| parse(&d, want))
}

const IMAGE: u32 = 0xfffd0002;

/// Reads the first frame nearest `want` pixels from an XCursor file.
pub fn parse(data: &[u8], want: u32) -> Option<Image> {
    let u32_at = |o: usize| Some(u32::from_le_bytes(data.get(o..o + 4)?.try_into().ok()?));
    if data.get(0..4)? != b"Xcur" {
        return None;
    }
    let ntoc = u32_at(12)? as usize;
    let mut best: Option<(u32, usize)> = None;
    for i in 0..ntoc.min(1024) {
        let o = 16 + i * 12;
        if u32_at(o)? != IMAGE {
            continue;
        }
        let size = u32_at(o + 4)?;
        let pos = u32_at(o + 8)? as usize;
        // The first entry of each size is its first frame. Later frames of the same size are skipped.
        if best.is_none_or(|(s, _)| size.abs_diff(want) < s.abs_diff(want)) {
            best = Some((size, pos));
        }
    }
    let (_, pos) = best?;
    let w = u32_at(pos + 16)? as usize;
    let h = u32_at(pos + 20)? as usize;
    if w == 0 || h == 0 || w > 1024 || h > 1024 {
        return None;
    }
    let px = data.get(pos + 36..pos + 36 + w * h * 4)?;
    // XCursor pixels are premultiplied ARGB in little-endian words: B, G, R, A in memory.
    let rgba = px.chunks(4).flat_map(|c| [c[2], c[1], c[0], c[3]]).collect();
    Some(Image { w, h, rgba })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(sizes: &[u32]) -> Vec<u8> {
        let mut d = Vec::new();
        let n = sizes.len() as u32;
        for v in [u32::from_le_bytes(*b"Xcur"), 16, 0x10000, n] {
            d.extend(v.to_le_bytes());
        }
        let mut pos = 16 + 12 * n;
        for &s in sizes {
            for v in [IMAGE, s, pos] {
                d.extend(v.to_le_bytes());
            }
            pos += 36 + 4;
        }
        for &s in sizes {
            for v in [36, IMAGE, s, 1, 1, 1, 0, 0, 0] {
                d.extend(v.to_le_bytes());
            }
            d.extend([s as u8, 2, 3, 255]);
        }
        d
    }

    #[test]
    fn picks_the_nearest_size() {
        let img = parse(&file(&[24, 32, 48]), 40).unwrap();
        assert_eq!((img.w, img.h), (1, 1));
        assert_eq!(img.rgba, [3, 2, 32, 255]);
        assert!(parse(b"nope", 24).is_none());
    }
}
