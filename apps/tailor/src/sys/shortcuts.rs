//! Keys that open apps. Tailor keeps its own in tailor.lua and reads the rest of the Hyprland config
//! to know which keys are taken. Hyprland only lists the keys of a Lua bind, not what it runs.

use std::path::Path;

use soroi_desktop_keys as keys;

use super::apps::App;
use super::{exec, hypr, run};

/// A key Tailor owns.
#[derive(Clone, Debug, PartialEq)]
pub struct Shortcut {
    /// In Hyprland's form, like "SUPER + SHIFT + E".
    pub keys: String,
    pub command: String,
    /// The app's desktop file id.
    pub app: String,
    /// True when the user chose to take this key over from another bind.
    pub replaces: bool,
}

impl Shortcut {
    pub fn norm(&self) -> String {
        keys::normalize(&self.keys)
    }
}

/// A key another part of the Hyprland config binds.
#[derive(Clone, Debug, PartialEq)]
pub struct Bind {
    /// In the `keys::normalize` form.
    pub keys: String,
    /// What it runs, or the Lua action. Empty when the config does not show it.
    pub action: String,
    pub runs_command: bool,
}

/// Marks Tailor's binds in `hyprctl binds`, before the app's id.
const MARK: &str = "Tailor: ";
const TAG: &str = ", { description = \"Tailor: ";

pub fn render(list: &[Shortcut]) -> String {
    let mut out = String::new();
    for s in list {
        let k = hypr::lua_str(&s.keys);
        if s.replaces {
            out.push_str(&format!("hl.unbind({k})\n"));
        }
        let app: String = s.app.chars().filter(|c| !c.is_control() && !matches!(c, '"' | '\\')).collect();
        out.push_str(&format!("hl.bind({k}, hl.dsp.exec_cmd({})", hypr::lua_str(&s.command)));
        out.push_str(&format!("{TAG}{app}\" }})\n"));
    }
    out
}

/// The shortcuts in a tailor.lua.
pub fn parse(lua: &str) -> Vec<Shortcut> {
    let mut out = Vec::new();
    let mut unbound = "";
    for line in lua.lines() {
        if let Some(k) = line.strip_prefix("hl.unbind(") {
            unbound = k.trim_end_matches(')');
            continue;
        }
        if let Some((code, app)) = line.rsplit_once(TAG)
            && let Some(app) = app.strip_suffix("\" })")
            && let Some(b) = keys::lua_binds(&format!("{code})")).pop()
            && let Some(command) = b.command
        {
            let raw = code.trim_start_matches("hl.bind(");
            let written = raw.split('"').nth(1).unwrap_or(&b.keys);
            let replaces = !unbound.is_empty() && raw.starts_with(unbound);
            out.push(Shortcut { keys: keys::hyprland(written), command, app: app.into(), replaces });
        }
        unbound = "";
    }
    out
}

pub fn read(config: &Path) -> Vec<Shortcut> {
    parse(&std::fs::read_to_string(hypr::hypr_dir(config).join(hypr::FILE)).unwrap_or_default())
}

/// Binds outside tailor.lua. With the keys Hyprland has bound now, files it does not load are left out
/// and binds the parser cannot read are added without their action.
pub fn others(config: &Path, live: Option<&[String]>, own: &[Shortcut]) -> Vec<Bind> {
    let mut files: Vec<_> = std::fs::read_dir(hypr::hypr_dir(config))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "lua") && p.file_name().is_some_and(|n| n != hypr::FILE))
        .collect();
    files.sort();
    let text: String = files.iter().filter_map(|f| std::fs::read_to_string(f).ok()).map(|t| t + "\n").collect();
    merge(keys::lua_binds(&text), live, own)
}

fn merge(parsed: Vec<keys::LuaBind>, live: Option<&[String]>, own: &[Shortcut]) -> Vec<Bind> {
    let own: Vec<String> = own.iter().map(Shortcut::norm).collect();
    let mut out: Vec<Bind> = parsed
        .into_iter()
        .filter(|b| !b.keys.contains("mouse") && !b.keys.contains("switch:"))
        .filter(|b| live.is_none_or(|l| l.contains(&b.keys)))
        .map(|b| Bind { keys: b.keys, runs_command: b.command.is_some(), action: b.command.unwrap_or(b.action) })
        .collect();
    for k in live.unwrap_or_default() {
        if !own.contains(k) && !out.iter().any(|b| b.keys == *k) {
            out.push(Bind { keys: k.clone(), action: String::new(), runs_command: false });
        }
    }
    out
}

/// The keys Hyprland has bound, normalized. Submap, mouse and switch binds are left out.
pub fn live_keys() -> Option<Vec<String>> {
    Some(parse_live(&run("hyprctl", &["binds", "-j"]).ok()?, ""))
}

