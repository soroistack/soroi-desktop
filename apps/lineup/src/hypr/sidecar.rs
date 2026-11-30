//! Saves the layout to its own Lua file that hyprland.lua requires.
//! The file keeps rules for screens that are unplugged now, so each desk gets its layout back.

use std::path::{Path, PathBuf};

use super::lua::{lua_str, output_id, spec};
use super::model::{Mode, Monitor};
use crate::layout::Setup;

pub const FILE: &str = "displays-lineup.lua";
/// The Vicinae arranger wrote this file before. Lineup takes over its `require` line.
pub const OLD_FILE: &str = "displays-vicinae.lua";
const COMMENT: &str = "-- lineup: managed display setup";
const OLD_COMMENT: &str = "-- vicinae: managed display setup (extension-owned)";
const CATCH_ALL: &str = "hl.monitor({ output = \"\", mode = \"preferred\", position = \"auto\", scale = \"auto\" })";

pub fn hypr_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("LINEUP_HYPR_DIR") {
        return PathBuf::from(d);
    }
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".config")).join("hypr")
}

fn require_line(file: &str) -> String {
    format!("require(\"{}\")", file.trim_end_matches(".lua"))
}

/// The file hyprland.lua loads now, if any.
pub fn active_file(dir: &Path) -> Option<&'static str> {
    let lua = std::fs::read_to_string(dir.join("hyprland.lua")).ok()?;
    let has = |f: &str| lua.lines().any(|l| l.trim() == require_line(f));
    [FILE, OLD_FILE].into_iter().find(|f| has(f))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub output: String,
    pub text: String,
    /// Line range in the source, end exclusive.
    pub lines: (usize, usize),
}

/// Top-level `hl.monitor({...})` calls that hold only literals. Calls inside functions or with
/// variables are left alone, since Lineup cannot know what they do.
pub fn rules(src: &str) -> Vec<Rule> {
    let lines: Vec<&str> = src.lines().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if !lines[i].starts_with("hl.monitor(") {
            i += 1;
            continue;
        }
        let start = i;
        let mut depth = 0i32;
        let mut opened = false;
        'block: while i < lines.len() {
            let mut in_str = false;
            let mut esc = false;
            let line = lines[i];
            i += 1;
            let bytes: Vec<char> = line.chars().collect();
            for (k, &c) in bytes.iter().enumerate() {
                if in_str {
                    if esc {
                        esc = false;
                    } else if c == '\\' {
                        esc = true;
                    } else if c == '"' {
                        in_str = false;
                    }
                    continue;
                }
                match c {
                    '"' => in_str = true,
                    '-' if bytes.get(k + 1) == Some(&'-') => break,
                    '{' => {
                        depth += 1;
                        opened = true;
                    }
                    '}' => {
                        depth -= 1;
                        if opened && depth == 0 {
                            break 'block;
                        }
                    }
                    _ => {}
                }
            }
        }
        let text = lines[start..i].join("\n");
        if let Some(output) = field(&text, "output")
            && literal_only(&text)
        {
            out.push(Rule { output, text, lines: (start, i) });
        }
    }
    out
}

/// A string field like `output = "DP-1"`, unescaped.
pub fn field(text: &str, key: &str) -> Option<String> {
    let at = text.find(&format!("{key} = \""))? + key.len() + 4;
    let mut out = String::new();
    let mut esc = false;
    for c in text[at..].chars() {
        match (esc, c) {
            (true, 'n') => {
                out.push('\n');
                esc = false;
            }
            (true, c) => {
                out.push(c);
                esc = false;
            }
            (false, '\\') => esc = true,
            (false, '"') => return Some(out),
            (false, c) => out.push(c),
        }
    }
    None
}

fn literal_only(text: &str) -> bool {
    let (Some(a), Some(b)) = (text.find('{'), text.rfind('}')) else { return false };
    let mut inner = String::new();
    let mut in_str = false;
    let mut esc = false;
    for c in text[a + 1..b].chars() {
        if in_str {
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
            }
            continue;
        }
        if c == '"' {
            in_str = true;
            inner.push_str("\"\"");
        } else {
            inner.push(c);
        }
    }
    // After `key =`, only numbers, strings, true, false and nil may follow.
    inner.split(',').all(|part| {
        let value = part.split_once('=').map_or(part, |(_, v)| v).trim();
        value.is_empty()
            || value == "\"\""
            || matches!(value, "true" | "false" | "nil")
            || value.parse::<f64>().is_ok()
    })
}

