//! Builds `hl.monitor` calls. Monitor names and descriptions come from EDID, so every string goes
//! through `lua_str` and every number is formatted from a Rust number, never copied as text.

use super::model::Monitor;
use crate::layout::Setup;

pub fn lua_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if (c as u32) < 32 || c as u32 == 127 => {}
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// `desc:` keeps a rule on the same screen when a dock renames its ports. Two screens with the
/// same description fall back to the port name.
pub fn output_id(m: &Monitor, all: &[Monitor]) -> String {
    let twins = all.iter().filter(|o| o.description == m.description).count();
    if m.description.is_empty() || twins > 1 { m.name.clone() } else { format!("desc:{}", m.description) }
}

fn num(v: f64) -> String {
    if !v.is_finite() || v <= 0.0 {
        return "1".into();
    }
    let s = format!("{v:.6}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// One `hl.monitor` call. `live` adds `disabled = false`, so a screen that was off turns on.
pub fn spec(output: &str, s: &Setup, live: bool) -> String {
    if !s.on {
        return format!("hl.monitor({{ output = {}, disabled = true }})", lua_str(output));
    }
    let mut parts = vec![format!("output = {}", lua_str(output)), format!("mode = {}", lua_str(&s.mode.key()))];
    match &s.mirror {
        Some(target) => {
            parts.push("position = \"auto\"".into());
            parts.push(format!("scale = {}", num(s.scale)));
            parts.push(format!("mirror = {}", lua_str(target)));
        }
        None => {
            parts.push(format!("position = {}", lua_str(&format!("{}x{}", s.x, s.y))));
            parts.push(format!("scale = {}", num(s.scale)));
        }
    }
    if s.transform != 0 || live {
        parts.push(format!("transform = {}", s.transform & 7));
    }
    if s.vrr {
        parts.push("vrr = 1".into());
    } else if live {
        parts.push("vrr = 0".into());
    }
    if live {
        parts.push("disabled = false".into());
    }
    format!("hl.monitor({{ {} }})", parts.join(", "))
}

/// The same setup as a hyprlang `monitor=` value, for configs that still use hyprland.conf.
pub fn keyword(name: &str, s: &Setup) -> String {
    if !s.on {
        return format!("{name},disable");
    }
    let pos = if s.mirror.is_some() { "auto".to_string() } else { format!("{}x{}", s.x, s.y) };
    let mut v = format!("{name},{},{pos},{}", s.mode.key(), num(s.scale));
    if s.transform != 0 {
        v.push_str(&format!(",transform,{}", s.transform & 7));
    }
    if let Some(m) = &s.mirror {
        v.push_str(&format!(",mirror,{m}"));
    }
    v.push_str(&format!(",vrr,{}", s.vrr as u8));
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hypr::model::Mode;

    fn setup() -> Setup {
        Setup { on: true, mode: Mode { w: 2560, h: 1440, hz: 143.97301 }, scale: 1.25, transform: 0, x: 2048, y: 0, vrr: false, mirror: None }
    }

    #[test]
    fn escapes_strings() {
        assert_eq!(lua_str("a\"b\\c\nd\u{7}"), "\"a\\\"b\\\\c\\nd\"");
    }

    #[test]
    fn writes_specs() {
        let s = setup();
        assert_eq!(
            spec("desc:Dell Inc. DELL S2725DC 1SNKPC4", &s, false),
            "hl.monitor({ output = \"desc:Dell Inc. DELL S2725DC 1SNKPC4\", mode = \"2560x1440@143.97\", position = \"2048x0\", scale = 1.25 })"
        );
        assert!(spec("DP-1", &s, true).ends_with("transform = 0, vrr = 0, disabled = false })"));
        let off = Setup { on: false, ..s.clone() };
        assert_eq!(spec("eDP-1", &off, false), "hl.monitor({ output = \"eDP-1\", disabled = true })");
        let mirror = Setup { mirror: Some("DP-1".into()), ..s.clone() };
        assert!(spec("eDP-1", &mirror, false).contains("position = \"auto\", scale = 1.25, mirror = \"DP-1\""));
        assert_eq!(keyword("DP-1", &s), "DP-1,2560x1440@143.97,2048x0,1.25,vrr,0");
        assert_eq!(num(1.333333), "1.333333");
        assert_eq!(num(f64::NAN), "1");
    }
}
