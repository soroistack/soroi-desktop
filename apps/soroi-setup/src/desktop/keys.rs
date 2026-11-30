//! Key combos: the catalog form "SUPER + space", each desktop's own form, and the keys a config binds already.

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

/// Every `hl.bind` key in Hyprland Lua, normalized. Binds whose keys use code it cannot read are left out.
pub fn bound_lua(lua: &str) -> Vec<String> {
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
        if let Some(keys) = first_arg(&lua[from..], &locals) {
            out.push(normalize(&keys));
        }
    }
    out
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
fn first_arg(src: &str, locals: &HashMap<String, String>) -> Option<String> {
    let mut out = String::new();
    let mut chars = src.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        match c {
            ',' | ')' => return Some(out),
            c if c.is_whitespace() => {}
            '.' if src[i..].starts_with("..") => {
                chars.next();
            }
            '"' | '\'' => {
                let mut closed = false;
                while let Some((_, d)) = chars.next() {
                    if d == '\\' {
                        chars.next();
                    } else if d == c {
                        closed = true;
                        break;
                    } else {
                        out.push(d);
                    }
                }
                if !closed {
                    return None;
                }
            }
            c if c.is_ascii_digit() => {
                out.push(c);
                while let Some(&(_, d)) = chars.peek() {
                    if !d.is_ascii_digit() {
                        break;
                    }
                    out.push(d);
                    chars.next();
                }
            }
            c if c.is_ascii_alphabetic() || c == '_' => {
                let mut name = String::from(c);
                while let Some(&(_, d)) = chars.peek() {
                    if !(d.is_ascii_alphanumeric() || d == '_') {
                        break;
                    }
                    name.push(d);
                    chars.next();
                }
                out.push_str(locals.get(&name)?);
            }
            _ => return None,
        }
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
}
