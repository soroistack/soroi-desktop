//! macOS: one LaunchAgent per background app in ~/Library/LaunchAgents. launchd starts it now and
//! at every login. macOS takes no shortcuts or window rules from files, so setup names them instead.

use super::{Existing, Plan, tilde};
use crate::catalog::{APPS, Wire};
use crate::packages;

/// `dev.soroi.<program>`, the label that Backdrop uses for its own agent too.
pub fn label(cmd: &str) -> String {
    format!("dev.soroi.{}", cmd.split_whitespace().next().unwrap_or(cmd))
}

/// launchd starts programs with a short PATH, so the program gets its full path.
fn args(cmd: &str) -> Vec<String> {
    let mut words: Vec<String> = cmd.split_whitespace().map(String::from).collect();
    if let Some(full) = words.first().and_then(|w| packages::which(w)) {
        words[0] = full.to_string_lossy().into_owned();
    }
    words
}

fn starts(p: &Plan) -> Vec<&'static str> {
    p.keep.iter().filter_map(|(_, w)| if let Wire::Start { cmd, .. } = *w { Some(cmd) } else { None }).collect()
}

fn all_starts() -> impl Iterator<Item = &'static str> {
    APPS.iter().flat_map(|a| a.wire).filter_map(|w| if let Wire::Start { cmd, .. } = *w { Some(cmd) } else { None })
}

pub fn existing() -> Existing {
    let starts = all_starts().filter(|c| soroi_desktop_mac::has_launch_agent(&label(c))).map(String::from).collect();
    Existing { starts, ..Existing::default() }
}

pub fn preview(p: &Plan) -> Vec<(String, String)> {
    starts(p)
        .into_iter()
        .map(|cmd| {
            let l = label(cmd);
            let path = soroi_desktop_mac::launch_agent_path(&l).map_or(l.clone(), |p| tilde(&p));
            let a = args(cmd);
            let refs: Vec<&str> = a.iter().map(String::as_str).collect();
            (path, soroi_desktop_mac::launch_agent_plist(&l, &refs))
        })
        .collect()
}

pub fn write(p: &Plan) -> Result<Vec<String>, String> {
    let mut done = Vec::new();
    for cmd in starts(p) {
        let a = args(cmd);
        let refs: Vec<&str> = a.iter().map(String::as_str).collect();
        soroi_desktop_mac::install_launch_agent(&label(cmd), &refs).map_err(|e| format!("{cmd}: {e}"))?;
        done.push(format!("LaunchAgent {} starts {cmd}", label(cmd)));
    }
    Ok(done)
}

pub fn remove() -> Result<Vec<String>, String> {
    let mut done = Vec::new();
    for cmd in all_starts() {
        let l = label(cmd);
        if soroi_desktop_mac::has_launch_agent(&l) {
            soroi_desktop_mac::remove_launch_agent(&l)?;
            done.push(format!("removed LaunchAgent {l}"));
        }
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_by_program() {
        assert_eq!(label("tidings daemon"), "dev.soroi.tidings");
        assert_eq!(label("backdrop --daemon"), "dev.soroi.backdrop");
        assert_eq!(args("nosuchprogram-xyz --flag"), vec!["nosuchprogram-xyz", "--flag"]);
    }
}
