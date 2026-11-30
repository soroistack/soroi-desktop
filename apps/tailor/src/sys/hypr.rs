//! Hyprland: input settings, the cursor and session variables. Changes apply live through hyprctl
//! and are saved to tailor.lua, which hyprland.lua requires at its end so its values win.

use std::path::{Path, PathBuf};

use super::shortcuts::{self, Shortcut};
use super::{ini, run};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    Lua,
    Hyprlang,
    Missing,
}

pub fn provider() -> Provider {
    let Ok(out) = run("hyprctl", &["status", "-j"]) else { return Provider::Missing };
    let v: serde_json::Value = serde_json::from_str(&out).unwrap_or_default();
    match v.get("configProvider").and_then(|p| p.as_str()) {
        Some("lua") => Provider::Lua,
        _ => Provider::Hyprlang,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Input {
    pub kb_layout: String,
    pub kb_variant: String,
    pub kb_options: String,
    pub repeat_rate: i64,
    pub repeat_delay: i64,
    /// Pointer speed, -1 to 1.
    pub sensitivity: f64,
    /// "" (adaptive) or "flat".
    pub accel_profile: String,
    pub natural_scroll: bool,
    pub tp_natural_scroll: bool,
    pub tap_to_click: bool,
    pub disable_while_typing: bool,
    pub tp_scroll_factor: f64,
}

impl Default for Input {
    fn default() -> Input {
        Input {
            kb_layout: "us".into(),
            kb_variant: String::new(),
            kb_options: String::new(),
            repeat_rate: 25,
            repeat_delay: 600,
            sensitivity: 0.0,
            accel_profile: String::new(),
            natural_scroll: false,
            tp_natural_scroll: false,
            tap_to_click: true,
            disable_while_typing: true,
            tp_scroll_factor: 1.0,
        }
    }
}

fn option(name: &str) -> Option<serde_json::Value> {
    let out = run("hyprctl", &["getoption", name, "-j"]).ok()?;
    serde_json::from_str(&out).ok()
}

fn opt_str(name: &str) -> Option<String> {
    let s = option(name)?.get("str")?.as_str()?.to_string();
    Some(if s == "[[EMPTY]]" { String::new() } else { s })
}

fn opt_num(name: &str) -> Option<f64> {
    let v = option(name)?;
    v.get("float").or_else(|| v.get("int")).and_then(|n| n.as_f64())
}

fn opt_bool(name: &str) -> Option<bool> {
    let v = option(name)?;
    v.get("bool").and_then(|b| b.as_bool()).or_else(|| v.get("int").and_then(|n| n.as_i64()).map(|n| n != 0))
}

pub fn input() -> Input {
    let d = Input::default();
    Input {
        kb_layout: opt_str("input:kb_layout").filter(|s| !s.is_empty()).unwrap_or(d.kb_layout),
        kb_variant: opt_str("input:kb_variant").unwrap_or(d.kb_variant),
        kb_options: opt_str("input:kb_options").unwrap_or(d.kb_options),
        repeat_rate: opt_num("input:repeat_rate").map_or(d.repeat_rate, |n| n as i64),
        repeat_delay: opt_num("input:repeat_delay").map_or(d.repeat_delay, |n| n as i64),
        sensitivity: opt_num("input:sensitivity").unwrap_or(d.sensitivity),
        accel_profile: opt_str("input:accel_profile").unwrap_or(d.accel_profile),
        natural_scroll: opt_bool("input:natural_scroll").unwrap_or(d.natural_scroll),
        tp_natural_scroll: opt_bool("input:touchpad:natural_scroll").unwrap_or(d.tp_natural_scroll),
        tap_to_click: opt_bool("input:touchpad:tap-to-click").unwrap_or(d.tap_to_click),
        disable_while_typing: opt_bool("input:touchpad:disable_while_typing").unwrap_or(d.disable_while_typing),
        tp_scroll_factor: opt_num("input:touchpad:scroll_factor").unwrap_or(d.tp_scroll_factor),
    }
}

/// Pointer devices Hyprland sees. Touchpads have "touchpad" in their name.
pub fn has_touchpad() -> bool {
    let Ok(out) = run("hyprctl", &["devices", "-j"]) else { return false };
    let v: serde_json::Value = serde_json::from_str(&out).unwrap_or_default();
    v.get("mice")
        .and_then(|m| m.as_array())
        .is_some_and(|m| m.iter().any(|d| d.get("name").and_then(|n| n.as_str()).is_some_and(|n| n.contains("touchpad"))))
}

pub fn lua_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn num(v: f64) -> String {
    let s = format!("{v:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// Hyprland takes "adaptive" or "flat", not the empty default it reports.
fn accel(i: &Input) -> &str {
    if i.accel_profile.is_empty() { "adaptive" } else { &i.accel_profile }
}

/// The `input = {...}` table, indented by `pad`.
fn input_table(i: &Input, pad: &str) -> String {
    let lines = [
        format!("kb_layout = {},", lua_str(&i.kb_layout)),
        format!("kb_variant = {},", lua_str(&i.kb_variant)),
        format!("kb_options = {},", lua_str(&i.kb_options)),
        format!("repeat_rate = {},", i.repeat_rate),
        format!("repeat_delay = {},", i.repeat_delay),
        format!("sensitivity = {},", num(i.sensitivity)),
        format!("accel_profile = {},", lua_str(accel(i))),
        format!("natural_scroll = {},", i.natural_scroll),
        "touchpad = {".into(),
        format!("  natural_scroll = {},", i.tp_natural_scroll),
        format!("  tap_to_click = {},", i.tap_to_click),
        format!("  disable_while_typing = {},", i.disable_while_typing),
        format!("  scroll_factor = {},", num(i.tp_scroll_factor)),
        "},".into(),
    ];
    let body: String = lines.iter().map(|l| format!("{pad}  {l}\n")).collect();
    format!("{pad}input = {{\n{body}{pad}}},\n")
}

/// Everything Tailor saves for Hyprland.
#[derive(Clone, Debug, PartialEq)]
pub struct Sidecar {
    pub input: Input,
    pub cursor: String,
    pub cursor_size: u32,
    /// The Hyprland-only cursor theme. Empty when the XCursor theme is used.
    pub hyprcursor: String,
    pub qt_style: String,
    pub night_light: bool,
    pub shortcuts: Vec<Shortcut>,
}

pub const FILE: &str = "tailor.lua";
const COMMENT: &str = "-- tailor: settings from Tailor (fonts, cursor, keyboard, shortcuts, touchpad, night light)";
const REQUIRE: &str = "require(\"tailor\")";
/// Startup lines that would put the old cursor back after each login.
const TAKEN_OVER: [&str; 2] =
    ["gsettings set org.gnome.desktop.interface cursor-theme", "gsettings set org.gnome.desktop.interface cursor-size"];
const TAKEN_MARK: &str = "-- tailor: Tailor sets this now: ";

pub fn render(s: &Sidecar) -> String {
    let mut out = String::from("-- Written by Tailor. Change these in Tailor: it rewrites this file.\n\n");
    let hc = if s.hyprcursor.is_empty() { &s.cursor } else { &s.hyprcursor };
    for (k, v) in [
        ("XCURSOR_THEME", lua_str(&s.cursor)),
        ("XCURSOR_SIZE", s.cursor_size.to_string()),
        ("HYPRCURSOR_THEME", lua_str(hc)),
        ("HYPRCURSOR_SIZE", s.cursor_size.to_string()),
        ("QT_QPA_PLATFORMTHEME", lua_str("qt6ct")),
        ("QT_STYLE_OVERRIDE", lua_str(&s.qt_style)),
    ] {
        out.push_str(&format!("hl.env(\"{k}\", {v})\n"));
    }
    out.push_str("\nhl.config({\n");
    out.push_str(&input_table(&s.input, "  "));
    out.push_str("})\n");
    if s.night_light {
        out.push_str("\nhl.on(\"hyprland.start\", function()\n  hl.exec_cmd(\"hyprsunset\")\nend)\n");
    }
    if !s.shortcuts.is_empty() {
        out.push_str("\n-- Shortcuts\n");
        out.push_str(&shortcuts::render(&s.shortcuts));
    }
    out
}

/// hyprland.lua with Tailor's require at the end and the old cursor startup lines turned off.
/// None when nothing needs to change.
pub fn wire(lua: &str) -> Option<String> {
    let mut changed = false;
    let mut lines: Vec<String> = lua
        .lines()
        .map(|l| {
            let t = l.trim_start();
            if !t.starts_with("--") && TAKEN_OVER.iter().any(|k| t.contains(k)) {
                changed = true;
                format!("{}{TAKEN_MARK}{t}", &l[..l.len() - t.len()])
            } else {
                l.to_string()
            }
        })
        .collect();
    if !lines.iter().any(|l| l.trim() == REQUIRE) {
        if lines.last().is_some_and(|l| !l.trim().is_empty()) {
            lines.push(String::new());
        }
        lines.push(COMMENT.into());
        lines.push(REQUIRE.into());
        changed = true;
    }
    changed.then(|| lines.join("\n") + "\n")
}

pub fn hypr_dir(config: &Path) -> PathBuf {
    config.join("hypr")
}

/// Writes tailor.lua and wires it into hyprland.lua. Keeps one backup of hyprland.lua from before Tailor.
pub fn save(config: &Path, s: &Sidecar) -> Result<(), String> {
    let dir = hypr_dir(config);
    let main = dir.join("hyprland.lua");
    let Ok(lua) = std::fs::read_to_string(&main) else {
        return Err("No hyprland.lua, so Tailor cannot save Hyprland settings".into());
    };
    ini::write(&dir.join(FILE), &render(s))?;
    if let Some(next) = wire(&lua) {
        let backup = dir.join("hyprland.lua.before-tailor");
        if !backup.exists() {
            std::fs::write(&backup, &lua).map_err(|e| format!("{}: {e}", backup.display()))?;
        }
        ini::write(&main, &next)?;
    }
    Ok(())
}

/// Applies input settings to the running Hyprland.
pub fn apply_input(p: Provider, i: &Input) -> Result<(), String> {
    match p {
        Provider::Lua => {
            let code = format!("hl.config({{\n{}}})", input_table(i, "  "));
            let out = run("hyprctl", &["eval", &code])?;
            if out.is_empty() || out == "ok" { Ok(()) } else { Err(out) }
        }
        Provider::Hyprlang => {
            let tap = if i.tap_to_click { "1" } else { "0" };
            let pairs = [
                ("input:kb_layout", i.kb_layout.clone()),
                ("input:kb_variant", i.kb_variant.clone()),
                ("input:kb_options", i.kb_options.clone()),
                ("input:repeat_rate", i.repeat_rate.to_string()),
                ("input:repeat_delay", i.repeat_delay.to_string()),
                ("input:sensitivity", num(i.sensitivity)),
                ("input:accel_profile", accel(i).to_string()),
                ("input:natural_scroll", (i.natural_scroll as u8).to_string()),
                ("input:touchpad:natural_scroll", (i.tp_natural_scroll as u8).to_string()),
                ("input:touchpad:tap-to-click", tap.into()),
                ("input:touchpad:disable_while_typing", (i.disable_while_typing as u8).to_string()),
                ("input:touchpad:scroll_factor", num(i.tp_scroll_factor)),
            ];
            for (k, v) in pairs {
                run("hyprctl", &["keyword", k, &v])?;
            }
            Ok(())
        }
        Provider::Missing => Err("Hyprland is not running".into()),
    }
}

pub fn set_cursor(theme: &str, size: u32) -> Result<(), String> {
    run("hyprctl", &["setcursor", theme, &size.to_string()]).map(|_| ())
}

/// Starts a program as a child of Hyprland, so it outlives Tailor.
pub fn spawn(p: Provider, cmd: &str) -> Result<(), String> {
    match p {
        Provider::Lua => run("hyprctl", &["dispatch", &format!("hl.dsp.exec_cmd({})", lua_str(cmd))]).map(|_| ()),
        _ => run("hyprctl", &["dispatch", "exec", cmd]).map(|_| ()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sidecar() -> Sidecar {
        Sidecar {
            input: Input { kb_layout: "ee,us".into(), kb_variant: ",intl".into(), sensitivity: -0.25, ..Input::default() },
            cursor: "Bibata".into(),
            cursor_size: 24,
            hyprcursor: String::new(),
            qt_style: "kvantum".into(),
            night_light: true,
            shortcuts: Vec::new(),
        }
    }

    #[test]
    fn renders_env_input_and_autostart() {
        let lua = render(&sidecar());
        assert!(lua.contains("hl.env(\"HYPRCURSOR_THEME\", \"Bibata\")\n"));
        assert!(lua.contains("    kb_variant = \",intl\",\n"));
        assert!(lua.contains("    accel_profile = \"adaptive\",\n"));
        assert!(lua.contains("    sensitivity = -0.25,\n"));
        assert!(lua.contains("      tap_to_click = true,\n"));
        assert!(lua.contains("hl.exec_cmd(\"hyprsunset\")"));
        assert_eq!(num(1.0), "1");
        assert_eq!(lua_str("a\"b"), "\"a\\\"b\"");
    }

    #[test]
    fn wires_hyprland_lua_once() {
        let lua = "hl.on(\"hyprland.start\", function()\n  hl.exec_cmd(\"gsettings set org.gnome.desktop.interface cursor-theme X\")\nend)\n";
        let out = wire(lua).unwrap();
        assert!(out.contains("  -- tailor: Tailor sets this now: hl.exec_cmd(\"gsettings set"));
        assert!(out.ends_with("\n-- tailor: settings from Tailor (fonts, cursor, keyboard, shortcuts, touchpad, night light)\nrequire(\"tailor\")\n"));
        assert_eq!(wire(&out), None);
    }

    #[test]
    fn saves_and_keeps_a_backup() {
        let dir = std::env::temp_dir().join(format!("tailor-hypr-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("hypr")).unwrap();
        std::fs::write(dir.join("hypr/hyprland.lua"), "x()\n").unwrap();
        save(&dir, &sidecar()).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("hypr/hyprland.lua.before-tailor")).unwrap(), "x()\n");
        assert!(std::fs::read_to_string(dir.join("hypr/hyprland.lua")).unwrap().ends_with("require(\"tailor\")\n"));
        assert!(std::fs::read_to_string(dir.join("hypr/tailor.lua")).unwrap().contains("XCURSOR_SIZE\", 24)"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
