//! When each host was last connected to: ~/.local/state/gangway/history, one `key<TAB>unix time` line each.

use std::collections::HashMap;
use std::path::PathBuf;

fn path() -> Option<PathBuf> {
    Some(dirs::state_dir().or_else(dirs::data_local_dir)?.join("gangway").join("history"))
}

pub fn load() -> HashMap<String, i64> {
    let text = path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    parse(&text)
}

fn parse(text: &str) -> HashMap<String, i64> {
    text.lines()
        .filter_map(|l| {
            let (k, t) = l.rsplit_once('\t')?;
            Some((k.to_string(), t.trim().parse().ok()?))
        })
        .collect()
}

pub fn save(h: &HashMap<String, i64>) {
    let Some(p) = path() else { return };
    let mut rows: Vec<_> = h.iter().collect();
    rows.sort_by(|a, b| b.1.cmp(a.1));
    let text: String = rows.iter().map(|(k, t)| format!("{k}\t{t}\n")).collect();
    let write = || -> std::io::Result<()> {
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&p, text)
    };
    if let Err(e) = write() {
        eprintln!("gangway: cannot save history to {}: {e}", p.display());
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn lines() {
        let h = super::parse("cfg:web\t100\nbroken\nts:pi\tx\n");
        assert_eq!(h.len(), 1);
        assert_eq!(h["cfg:web"], 100);
    }
}
