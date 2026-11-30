//! Finds the keys that a Hyprland Lua config already binds.

use std::collections::{BTreeSet, HashMap};

/// "SUPER + space" and `mainMod .. " + " .. "SPACE"` both give "SUPER+space".
pub fn normalize(keys: &str) -> String {
    let mut mods = BTreeSet::new();
    let mut key = String::new();
    for part in keys.split('+').map(str::trim).filter(|p| !p.is_empty()) {
        let up = part.to_uppercase();
        let m = match up.as_str() {
            "SUPER" | "WIN" | "MOD4" | "LOGO" | "META" => "SUPER",
            "CTRL" | "CONTROL" => "CTRL",
            "ALT" | "MOD1" => "ALT",
            "SHIFT" => "SHIFT",
            _ => {
                key = part.to_lowercase();
                continue;
            }
        };
        mods.insert(m);
    }
    let mut out: Vec<String> = mods.into_iter().map(String::from).collect();
    out.push(key);
    out.join("+")
}

/// Every `hl.bind` key in `lua`, normalized. Binds whose keys use code it cannot read are left out.
pub fn bound(lua: &str) -> Vec<String> {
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
    fn normalizes_mods_and_case() {
        assert_eq!(normalize("SUPER + space"), "SUPER+space");
        assert_eq!(normalize("shift+ctrl+Escape"), "CTRL+SHIFT+escape");
        assert_eq!(normalize("Print"), "print");
    }

    #[test]
    fn reads_binds_built_from_locals() {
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
        assert_eq!(bound(lua), vec!["SUPER+space", "SHIFT+SUPER+1", "xf86audioplay"]);
    }
}