/// Port names (DP-1, HDMI-A-2, eDP-1) and `desc:` ids. Test outputs like "hidden-tests" are dropped.
fn real_output(o: &str) -> bool {
    if o.starts_with("desc:") {
        return o.len() > 5;
    }
    let mut parts = o.split('-');
    let head = parts.next().unwrap_or_default();
    let tail: Vec<&str> = parts.collect();
    !head.is_empty()
        && head.chars().all(|c| c.is_ascii_alphabetic())
        && tail.last().is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        && tail.len() <= 2
        && !o.to_ascii_uppercase().starts_with("HEADLESS")
}

pub fn matches(m: &Monitor, output: &str) -> bool {
    output == m.name || (!m.description.is_empty() && output == format!("desc:{}", m.description))
}

/// A saved rule for a screen that is not plugged in now.
#[derive(Clone, Debug, PartialEq)]
pub struct Remembered {
    pub output: String,
    pub file: &'static str,
    pub mode: Option<Mode>,
    pub position: Option<String>,
    pub disabled: bool,
}

impl Remembered {
    pub fn label(&self) -> String {
        self.output.strip_prefix("desc:").unwrap_or(&self.output).to_string()
    }
}

pub fn remembered(dir: &Path, live: &[Monitor]) -> Vec<Remembered> {
    let Some(file) = active_file(dir) else { return Vec::new() };
    let src = std::fs::read_to_string(dir.join(file)).unwrap_or_default();
    rules(&src)
        .into_iter()
        .filter(|r| real_output(&r.output) && !live.iter().any(|m| matches(m, &r.output)))
        .map(|r| Remembered {
            mode: field(&r.text, "mode").and_then(|m| Mode::parse(&m)),
            position: field(&r.text, "position"),
            disabled: r.text.contains("disabled = true"),
            output: r.output,
            file,
        })
        .collect()
}

