//! Wallpaper sets and the rules that pick an image for a given time.
//!
//! A set is a folder in the library. If its files are named by hour (`0.jpg` to `23.jpg`, or only
//! some hours), it follows the clock. Any other set cycles through its images every few minutes.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, Local, NaiveTime, TimeZone, Timelike};

const EXTENSIONS: [&str; 5] = ["jpg", "jpeg", "png", "webp", "gif"];

#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub path: PathBuf,
    pub name: String,
    /// The hour this image starts at, when the file is named by hour.
    pub hour: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    ByHour,
    Cycle,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Set {
    pub name: String,
    pub path: PathBuf,
    pub images: Vec<Image>,
    pub kind: Kind,
    /// Comes with Backdrop, see `builtin`.
    pub builtin: bool,
}

/// Reads every folder in `library` that holds at least one image. Sorted by name.
pub fn scan(library: &Path) -> Vec<Set> {
    let Ok(entries) = std::fs::read_dir(library) else {
        return Vec::new();
    };
    let mut sets: Vec<Set> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| read_set(&e.path()))
        .collect();
    sets.sort_by_key(|s| s.name.to_lowercase());
    sets
}

pub fn read_set(dir: &Path) -> Option<Set> {
    let mut images: Vec<Image> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| is_image(p))
        .map(|path| {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let hour = hour_of(&path);
            Image { path, name, hour }
        })
        .collect();
    if images.is_empty() {
        return None;
    }
    // Named by hour only when every file has an hour name. A mixed folder cycles instead.
    let kind = if images.iter().all(|i| i.hour.is_some()) {
        images.sort_by_key(|i| i.hour);
        images.dedup_by_key(|i| i.hour);
        Kind::ByHour
    } else {
        images.sort_by(|a, b| natural(&a.name, &b.name));
        Kind::Cycle
    };
    Some(Set {
        name: dir.file_name()?.to_string_lossy().into_owned(),
        path: dir.to_path_buf(),
        images,
        kind,
        builtin: false,
    })
}

/// The user's sets, then the built-in ones. A built-in set with a taken name is left out.
pub fn scan_all(library: &Path) -> Vec<Set> {
    let mut sets = scan(library);
    for b in crate::builtin::sets() {
        if !sets.iter().any(|s| s.name == b.name) {
            sets.push(b);
        }
    }
    sets
}

/// A set by name: a folder in the library first, else a built-in set.
pub fn find(library: &Path, name: &str) -> Option<Set> {
    if name.is_empty() {
        return None;
    }
    read_set(&library.join(name)).or_else(|| crate::builtin::set(name))
}

/// The images right in the library folder, not in a set. `skip` is the lock screen link.
pub fn loose(library: &Path, skip: Option<&Path>) -> Vec<Image> {
    let Ok(entries) = std::fs::read_dir(library) else {
        return Vec::new();
    };
    let mut images: Vec<Image> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| is_image(p) && Some(p.as_path()) != skip)
        .map(|path| Image {
            name: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            path,
            hour: None,
        })
        .collect();
    images.sort_by(|a, b| natural(&a.name, &b.name));
    images
}

pub fn is_image(p: &Path) -> bool {
    p.is_file()
        && p.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// `7.jpg`, `07.jpg` and `07-sunrise.jpg` all start at 7:00.
fn hour_of(p: &Path) -> Option<u32> {
    let stem = p.file_stem()?.to_str()?;
    let digits: String = stem.chars().take_while(|c| c.is_ascii_digit()).collect();
    let rest = &stem[digits.len()..];
    if digits.is_empty()
        || digits.len() > 2
        || !(rest.is_empty() || rest.starts_with(['-', '_', ' ']))
    {
        return None;
    }
    digits.parse().ok().filter(|h| *h < 24)
}

/// Compares names so `2.jpg` sorts before `10.jpg`.
fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let key = |s: &str| {
        let n: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
        (n.parse::<u64>().unwrap_or(u64::MAX), s.to_lowercase())
    };
    key(a).cmp(&key(b))
}

impl Set {
    /// The image index this set shows at `now`. `every` is the cycle length in minutes.
    pub fn index_at(&self, now: DateTime<Local>, every: u32) -> usize {
        match self.kind {
            Kind::ByHour => {
                let h = now.hour();
                // The latest image that starts at or before this hour. Before the first one, the
                // last image of the previous day stays on.
                self.images
                    .iter()
                    .rposition(|i| i.hour.is_some_and(|ih| ih <= h))
                    .unwrap_or(self.images.len() - 1)
            }
            Kind::Cycle => {
                let slot = now.timestamp().div_euclid(60 * every.max(1) as i64);
                slot.rem_euclid(self.images.len() as i64) as usize
            }
        }
    }

