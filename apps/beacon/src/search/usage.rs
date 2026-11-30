//! Launch counts. Things you open often and recently rank higher.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Use {
    pub count: u32,
    pub last: u64,
}

#[derive(Default)]
pub struct Usage {
    map: HashMap<String, Use>,
}

fn path() -> Option<PathBuf> {
    Some(dirs::state_dir().or_else(dirs::data_dir)?.join("beacon").join("usage"))
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl Usage {
    /// Reads the usage file. On the first run it starts from Vicinae's visit counts, when they exist.
    pub fn load() -> Usage {
        let Some(p) = path() else { return Usage::default() };
        match std::fs::read_to_string(&p) {
            Ok(text) => Usage::parse(&text),
            Err(_) => {
                let u = from_vicinae().unwrap_or_default();
                if !u.map.is_empty() {
                    u.save();
                }
                u
            }
        }
    }

    fn parse(text: &str) -> Usage {
        let map = text
            .lines()
            .filter_map(|l| {
                let mut f = l.split('\t');
                let count = f.next()?.parse().ok()?;
                let last = f.next()?.parse().ok()?;
                let id = f.next()?.to_string();
                Some((id, Use { count, last }))
            })
            .collect();
        Usage { map }
    }

    fn serialize(&self) -> String {
        let mut rows: Vec<_> = self.map.iter().collect();
        rows.sort_by(|a, b| a.0.cmp(b.0));
        rows.iter().map(|(id, u)| format!("{}\t{}\t{}\n", u.count, u.last, id)).collect()
    }

    pub fn record(&mut self, id: &str) {
        let u = self.map.entry(id.to_string()).or_insert(Use { count: 0, last: 0 });
        u.count += 1;
        u.last = now();
        self.save();
    }

    fn save(&self) {
        let Some(p) = path() else { return };
        let write = || -> std::io::Result<()> {
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(&p, self.serialize())
        };
        if let Err(e) = write() {
            eprintln!("beacon: cannot save usage to {}: {e}", p.display());
        }
    }

    /// Rank bonus from 0 to 20: more launches give more, and it halves every two weeks without use.
    pub fn boost(&self, id: &str, now: u64) -> f32 {
        let Some(u) = self.map.get(id) else { return 0.0 };
        let days = now.saturating_sub(u.last) as f32 / 86_400.0;
        let fade = 0.5f32.powf(days / 14.0).max(0.2);
        (6.0 * (1.0 + u.count as f32).ln()).min(20.0) * fade
    }

    /// Ids by boost, highest first.
    pub fn top(&self, n: usize, now: u64) -> Vec<String> {
        let mut ids: Vec<&String> = self.map.keys().collect();
        ids.sort_by(|a, b| self.boost(b, now).total_cmp(&self.boost(a, now)).then(a.cmp(b)));
        ids.into_iter().take(n).cloned().collect()
    }
}

/// Maps Vicinae's `metadata.json` visit counts onto Beacon ids. Apps keep their desktop id.
fn from_vicinae() -> Option<Usage> {
    let text = std::fs::read_to_string(dirs::data_dir()?.join("vicinae/metadata.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let mut map = HashMap::new();
    for (key, val) in v.get("visited")?.as_object()? {
        let id = if let Some(app) = key.strip_prefix("applications:") {
            format!("app:{app}")
        } else {
            match key.as_str() {
                "power:sleep" | "power:suspend" => "system:suspend".into(),
                "power:reboot" => "system:reboot".into(),
                "power:shutdown" | "power:power-off" => "system:shutdown".into(),
                "power:lock" => "system:lock".into(),
                k if k.ends_with("claude-ask:ask") => "claude:ask".into(),
                _ => continue,
            }
        };
        let count = val.get("visit_count").and_then(|c| c.as_u64()).unwrap_or(0) as u32;
        let last = val.get("last_visited_at").and_then(|c| c.as_u64()).unwrap_or(0);
        if count > 0 {
            map.insert(id, Use { count, last });
        }
    }
    Some(Usage { map })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_round_trips() {
        let u = Usage::parse("3\t1700000000\tapp:kitty\n1\t1700000100\tsystem:lock\nbroken line\n");
        assert_eq!(u.map.len(), 2);
        assert_eq!(Usage::parse(&u.serialize()).map, u.map);
    }

    #[test]
    fn boost_grows_with_count_and_fades_with_age() {
        let now = 2_000_000_000;
        let u = Usage::parse(&format!("10\t{now}\ta\n2\t{now}\tb\n10\t{}\tc\n", now - 60 * 86_400));
        assert!(u.boost("a", now) > u.boost("b", now));
        assert!(u.boost("a", now) > u.boost("c", now));
        assert_eq!(u.boost("missing", now), 0.0);
        assert_eq!(u.top(2, now), ["a", "b"]);
    }
}
