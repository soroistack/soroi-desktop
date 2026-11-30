//! Reads monitors and windows from hyprctl, and starts processes with inline window rules.

use std::process::Command;

use serde_json::Value;

#[derive(Clone, Debug)]
pub struct Monitor {
    pub name: String,
    /// Top left corner in the global layout, in logical pixels.
    pub x: i32,
    pub y: i32,
    /// Size in logical pixels.
    pub w: f32,
    pub h: f32,
    pub scale: f32,
    pub workspace: i64,
    pub id: i64,
}

/// A window rectangle in logical pixels, relative to its monitor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

fn json(args: &[&str]) -> Option<Value> {
    let out = Command::new("hyprctl").args(args).arg("-j").output().ok()?;
    out.status
        .success()
        .then(|| serde_json::from_slice(&out.stdout).ok())
        .flatten()
}

pub fn running() -> bool {
    std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some()
}

pub fn focused_monitor() -> Option<Monitor> {
    let all = json(&["monitors"])?;
    let list = all.as_array()?;
    let m = list
        .iter()
        .find(|m| m["focused"].as_bool() == Some(true))
        .or_else(|| list.first())?;
    monitor(m)
}

pub fn monitor_named(name: &str) -> Option<Monitor> {
    json(&["monitors"])?
        .as_array()?
        .iter()
        .find(|m| m["name"].as_str() == Some(name))
        .and_then(monitor)
}

fn monitor(m: &Value) -> Option<Monitor> {
    let scale = m["scale"].as_f64().unwrap_or(1.0) as f32;
    let (mut pw, mut ph) = (m["width"].as_f64()? as f32, m["height"].as_f64()? as f32);
    // Transforms 1, 3, 5 and 7 turn the monitor by 90 degrees.
    if m["transform"].as_i64().unwrap_or(0) % 2 == 1 {
        std::mem::swap(&mut pw, &mut ph);
    }
    Some(Monitor {
        name: m["name"].as_str()?.to_string(),
        x: m["x"].as_i64()? as i32,
        y: m["y"].as_i64()? as i32,
        w: pw / scale,
        h: ph / scale,
        scale,
        workspace: m["activeWorkspace"]["id"].as_i64().unwrap_or(0),
        id: m["id"].as_i64().unwrap_or(-1),
    })
}

/// Visible windows on the monitor's active workspace. Floating windows come first, then the most recently focused.
pub fn windows(mon: &Monitor) -> Vec<WindowRect> {
    let Some(all) = json(&["clients"]) else {
        return Vec::new();
    };
    let mut list: Vec<(bool, i64, WindowRect)> = all
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| {
            c["monitor"].as_i64() == Some(mon.id)
                && c["workspace"]["id"].as_i64() == Some(mon.workspace)
        })
        .filter(|c| c["mapped"].as_bool() != Some(false) && c["hidden"].as_bool() != Some(true))
        .filter_map(|c| {
            let at = c["at"].as_array()?;
            let size = c["size"].as_array()?;
            let r = WindowRect {
                x: at.first()?.as_f64()? as f32 - mon.x as f32,
                y: at.get(1)?.as_f64()? as f32 - mon.y as f32,
                w: size.first()?.as_f64()? as f32,
                h: size.get(1)?.as_f64()? as f32,
            };
            let floating = c["floating"].as_bool().unwrap_or(false);
            Some((
                floating,
                c["focusHistoryID"].as_i64().unwrap_or(i64::MAX),
                r,
            ))
        })
        .collect();
    list.sort_by_key(|(floating, focus, _)| (!floating, *focus));
    list.into_iter().map(|(_, _, r)| r).collect()
}

/// True when a window class or a layer namespace on screen starts with one of `names`.
pub fn any_visible(names: &[&str]) -> bool {
    let mut found = Vec::new();
    if let Some(clients) = json(&["clients"]) {
        found.extend(
            clients
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|c| c["class"].as_str().map(str::to_lowercase)),
        );
    }
    if let Some(layers) = json(&["layers"]) {
        namespaces(&layers, &mut found);
    }
    found.iter().any(|f| names.iter().any(|n| f.starts_with(n)))
}

/// Layer namespaces sit a few levels deep: monitor, then level, then a list of layers.
fn namespaces(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(map) => {
            if let Some(ns) = map.get("namespace").and_then(Value::as_str) {
                out.push(ns.to_lowercase());
            }
            map.values().for_each(|x| namespaces(x, out));
        }
        Value::Array(list) => list.iter().for_each(|x| namespaces(x, out)),
        _ => {}
    }
}

/// Quotes one word for `sh`.
pub fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// Starts `argv` through Hyprland with inline window rules, such as `float = true`.
/// The rules apply to the first window of that process only.
pub fn exec_with_rules(argv: &[String], rules: &str) -> Result<(), String> {
    let cmd = format!(
        "exec {}",
        argv.iter()
            .map(|a| sh_quote(a))
            .collect::<Vec<_>>()
            .join(" ")
    );
    if cmd.contains("]==]") {
        return Err("command contains ]==]".into());
    }
    let call = format!("hl.dsp.exec_cmd([==[{cmd}]==], {{ {rules} }})");
    let out = Command::new("hyprctl")
        .args(["dispatch", &call])
        .output()
        .map_err(|e| format!("hyprctl: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if out.status.success() && text == "ok" {
        Ok(())
    } else {
        Err(format!("hyprctl dispatch: {text}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_single_quotes() {
        assert_eq!(sh_quote("it's"), r"'it'\''s'");
        assert_eq!(sh_quote("/a b/c"), "'/a b/c'");
    }
}