    /// When the image changes next, or None if the set has one image.
    pub fn next_change(&self, now: DateTime<Local>, every: u32) -> Option<DateTime<Local>> {
        if self.images.len() < 2 {
            return None;
        }
        match self.kind {
            Kind::ByHour => {
                let h = now.hour();
                let next = self
                    .images
                    .iter()
                    .filter_map(|i| i.hour)
                    .find(|ih| *ih > h)
                    .map(|ih| (0, ih))
                    .unwrap_or((1, self.images[0].hour?));
                let day = now.date_naive() + Duration::days(next.0);
                let at = day.and_time(NaiveTime::from_hms_opt(next.1, 0, 0)?);
                Local.from_local_datetime(&at).earliest()
            }
            Kind::Cycle => {
                let len = 60 * every.max(1) as i64;
                let next = (now.timestamp().div_euclid(len) + 1) * len;
                Local.timestamp_opt(next, 0).single()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(kind: Kind, names: &[&str]) -> Set {
        Set {
            name: "t".into(),
            path: PathBuf::from("/t"),
            images: names
                .iter()
                .map(|n| Image {
                    path: PathBuf::from(format!("/t/{n}")),
                    name: n.to_string(),
                    hour: hour_of(Path::new(n)),
                })
                .collect(),
            kind,
            builtin: false,
        }
    }

    fn at(h: u32, m: u32) -> DateTime<Local> {
        let d = chrono::NaiveDate::from_ymd_opt(2026, 6, 15).unwrap();
        Local
            .from_local_datetime(&d.and_hms_opt(h, m, 0).unwrap())
            .unwrap()
    }

    #[test]
    fn hour_names() {
        assert_eq!(hour_of(Path::new("7.jpg")), Some(7));
        assert_eq!(hour_of(Path::new("07-sunrise.png")), Some(7));
        assert_eq!(hour_of(Path::new("23.jpg")), Some(23));
        assert_eq!(hour_of(Path::new("24.jpg")), None);
        assert_eq!(hour_of(Path::new("2024.jpg")), None);
        assert_eq!(hour_of(Path::new("7b.jpg")), None);
        assert_eq!(hour_of(Path::new("beach.jpg")), None);
    }

    #[test]
    fn full_day_follows_the_hour() {
        let names: Vec<String> = (0..24).map(|h| format!("{h}.jpg")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let s = set(Kind::ByHour, &refs);
        assert_eq!(s.images[s.index_at(at(14, 30), 60)].name, "14.jpg");
        assert_eq!(s.images[s.index_at(at(0, 0), 60)].name, "0.jpg");
        assert_eq!(s.next_change(at(14, 30), 60), Some(at(15, 0)));
    }

    #[test]
    fn sparse_hours_hold_until_the_next_one() {
        let s = set(Kind::ByHour, &["6.jpg", "12.jpg", "20.jpg"]);
        assert_eq!(s.images[s.index_at(at(9, 0), 60)].name, "6.jpg");
        assert_eq!(s.images[s.index_at(at(23, 0), 60)].name, "20.jpg");
        // Before 6:00 the evening image from the day before stays on.
        assert_eq!(s.images[s.index_at(at(3, 0), 60)].name, "20.jpg");
        assert_eq!(
            s.next_change(at(21, 0), 60),
            Some(at(6, 0) + Duration::days(1))
        );
    }

    #[test]
    fn cycle_changes_every_interval() {
        let s = set(Kind::Cycle, &["a.jpg", "b.jpg", "c.jpg"]);
        let i = s.index_at(at(10, 0), 30);
        assert_eq!(s.index_at(at(10, 29), 30), i);
        assert_eq!(s.index_at(at(10, 30), 30), (i + 1) % 3);
        assert_eq!(s.next_change(at(10, 10), 30), Some(at(10, 30)));
    }

    #[test]
    fn natural_order() {
        let mut v = vec!["10.jpg", "b.jpg", "2.jpg", "a.jpg"];
        v.sort_by(|a, b| natural(a, b));
        assert_eq!(v, ["2.jpg", "10.jpg", "a.jpg", "b.jpg"]);
    }
}
