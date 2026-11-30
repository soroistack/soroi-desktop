//! GNOME: shortcuts as custom keybindings in gsettings. Setup's own entries sit under paths that
//! start with "soroi-", so a new run or a removal touches only those.

use std::process::Command;

use super::{Existing, Plan, autostart, keys, needs_shell};
use crate::catalog::Wire;

const SCHEMA: &str = "org.gnome.settings-daemon.plugins.media-keys";
const LIST: &str = "custom-keybindings";
const ENTRY: &str = "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding";
const BASE: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/";

fn gsettings(args: &[&str]) -> Result<String, String> {
    let out = Command::new("gsettings").args(args).output().map_err(|e| format!("cannot run gsettings: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(format!("gsettings {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim()))
    }
}

/// The 'quoted' strings in a GVariant text like "['<Super>e', 'Home']".
fn quoted(v: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur: Option<String> = None;
    let mut chars = v.chars();
    while let Some(c) = chars.next() {
        match (&mut cur, c) {
            (None, '\'') => cur = Some(String::new()),
            (Some(s), '\\') => s.extend(chars.next()),
            (Some(_), '\'') => out.extend(cur.take()),
            (Some(s), c) => s.push(c),
            (None, _) => {}
        }
    }
    out
}

fn gv_str(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
}

fn gv_list(items: &[String]) -> String {
    if items.is_empty() {
        return "@as []".into();
    }
    format!("[{}]", items.iter().map(|i| gv_str(i)).collect::<Vec<_>>().join(", "))
}

fn ours(path: &str) -> bool {
    path.starts_with(&format!("{BASE}soroi-"))
}

fn entry(path: &str) -> String {
    format!("{ENTRY}:{path}")
}

fn has_schema() -> bool {
    gsettings(&["list-schemas"]).is_ok_and(|s| s.lines().any(|l| l == SCHEMA))
}

/// GNOME's own shortcuts, the user's custom ones and the XDG autostart commands.
pub fn existing() -> Existing {
    let mut ex = autostart::existing();
    let builtin = [
        "org.gnome.desktop.wm.keybindings",
        "org.gnome.shell.keybindings",
        "org.gnome.mutter.keybindings",
        "org.gnome.mutter.wayland.keybindings",
        SCHEMA,
    ];
    // A schema that this GNOME version lacks gives an error. It has no keys to clash with.
    for all in builtin.iter().filter_map(|s| gsettings(&["list-recursively", s]).ok()) {
        for line in all.lines() {
            let Some(value) = line.splitn(3, ' ').nth(2) else { continue };
            for accel in quoted(value).into_iter().filter(|a| !a.is_empty() && !a.starts_with('/')) {
                ex.binds.push(keys::normalize_gnome(&accel));
            }
        }
    }
    let list = gsettings(&["get", SCHEMA, LIST]).map(|v| quoted(&v)).unwrap_or_default();
    for path in list.iter().filter(|p| !ours(p)) {
        if let Ok(b) = gsettings(&["get", &entry(path), "binding"]) {
            ex.binds.extend(quoted(&b).iter().map(|a| keys::normalize_gnome(a)));
        }
    }
    ex
}

/// GNOME runs the command without a shell.
fn command(cmd: &str) -> String {
    if needs_shell(cmd) { format!("sh -c '{}'", cmd.replace('\'', "'\\''")) } else { cmd.to_string() }
}

fn binds(plan: &Plan) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let mut count = std::collections::HashMap::new();
    for (app, item) in &plan.keep {
        if let Wire::Bind { keys, cmd, .. } = *item {
            let n = count.entry(app.name).or_insert(0);
            out.push((format!("{BASE}soroi-{}-{n}/", app.name), keys::gnome(keys), command(cmd)));
            *n += 1;
        }
    }
    out
}

pub fn render(plan: &Plan) -> String {
    binds(plan).iter().map(|(_, accel, cmd)| format!("{accel}  {cmd}\n")).collect()
}

/// Resets setup's old entries and keeps the user's own.
fn clear_ours() -> Result<Vec<String>, String> {
    let list = quoted(&gsettings(&["get", SCHEMA, LIST])?);
    for path in list.iter().filter(|p| ours(p)) {
        for key in ["name", "command", "binding"] {
            gsettings(&["reset", &entry(path), key])?;
        }
    }
    Ok(list.into_iter().filter(|p| !ours(p)).collect())
}

pub fn write(plan: &Plan) -> Result<Vec<String>, String> {
    let new = binds(plan);
    if !has_schema() {
        if new.is_empty() {
            return Ok(Vec::new());
        }
        return Err("GNOME keyboard settings are missing here (no gnome-settings-daemon schemas).".into());
    }
    let mut list = clear_ours()?;
    for (path, accel, cmd) in &new {
        let e = entry(path);
        gsettings(&["set", &e, "name", &gv_str(&format!("Soroi: {cmd}"))])?;
        gsettings(&["set", &e, "command", &gv_str(cmd)])?;
        gsettings(&["set", &e, "binding", &gv_str(accel)])?;
        list.push(path.clone());
    }
    gsettings(&["set", SCHEMA, LIST, &gv_list(&list)])?;
    Ok(new.iter().map(|(_, accel, cmd)| format!("shortcut {accel} runs {cmd}")).collect())
}

pub fn remove() -> Result<Vec<String>, String> {
    if !has_schema() {
        return Ok(Vec::new());
    }
    let before = quoted(&gsettings(&["get", SCHEMA, LIST])?);
    let kept = clear_ours()?;
    if kept.len() == before.len() {
        return Ok(Vec::new());
    }
    gsettings(&["set", SCHEMA, LIST, &gv_list(&kept)])?;
    let n = before.len() - kept.len();
    Ok(vec![format!("removed {n} Soroi {} from GNOME", if n == 1 { "shortcut" } else { "shortcuts" })])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_gvariant_strings() {
        assert_eq!(quoted("['<Super>e', 'Home']"), ["<Super>e", "Home"]);
        assert_eq!(quoted("@as []"), Vec::<String>::new());
        assert_eq!(quoted(r"'it\'s'"), ["it's"]);
        assert_eq!(gv_list(&["/a/".into()]), "['/a/']");
        assert_eq!(command("pidof latch || latch"), "sh -c 'pidof latch || latch'");
    }
}
