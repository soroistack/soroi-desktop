//! Key combos: the form "SUPER + space", each desktop's own form, and the binds a Hyprland Lua config has.

use std::collections::{BTreeSet, HashMap};

/// A parsed "SUPER + SHIFT + e". Mods are SUPER, CTRL, ALT or SHIFT. The key is an xkb key name.
struct Combo {
    mods: Vec<&'static str>,
    key: String,
}

fn canonical_mod(m: &str) -> Option<&'static str> {
    Some(match m.to_uppercase().as_str() {
        // niri's Mod is Super, except when niri runs nested in a window.
        "SUPER" | "WIN" | "MOD4" | "LOGO" | "META" | "MOD" => "SUPER",
        "CTRL" | "CONTROL" | "PRIMARY" => "CTRL",
        "ALT" | "MOD1" => "ALT",
        "SHIFT" => "SHIFT",
        _ => return None,
    })
}

fn parse(keys: &str) -> Combo {
    let mut mods = BTreeSet::new();
    let mut key = String::new();
    for part in keys.split('+').map(str::trim).filter(|p| !p.is_empty()) {
        match canonical_mod(part) {
            Some(m) => {
                mods.insert(m);
            }
            None => key = part.to_string(),
        }
    }
    let order = ["SUPER", "CTRL", "ALT", "SHIFT"];
    Combo { mods: order.into_iter().filter(|m| mods.contains(m)).collect(), key }
}

/// "SUPER + space", `$mod+Space`, "Mod+SPACE" and "<Super>space" all give "SUPER+space".
pub fn normalize(keys: &str) -> String {
    let c = parse(keys);
    let mut out: Vec<String> = c.mods.iter().map(|m| m.to_string()).collect();
    out.push(c.key.to_lowercase());
    out.join("+")
}

/// A GNOME accelerator like "<Super><Shift>e", in the `normalize` form.
pub fn normalize_gnome(accel: &str) -> String {
    let mut s = String::new();
    let mut rest = accel;
    while let Some(r) = rest.strip_prefix('<') {
        let Some((m, after)) = r.split_once('>') else { break };
        s.push_str(m);
        s.push('+');
        rest = after;
    }
    s.push_str(rest);
    normalize(&s)
}

fn letter(key: &str) -> bool {
    key.len() == 1 && key.chars().all(|c| c.is_ascii_alphabetic())
}

/// "Mod4+Shift+e" for Sway and i3 `bindsym`.
pub fn sway(keys: &str) -> String {
    let c = parse(keys);
    let mut out: Vec<String> = c
        .mods
        .iter()
        .map(|m| match *m {
            "SUPER" => "Mod4",
            "CTRL" => "Control",
            "ALT" => "Mod1",
            _ => "Shift",
        })
        .map(String::from)
        .collect();
    out.push(if letter(&c.key) { c.key.to_lowercase() } else { c.key });
    out.join("+")
}