/// Removes a saved rule. The screen is unplugged, so Hyprland needs no reload.
pub fn forget(dir: &Path, file: &str, output: &str) -> Result<(), String> {
    let path = dir.join(file);
    let src = std::fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let drop: Vec<(usize, usize)> = rules(&src).into_iter().filter(|r| r.output == output).map(|r| r.lines).collect();
    if drop.is_empty() {
        return Ok(());
    }
    let kept: Vec<&str> =
        src.lines().enumerate().filter(|(i, _)| !drop.iter().any(|(a, b)| i >= a && i < b)).map(|(_, l)| l).collect();
    let mut text = kept.join("\n");
    while text.contains("\n\n\n") {
        text = text.replace("\n\n\n", "\n\n");
    }
    std::fs::write(&path, text + "\n").map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// The Lua file for the live layout plus kept rules for absent screens.
pub fn render(live: &[Monitor], kept: &[Rule]) -> String {
    let mut lines = vec![
        "-- Managed by Lineup. Do not edit by hand: Lineup rewrites this file when you keep a layout.".to_string(),
        "-- Screens that are not plugged in keep their rules, so each desk gets its own layout back.".to_string(),
        String::new(),
    ];
    let mut on: Vec<&Monitor> = live.iter().filter(|m| !m.disabled).collect();
    on.sort_by_key(|m| (m.mirror_of.is_some(), m.x, m.y));
    for m in on.iter().copied().chain(live.iter().filter(|m| m.disabled)) {
        lines.push(spec(&output_id(m, live), &Setup::of(m), false));
        lines.push(String::new());
    }
    for r in kept {
        lines.push(r.text.clone());
        lines.push(String::new());
    }
    let internal = live.iter().find(|m| m.internal());
    let external_on = on.iter().any(|m| !m.internal());
    if let Some(i) = internal
        && external_on
    {
        let id = lua_str(&output_id(i, live));
        let mode = lua_str(&i.best_mode().key());
        lines.push("-- Laptop alone: turn the built-in panel on when no other screen is plugged in.".into());
        lines.push("local _lineup_external = false".into());
        lines.push("for _, m in ipairs(hl.get_monitors()) do".into());
        lines.push("  local n = m.name or \"\"".into());
        lines.push("  if not (n:match(\"^eDP\") or n:match(\"^LVDS\") or n:match(\"^DSI\")) then".into());
        lines.push("    _lineup_external = true".into());
        lines.push("    break".into());
        lines.push("  end".into());
        lines.push("end".into());
        lines.push("if not _lineup_external then".into());
        lines.push(format!("  hl.monitor({{ output = {id}, mode = {mode}, position = \"0x0\", scale = {}, disabled = false }})", fmt_scale(i.scale)));
        lines.push("end".into());
        lines.push(String::new());
    }
    lines.push(CATCH_ALL.into());
    lines.push(String::new());
    if let Some(i) = internal {
        let id = lua_str(&output_id(i, live));
        let mode = lua_str(&i.best_mode().key());
        lines.push("-- Lid closed: the built-in panel turns off. Lid open: it comes back.".into());
        lines.push("hl.bind(\"switch:on:Lid Switch\", function()".into());
        lines.push("  if #(hl.get_monitors()) <= 1 then".into());
        lines.push("    return".into());
        lines.push("  end".into());
        lines.push(format!("  hl.monitor({{ output = {id}, disabled = true }})"));
        lines.push("end, { locked = true })".into());
        lines.push(String::new());
        lines.push("hl.bind(\"switch:off:Lid Switch\", function()".into());
        lines.push(format!("  hl.monitor({{ output = {id}, mode = {mode}, position = \"auto\", scale = {}, disabled = false }})", fmt_scale(i.scale)));
        lines.push("end, { locked = true })".into());
        lines.push(String::new());
    }
    lines.join("\n")
}

fn fmt_scale(s: f64) -> String {
    if !s.is_finite() || s <= 0.0 {
        return "1".into();
    }
    let t = format!("{s:.6}");
    t.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// hyprland.lua with Lineup's require line. Replaces the Vicinae line in place, so load order stays.
pub fn with_require(lua: &str) -> Option<String> {
    let need = require_line(FILE);
    let old = require_line(OLD_FILE);
    if lua.lines().any(|l| l.trim() == need) {
        return None;
    }
    if lua.lines().any(|l| l.trim() == old) {
        let out: Vec<String> = lua
            .lines()
            .map(|l| match l.trim() {
                t if t == old => need.clone(),
                OLD_COMMENT => COMMENT.to_string(),
                _ => l.to_string(),
            })
            .collect();
        return Some(out.join("\n") + "\n");
    }
    Some(format!("{}\n\n{COMMENT}\n{need}\n", lua.trim_end()))
}

/// Rules for absent screens: from Lineup's own file, then the old Vicinae file, then hyprland.lua.
fn kept_rules(dir: &Path, live: &[Monitor], lua: &str) -> Vec<Rule> {
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::new();
    let sources = [
        std::fs::read_to_string(dir.join(FILE)).unwrap_or_default(),
        std::fs::read_to_string(dir.join(OLD_FILE)).unwrap_or_default(),
        lua.to_string(),
    ];
    for src in &sources {
        for r in rules(src) {
            if !real_output(&r.output) || seen.contains(&r.output) || live.iter().any(|m| matches(m, &r.output)) {
                continue;
            }
            seen.push(r.output.clone());
            out.push(r);
        }
    }
    out
}

#[derive(Debug)]
pub struct Saved {
    pub path: PathBuf,
    pub changed_config: bool,
}

/// Writes the live layout and reloads Hyprland to prove the file works. When the screens that are
/// on after the reload differ from before, both files go back and Hyprland reloads again.
pub fn persist(dir: &Path, live: &[Monitor], reload: &dyn Fn() -> Result<Vec<Monitor>, String>) -> Result<Saved, String> {
    let lua_path = dir.join("hyprland.lua");
    let lua = std::fs::read_to_string(&lua_path).map_err(|_| format!("{} not found", lua_path.display()))?;
    let path = dir.join(FILE);
    let before = std::fs::read_to_string(&path).ok();
    let text = render(live, &kept_rules(dir, live, &lua));
    std::fs::write(&path, &text).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    let next = with_require(&lua);
    if let Some(n) = &next {
        std::fs::write(&lua_path, n).map_err(|e| format!("cannot write {}: {e}", lua_path.display()))?;
    }
    let mut want: Vec<&str> = live.iter().filter(|m| !m.disabled).map(|m| m.name.as_str()).collect();
    want.sort();
    let check = reload().and_then(|after| {
        let mut got: Vec<&str> = after.iter().filter(|m| !m.disabled).map(|m| m.name.as_str()).collect();
        got.sort();
        if got == want { Ok(()) } else { Err(format!("after the reload these screens were on: {}", got.join(", "))) }
    });
    if let Err(e) = check {
        let _ = std::fs::write(&lua_path, &lua);
        match before {
            Some(b) => {
                let _ = std::fs::write(&path, b);
            }
            None => {
                let _ = std::fs::remove_file(&path);
            }
        }
        let _ = reload();
        return Err(format!("Hyprland did not take the saved file, so it was put back. {e}"));
    }
    Ok(Saved { path, changed_config: next.is_some() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hypr::model::parse_monitors;

    const OLD: &str = r#"-- Managed by vicinae hyprland-display-arranger. Do not edit by hand.

hl.monitor({ output = "desc:Dell Inc. DELL S2725DC 3R2L3K4", mode = "2560x1440@143.97", position = "0x0", scale = 1 })

hl.monitor({ output = "desc:Dell Inc. DELL P3424WE 4Q3F6T3", mode = "3440x1440@59.97", position = "0x0", scale = 1 })

hl.monitor({ output = "hidden-tests", disabled = true })

if not _x then
  hl.monitor({ output = "desc:LG Display 0x06CE", mode = "1920x1200@59.95", position = "0x0", scale = 1, disabled = false })
end

hl.monitor({ output = "", mode = "preferred", position = "auto", scale = "auto" })
"#;

    fn live() -> Vec<Monitor> {
        parse_monitors(
            r#"[{"name":"eDP-1","description":"LG Display 0x06CE","make":"LG Display","model":"0x06CE","width":1920,"height":1200,
              "refreshRate":59.95,"x":0,"y":0,"scale":1,"transform":0,"disabled":true,"availableModes":["1920x1200@59.95Hz"]},
             {"name":"DP-3","description":"Dell Inc. DELL S2725DC 3R2L3K4","make":"Dell Inc.","model":"DELL S2725DC","width":2560,
              "height":1440,"refreshRate":143.97,"x":0,"y":0,"scale":1,"transform":0,"disabled":false,
              "availableModes":["2560x1440@143.97Hz"]}]"#,
        )
        .unwrap()
    }

    #[test]
    fn reads_rules_and_skips_nested_and_test_outputs() {
        let rs = rules(OLD);
        let outputs: Vec<&str> = rs.iter().map(|r| r.output.as_str()).collect();
        assert_eq!(outputs, ["desc:Dell Inc. DELL S2725DC 3R2L3K4", "desc:Dell Inc. DELL P3424WE 4Q3F6T3", "hidden-tests", ""]);
        assert!(!real_output("hidden-tests") && !real_output("") && real_output("HDMI-A-1") && real_output("eDP-1"));
        assert!(!literal_only("hl.monitor({ output = name, mode = \"x\" })"));
    }

    #[test]
    fn swaps_the_vicinae_require_in_place() {
        let lua = format!("a()\n{OLD_COMMENT}\nrequire(\"displays-vicinae\")\nb()\n");
        let out = with_require(&lua).unwrap();
        assert_eq!(out, format!("a()\n{COMMENT}\nrequire(\"displays-lineup\")\nb()\n"));
        assert_eq!(with_require(&out), None);
        assert!(with_require("x()\n").unwrap().ends_with("require(\"displays-lineup\")\n"));
    }

    #[test]
    fn persists_and_rolls_back() {
        let dir = std::env::temp_dir().join(format!("lineup-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("hyprland.lua"), "x()\nrequire(\"displays-vicinae\")\n").unwrap();
        std::fs::write(dir.join(OLD_FILE), OLD).unwrap();
        let ms = live();

        let saved = persist(&dir, &ms, &|| Ok(live())).unwrap();
        assert!(saved.changed_config);
        let text = std::fs::read_to_string(dir.join(FILE)).unwrap();
        assert!(text.contains("output = \"desc:Dell Inc. DELL S2725DC 3R2L3K4\", mode = \"2560x1440@143.97\", position = \"0x0\""));
        assert!(text.contains("DELL P3424WE"), "keeps the absent screen");
        assert!(!text.contains("hidden-tests"));
        assert!(text.contains("output = \"desc:LG Display 0x06CE\", disabled = true"));
        assert_eq!(active_file(&dir), Some(FILE));
        let rem = remembered(&dir, &ms);
        assert_eq!(rem.len(), 1);
        assert_eq!(rem[0].label(), "Dell Inc. DELL P3424WE 4Q3F6T3");
        forget(&dir, FILE, &rem[0].output).unwrap();
        assert!(remembered(&dir, &ms).is_empty());

        // A reload that loses a screen puts both files back.
        std::fs::write(dir.join("hyprland.lua"), "y()\n").unwrap();
        let err = persist(&dir, &ms, &|| Ok(Vec::new())).unwrap_err();
        assert!(err.contains("put back"));
        assert_eq!(std::fs::read_to_string(dir.join("hyprland.lua")).unwrap(), "y()\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
