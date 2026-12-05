//! The wallpapers that come with Backdrop. Each one is painted on first use and kept in the data
//! folder, so the packages ship no image files.

use std::path::{Path, PathBuf};

use crate::library::{Image, Kind, Set};
use crate::paint::{self, HOURS, Scene, sky_at};

const SIZE: (u32, u32) = (3840, 2160);

/// Bump it when the painter changes, so old copies are painted again.
const VERSION: &str = "builtin-1";

/// The picture a new user starts with.
pub const DEFAULT: &str = "mist";

pub struct Still {
    pub key: &'static str,
    pub label: &'static str,
}

pub const STILLS: [Still; 8] = [
    Still {
        key: "mist",
        label: "Mist",
    },
    Still {
        key: "linen",
        label: "Linen",
    },
    Still {
        key: "contours",
        label: "Contours",
    },
    Still {
        key: "sunrise",
        label: "Sunrise",
    },
    Still {
        key: "midday",
        label: "Midday",
    },
    Still {
        key: "fjord",
        label: "Fjord",
    },
    Still {
        key: "night",
        label: "Night",
    },
    Still {
        key: "aurora",
        label: "Aurora",
    },
];

/// Sets that follow the clock, one picture for each of `paint::HOURS`.
pub const SETS: [&str; 2] = ["Ridges", "Fjord"];

fn still_scene(key: &str) -> Option<Scene> {
    Some(match key {
        "mist" => Scene::Mist,
        "linen" => Scene::Linen,
        "contours" => Scene::Contours,
        "sunrise" => Scene::Ridges(sky_at(7)),
        "midday" => Scene::Ridges(sky_at(12)),
        "fjord" => Scene::Fjord(sky_at(19)),
        "night" => Scene::Ridges(sky_at(0)),
        "aurora" => Scene::Aurora,
        _ => return None,
    })
}

fn set_scene(name: &str, hour: u32) -> Option<Scene> {
    match name {
        "Ridges" => Some(Scene::Ridges(sky_at(hour))),
        "Fjord" => Some(Scene::Fjord(sky_at(hour))),
        _ => None,
    }
}

fn root() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("backdrop")
}

pub fn dir() -> PathBuf {
    root().join(VERSION)
}

pub fn still_path(key: &str) -> PathBuf {
    dir().join(format!("{key}.jpg"))
}

pub fn label(key: &str) -> &str {
    STILLS
        .iter()
        .find(|s| s.key == key)
        .map_or(key, |s| s.label)
}

/// A built-in set. Its files may not be painted yet.
pub fn set(name: &str) -> Option<Set> {
    if !SETS.contains(&name) {
        return None;
    }
    let path = dir().join("sets").join(name);
    let images = HOURS
        .iter()
        .map(|h| {
            let name = format!("{h:02}.jpg");
            Image {
                path: path.join(&name),
                name,
                hour: Some(*h),
            }
        })
        .collect();
    Some(Set {
        name: name.to_string(),
        path,
        images,
        kind: Kind::ByHour,
        builtin: true,
    })
}

pub fn sets() -> Vec<Set> {
    SETS.iter().filter_map(|n| set(n)).collect()
}

/// Which scene a built-in file shows. None for any other file.
fn scene_of(path: &Path) -> Option<Scene> {
    let rel = path.strip_prefix(dir()).ok()?;
    let parts: Vec<&str> = rel.iter().filter_map(|p| p.to_str()).collect();
    match parts.as_slice() {
        [file] => still_scene(file.strip_suffix(".jpg")?),
        ["sets", set, file] => set_scene(set, file.strip_suffix(".jpg")?.parse().ok()?),
        _ => None,
    }
}

/// Paints `path` when it is a built-in wallpaper that is not on disk yet. Other paths pass.
pub fn ensure(path: &Path) -> Result<(), String> {
    if path.exists() {
        return Ok(());
    }
    let Some(scene) = scene_of(path) else {
        return Ok(());
    };
    let img = paint::render(scene, SIZE.0, SIZE.1);
    save(&img, path).map_err(|e| format!("cannot save {}: {e}", path.display()))
}

/// Every built-in file: the stills first, then the sets.
pub fn all() -> Vec<PathBuf> {
    let stills = STILLS.iter().map(|s| still_path(s.key));
    let sets = sets().into_iter().flat_map(|s| s.images).map(|i| i.path);
    stills.chain(sets).collect()
}

/// Removes the copies an older painter left behind.
pub fn prune() {
    let Ok(entries) = std::fs::read_dir(root()) else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("builtin-") && name != VERSION {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Writes a temp file and renames it, so the app and the rotation never read half a file.
fn save(img: &image::RgbImage, path: &Path) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    {
        let file = std::fs::File::create(&tmp)?;
        let mut enc =
            image::codecs::jpeg::JpegEncoder::new_with_quality(std::io::BufWriter::new(file), 92);
        enc.encode_image(img).map_err(std::io::Error::other)?;
    }
    std::fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_map_back_to_scenes() {
        for s in &STILLS {
            assert!(scene_of(&still_path(s.key)).is_some(), "{}", s.key);
        }
        for set in sets() {
            for i in &set.images {
                assert!(scene_of(&i.path).is_some(), "{}", i.path.display());
            }
        }
        assert!(scene_of(Path::new("/home/me/beach.jpg")).is_none());
        assert!(scene_of(&dir().join("other.jpg")).is_none());
    }

    #[test]
    fn default_is_a_still() {
        assert!(STILLS.iter().any(|s| s.key == DEFAULT));
    }
}