/// "Super+Shift+E" for niri.
pub fn niri(keys: &str) -> String {
    let c = parse(keys);
    let mut out: Vec<String> = c
        .mods
        .iter()
        .map(|m| match *m {
            "SUPER" => "Super",
            "CTRL" => "Ctrl",
            "ALT" => "Alt",
            _ => "Shift",
        })
        .map(String::from)
        .collect();
    let mut chars = c.key.chars();
    let key = chars.next().map(|f| f.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default();
    out.push(key);
    out.join("+")
}

/// "<Super><Shift>e" for GNOME.
pub fn gnome(keys: &str) -> String {
    let c = parse(keys);
    let mut out: String = c
        .mods
        .iter()
        .map(|m| match *m {
            "SUPER" => "<Super>",
            "CTRL" => "<Control>",
            "ALT" => "<Alt>",
            _ => "<Shift>",
        })
        .collect();
    out.push_str(&if letter(&c.key) { c.key.to_lowercase() } else { c.key });
    out
}

/// "SUPER + SHIFT + e" for Hyprland.
pub fn hyprland(keys: &str) -> String {
    let c = parse(keys);
    c.mods.iter().map(|m| m.to_string()).chain(std::iter::once(c.key)).collect::<Vec<_>>().join(" + ")
}

/// The parts of a combo in order, modifiers first: ["SUPER", "SHIFT", "e"].
pub fn parts(keys: &str) -> Vec<String> {
    let c = parse(keys);
    c.mods.iter().map(|m| m.to_string()).chain(std::iter::once(c.key)).collect()
}

/// One `hl.bind` call.
#[derive(Clone, Debug, PartialEq)]
pub struct LuaBind {
    /// In the `normalize` form.
    pub keys: String,
    /// The code of the second argument.
    pub action: String,
    /// The shell command, when the action is `hl.dsp.exec_cmd` with one string.
    pub command: Option<String>,
}

/// Every `hl.bind` key in Hyprland Lua, normalized. Binds whose keys use code it cannot read are left out.
pub fn bound_lua(lua: &str) -> Vec<String> {
    lua_binds(lua).into_iter().map(|b| b.keys).collect()
}

/// Every `hl.bind` call whose keys it can read.
pub fn lua_binds(lua: &str) -> Vec<LuaBind> {
    let locals = locals(lua);
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = lua[from..].find("hl.bind(") {
        let at = from + i;
        from = at + "hl.bind(".len();
        let line_start = lua[..at].rfind('\n').map_or(0, |n| n + 1);
        if lua[line_start..at].trim_start().starts_with("--") {
            continue;
        }
        if let Some((keys, end)) = first_arg(&lua[from..], &locals) {
            let action = second_arg(&lua[from + end..]).unwrap_or_default();
            out.push(LuaBind { keys: normalize(&keys), command: exec_command(&action), action });
        }
    }
    out
}

/// The text between the comma at the start of `src` and the next comma or bracket of the same call.
fn second_arg(src: &str) -> Option<String> {
    let src = src.strip_prefix(',')?;
    let mut depth = 0;
    let mut i = 0;
    while let Some(c) = src[i..].chars().next() {
        match c {
            '"' | '\'' | '[' if string(&src[i..]).is_some() => {
                i += string(&src[i..])?.1;
                continue;
            }
            '(' | '{' | '[' => depth += 1,
            ',' | ')' if depth == 0 => return Some(src[..i].trim().to_string()),
            ')' | '}' | ']' => depth -= 1,
            _ => {}
        }
        i += c.len_utf8();
    }
    None
}

fn exec_command(action: &str) -> Option<String> {
    let arg = action.strip_prefix("hl.dsp.exec_cmd(")?.trim_start();
    let (cmd, end) = string(arg)?;
    arg[end..].trim_start().starts_with(')').then_some(cmd)
}

/// The value of the Lua string at the start of `src`, and where it ends.
fn string(src: &str) -> Option<(String, usize)> {
    if let Some(body) = src.strip_prefix("[[") {
        let end = body.find("]]")?;
        return Some((body[..end].strip_prefix('\n').unwrap_or(&body[..end]).to_string(), end + 4));
    }
    let q = src.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let mut out = String::new();
    let mut it = src.char_indices().skip(1);
    while let Some((i, c)) = it.next() {
        match c {
            c if c == q => return Some((out, i + 1)),
            '\\' => match it.next()?.1 {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                c => out.push(c),
            },
            c => out.push(c),
        }
    }
    None
}

/// `local name = "value"` lines. Binds often build keys from `mainMod`.
fn locals(lua: &str) -> HashMap<String, String> {
    lua.lines()
        .filter_map(|l| {
            let rest = l.trim().strip_prefix("local ")?;
            let (name, value) = rest.split_once('=')?;
            let v = value.trim();
            let q = v.chars().next().filter(|c| *c == '"' || *c == '\'')?;
            let inner = v[1..].split(q).next()?;
            Some((name.trim().to_string(), inner.to_string()))
        })
        .collect()
}

/// Joins the string parts of the first call argument: literals, numbers and known locals.
/// Returns where the argument ends too.
fn first_arg(src: &str, locals: &HashMap<String, String>) -> Option<(String, usize)> {
    let mut out = String::new();
    let mut i = 0;
    while let Some(c) = src[i..].chars().next() {
        let rest = &src[i..];
        let word = |f: fn(char) -> bool| rest.find(|c| !f(c)).unwrap_or(rest.len());
        i += match c {
            ',' | ')' => return Some((out, i)),
            c if c.is_whitespace() => c.len_utf8(),
            '.' if rest.starts_with("..") => 2,
            '"' | '\'' => {
                let (s, end) = string(rest)?;
                out.push_str(&s);
                end
            }
            c if c.is_ascii_digit() => {
                let end = word(|c| c.is_ascii_digit());
                out.push_str(&rest[..end]);
                end
            }
            c if c.is_ascii_alphabetic() || c == '_' => {
                let end = word(|c| c.is_ascii_alphanumeric() || c == '_');
                out.push_str(locals.get(&rest[..end])?);
                end
            }
            _ => return None,
        };
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_every_form() {
        assert_eq!(normalize("SUPER + space"), "SUPER+space");
        assert_eq!(normalize("shift+ctrl+Escape"), "CTRL+SHIFT+escape");
        assert_eq!(normalize("Mod4+Return"), "SUPER+return");
        assert_eq!(normalize("Mod+Space"), "SUPER+space");
        assert_eq!(normalize("Print"), "print");
        assert_eq!(normalize_gnome("<Super>space"), "SUPER+space");
        assert_eq!(normalize_gnome("<Primary><Shift>Escape"), "CTRL+SHIFT+escape");
        assert_eq!(normalize_gnome("Print"), "print");
    }

    #[test]
    fn formats_for_each_desktop() {
        assert_eq!(sway("SUPER + E"), "Mod4+e");
        assert_eq!(sway("CTRL + SHIFT + Escape"), "Control+Shift+Escape");
        assert_eq!(niri("SUPER + space"), "Super+Space");
        assert_eq!(niri("Print"), "Print");
        assert_eq!(gnome("SUPER + E"), "<Super>e");
        assert_eq!(gnome("CTRL + SHIFT + Escape"), "<Control><Shift>Escape");
        for k in ["SUPER + space", "CTRL + SHIFT + Escape", "SUPER + E", "Print"] {
            assert_eq!(normalize(&sway(k)), normalize(k));
            assert_eq!(normalize(&niri(k)), normalize(k));
            assert_eq!(normalize_gnome(&gnome(k)), normalize(k));
        }
    }

    #[test]
    fn reads_lua_binds_built_from_locals() {
        let lua = r#"
local mainMod = "SUPER"
hl.bind(mainMod .. " + " .. "space", hl.dsp.exec_cmd("vicinae toggle"))
hl.bind(mainMod .. " + " .. "SHIFT" .. " + " .. 1, hl.dsp.window.move({ workspace = 1 }))
-- hl.bind(mainMod .. " + " .. "X", hl.dsp.exec_cmd("x"))
hl.bind(
  "XF86AudioPlay",
  hl.dsp.exec_cmd("playerctl play-pause")
)
hl.bind(unknown .. "K", hl.dsp.exec_cmd("k"))
"#;
        assert_eq!(bound_lua(lua), vec!["SUPER+space", "SUPER+SHIFT+1", "xf86audioplay"]);
    }

    #[test]
    fn reads_the_command_of_a_bind() {
        let lua = r#"local mod = "SUPER"
hl.bind(mod .. " + E", hl.dsp.exec_cmd("nautilus"))
hl.bind(mod .. " + " .. "T", hl.dsp.exec_cmd('kitty --directory "$(cat ~/.last_dir)"'))
hl.bind(
  mod .. " + A",
  hl.dsp.exec_cmd("bash -c \"a, (b\""), { locked = true }
)
hl.bind("Print", hl.dsp.exec_cmd([[grim -g "x"]]))
hl.bind(mod .. " + left", hl.dsp.focus({ direction = "left" }))
hl.bind(mod .. " + X", hl.dsp.exec_cmd("a" .. b))
"#;
        let got = lua_binds(lua);
        let cmd = |k: &str| got.iter().find(|b| b.keys == k).unwrap().command.clone();
        assert_eq!(got.len(), 6);
        assert_eq!(cmd("SUPER+e").as_deref(), Some("nautilus"));
        assert_eq!(cmd("SUPER+t").as_deref(), Some("kitty --directory \"$(cat ~/.last_dir)\""));
        assert_eq!(cmd("SUPER+a").as_deref(), Some("bash -c \"a, (b\""));
        assert_eq!(cmd("print").as_deref(), Some("grim -g \"x\""));
        assert_eq!(cmd("SUPER+left"), None);
        assert_eq!(got[4].action, "hl.dsp.focus({ direction = \"left\" })");
        assert_eq!(cmd("SUPER+x"), None);
        assert_eq!(hyprland("shift+Mod4+Return"), "SUPER + SHIFT + Return");
    }
}
