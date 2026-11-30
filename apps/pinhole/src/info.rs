//! Facts for the details panel: file data and the EXIF fields people look for in photos.

use std::path::Path;
use std::time::SystemTime;

use exif::{In, Tag, Value};

#[derive(Clone, Debug, Default)]
pub struct Info {
    /// Pixel size after the EXIF rotation.
    pub width: u32,
    pub height: u32,
    pub format: String,
    pub bytes: u64,
    pub modified: Option<SystemTime>,
    pub frames: usize,
    pub taken: Option<String>,
    pub camera: Option<String>,
    pub lens: Option<String>,
    pub exposure: Option<String>,
    pub gps: Option<(f64, f64)>,
}

impl Info {
    pub fn read(path: &Path, format: Option<image::ImageFormat>) -> Info {
        let meta = std::fs::metadata(path).ok();
        let mut info = Info {
            format: format
                .map(|f| format!("{f:?}").to_uppercase())
                .unwrap_or_else(|| "Unknown".into()),
            bytes: meta.as_ref().map_or(0, |m| m.len()),
            modified: meta.and_then(|m| m.modified().ok()),
            ..Info::default()
        };
        if let Some(ex) = read_exif(path) {
            info.taken = ascii(&ex, Tag::DateTimeOriginal).map(|d| pretty_date(&d));
            let make = ascii(&ex, Tag::Make).unwrap_or_default();
            let model = ascii(&ex, Tag::Model).unwrap_or_default();
            // Many cameras repeat the make in the model: "Canon" + "Canon EOS R6".
            let camera = if model.to_lowercase().starts_with(&make.to_lowercase()) {
                model
            } else {
                format!("{make} {model}")
            };
            info.camera = Some(camera.trim().to_string()).filter(|s| !s.is_empty());
            info.lens = ascii(&ex, Tag::LensModel);
            info.exposure = exposure(&ex);
            info.gps = gps(&ex);
        }
        info
    }

    pub fn megapixels(&self) -> f64 {
        self.width as f64 * self.height as f64 / 1_000_000.0
    }
}

fn read_exif(path: &Path) -> Option<exif::Exif> {
    let file = std::fs::File::open(path).ok()?;
    exif::Reader::new()
        .read_from_container(&mut std::io::BufReader::new(file))
        .ok()
}

fn ascii(ex: &exif::Exif, tag: Tag) -> Option<String> {
    let f = ex.get_field(tag, In::PRIMARY)?;
    match &f.value {
        Value::Ascii(parts) => {
            let s = parts
                .iter()
                .map(|p| {
                    String::from_utf8_lossy(p)
                        .trim_matches(char::from(0))
                        .trim()
                        .to_string()
                })
                .collect::<Vec<_>>()
                .join(" ");
            Some(s).filter(|s| !s.is_empty())
        }
        _ => None,
    }
}

fn rational(ex: &exif::Exif, tag: Tag) -> Option<f64> {
    match &ex.get_field(tag, In::PRIMARY)?.value {
        Value::Rational(v) => v.first().filter(|r| r.denom != 0).map(|r| r.to_f64()),
        _ => None,
    }
}

fn uint(ex: &exif::Exif, tag: Tag) -> Option<u32> {
    ex.get_field(tag, In::PRIMARY)?.value.get_uint(0)
}

/// "f/2.8 · 1/125 s · ISO 200 · 35 mm", with the parts the file has.
fn exposure(ex: &exif::Exif) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(f) = rational(ex, Tag::FNumber) {
        parts.push(format!("f/{}", trim(f, 1)));
    }
    if let Some(t) = rational(ex, Tag::ExposureTime).filter(|t| *t > 0.0) {
        parts.push(if t < 0.5 {
            format!("1/{} s", (1.0 / t).round())
        } else {
            format!("{} s", trim(t, 1))
        });
    }
    if let Some(iso) = uint(ex, Tag::PhotographicSensitivity) {
        parts.push(format!("ISO {iso}"));
    }
    if let Some(mm) = rational(ex, Tag::FocalLength) {
        parts.push(format!("{} mm", trim(mm, 1)));
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

fn gps(ex: &exif::Exif) -> Option<(f64, f64)> {
    let deg = |tag: Tag, sign_tag: Tag, neg: &str| -> Option<f64> {
        let Value::Rational(v) = &ex.get_field(tag, In::PRIMARY)?.value else {
            return None;
        };
        if v.len() < 3 || v.iter().any(|r| r.denom == 0) {
            return None;
        }
        let d = v[0].to_f64() + v[1].to_f64() / 60.0 + v[2].to_f64() / 3600.0;
        let negative = ascii(ex, sign_tag).is_some_and(|s| s.eq_ignore_ascii_case(neg));
        Some(if negative { -d } else { d })
    };
    let lat = deg(Tag::GPSLatitude, Tag::GPSLatitudeRef, "S")?;
    let lon = deg(Tag::GPSLongitude, Tag::GPSLongitudeRef, "W")?;
    (lat != 0.0 || lon != 0.0).then_some((lat, lon))
}

fn trim(v: f64, decimals: usize) -> String {
    let s = format!("{v:.decimals$}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// EXIF writes "2024:05:01 14:03:22". Shows "2024-05-01 14:03".
fn pretty_date(s: &str) -> String {
    let b = s.as_bytes();
    if b.len() >= 16 && b[4] == b':' && b[7] == b':' {
        format!("{}-{}-{} {}", &s[0..4], &s[5..7], &s[8..10], &s[11..16])
    } else {
        s.to_string()
    }
}

/// "3.4 MB", in steps of 1000 like file managers.
pub fn bytes(n: u64) -> String {
    let units = ["B", "kB", "MB", "GB", "TB"];
    let mut v = n as f64;
    let mut u = 0;
    while v >= 1000.0 && u + 1 < units.len() {
        v /= 1000.0;
        u += 1;
    }
    if u == 0 {
        format!("{n} B")
    } else if v < 10.0 {
        format!("{v:.1} {}", units[u])
    } else {
        format!("{v:.0} {}", units[u])
    }
}

pub fn date(t: SystemTime) -> String {
    chrono::DateTime::<chrono::Local>::from(t)
        .format("%Y-%m-%d %H:%M")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(bytes(512), "512 B");
        assert_eq!(bytes(3_400_000), "3.4 MB");
        assert_eq!(bytes(25_000_000), "25 MB");
        assert_eq!(pretty_date("2024:05:01 14:03:22"), "2024-05-01 14:03");
        assert_eq!(trim(2.80, 1), "2.8");
        assert_eq!(trim(35.0, 1), "35");
    }
}