/// Keys of the binds whose description starts with `mark`.
fn parse_live(json: &str, mark: &str) -> Vec<String> {
    let v: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let mods = [(64, "SUPER"), (4, "CTRL"), (8, "ALT"), (1, "SHIFT")];
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| {
            let key = b.get("key")?.as_str().filter(|k| !k.is_empty() && !k.starts_with("mouse") && !k.starts_with("switch"))?;
            if b.get("submap")?.as_str() != Some("") || !b.get("description")?.as_str()?.starts_with(mark) {
                return None;
            }
            let mask = b.get("modmask")?.as_u64()?;
            let names: Vec<&str> = mods.iter().filter(|(bit, _)| mask & bit != 0).map(|(_, n)| *n).chain([key]).collect();
            Some(keys::normalize(&names.join("+")))
        })
        .collect()
}

/// Makes Hyprland load tailor.lua again and checks that it took every key.
pub fn apply(list: &[Shortcut]) -> Result<(), String> {
    run("hyprctl", &["reload", "config-only"])?;
    let live = parse_live(&run("hyprctl", &["binds", "-j"])?, MARK);
    match list.iter().find(|s| !live.contains(&s.norm())) {
        Some(s) => Err(format!("Hyprland did not load {}. See hyprctl configerrors", s.keys)),
        None => Ok(()),
    }
}

/// The installed app a command starts.
pub fn app_of<'a>(apps: &'a [App], command: &str) -> Option<&'a App> {
    let prog = exec::program(command);
    apps.iter().find(|a| a.command == command).or_else(|| apps.iter().find(|a| !prog.is_empty() && exec::program(&a.command) == prog))
}

/// True for keys that type or edit text, which need Super, Ctrl or Alt.
pub fn types(key: &str) -> bool {
    let function = key.strip_prefix('F').is_some_and(|n| n.parse::<u8>().is_ok());
    !(function || key.starts_with("XF86") || matches!(key, "Print" | "Pause" | "Scroll_Lock" | "Menu"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shortcut(keys: &str, replaces: bool) -> Shortcut {
        Shortcut { keys: keys.into(), command: "sh -c 'echo \"a\" \\ b'".into(), app: "a.b.desktop".into(), replaces }
    }

    #[test]
    fn round_trips_through_lua() {
        let list = vec![shortcut("SUPER + E", true), shortcut("SUPER + SHIFT + Return", false), shortcut("F9", false)];
        let lua = render(&list);
        assert!(lua.starts_with("hl.unbind(\"SUPER + E\")\nhl.bind(\"SUPER + E\", hl.dsp.exec_cmd(\"sh -c"));
        assert_eq!(lua.matches("hl.unbind").count(), 1);
        assert_eq!(parse(&format!("hl.env(\"A\", \"b\")\n\n{lua}")), list);
    }

    #[test]
    fn merges_the_config_with_live_keys() {
        let lua = "hl.bind(\"SUPER + E\", hl.dsp.exec_cmd(\"nautilus\"))\nhl.bind(\"SUPER + C\", hl.dsp.window.close())\n\
                   hl.bind(\"SUPER + U\", hl.dsp.exec_cmd(\"unused-file\"))\nhl.bind(\"SUPER + mouse:272\", hl.dsp.window.drag())\n";
        let live: Vec<String> = ["SUPER+e", "SUPER+c", "SUPER+k", "SUPER+t"].map(String::from).into();
        let got = merge(keys::lua_binds(lua), Some(&live), &[shortcut("SUPER + E", true), shortcut("SUPER + T", false)]);
        let keys: Vec<&str> = got.iter().map(|b| b.keys.as_str()).collect();
        assert_eq!(keys, ["SUPER+e", "SUPER+c", "SUPER+k"]);
        assert_eq!((got[0].action.as_str(), got[0].runs_command), ("nautilus", true));
        assert!(!got[1].runs_command && got[2].action.is_empty());
    }

    #[test]
    fn reads_hyprctl_binds() {
        let json = r#"[{"modmask":65,"key":"1","submap":"","description":"Tailor: a.desktop"},
            {"modmask":0,"key":"Print","submap":"","description":""},
            {"modmask":64,"key":"mouse:272","submap":"","description":""},
            {"modmask":64,"key":"x","submap":"resize","description":""}]"#;
        assert_eq!(parse_live(json, ""), ["SUPER+SHIFT+1", "print"]);
        assert_eq!(parse_live(json, MARK), ["SUPER+SHIFT+1"]);
        assert!(types("E") && types("Return") && !types("F9") && !types("XF86Mail"));
    }
}
