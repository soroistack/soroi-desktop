//! Sway: `swaymsg -t get_outputs` reads the screens, `swaymsg output` sets them.
//! Changes last until Sway reloads its config.

use serde_json::Value;

use super::run::run;
use super::{transform_name, transform_of};
use crate::hypr::model::{Mode, Monitor};
use crate::layout::Setup;

pub fn monitors() -> Result<Vec<Monitor>, String> {
    parse(&run("swaymsg", &["-r", "-t", "get_outputs"])?)
}

fn mode(v: &Value) -> Option<Mode> {
    let n = |k: &str| v.get(k).and_then(Value::as_f64).unwrap_or_default();
    let m = Mode { w: n("width") as u32, h: n("height") as u32, hz: n("refresh") / 1000.0 };
    (m.w > 0 && m.h > 0 && m.hz > 0.0).then_some(m)
}

pub fn parse(json: &str) -> Result<Vec<Monitor>, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("swaymsg gave bad JSON: {e}"))?;
    let arr = v.as_array().ok_or("swaymsg gave no screens")?;
    let mut out = Vec::new();
    for o in arr {
        let s = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        let name = s("name");
        if name.is_empty() || name.starts_with("HEADLESS") {
            continue;
        }
        let modes: Vec<Mode> = o.get("modes").and_then(Value::as_array).map(|a| a.iter().filter_map(mode).collect()).unwrap_or_default();
        let rect = o.get("rect");
        let r = |k: &str| rect.and_then(|r| r.get(k)).and_then(Value::as_f64).unwrap_or_default() as i32;
        let mut m = Monitor {
            name,
            make: s("make").replace("Unknown", ""),
            model: s("model").replace("Unknown", ""),
            serial: s("serial").replace("Unknown", ""),
            mode: o.get("current_mode").and_then(mode).or_else(|| modes.first().copied()).unwrap_or_default(),
            modes,
            x: r("x"),
            y: r("y"),
            scale: o.get("scale").and_then(Value::as_f64).filter(|s| *s > 0.0).unwrap_or(1.0),
            transform: transform_of(&s("transform")),
            disabled: o.get("active").and_then(Value::as_bool) != Some(true),
            focused: o.get("focused").and_then(Value::as_bool) == Some(true),
            vrr: s("adaptive_sync_status") == "enabled",
            workspace: o.get("current_workspace").and_then(Value::as_str).map(str::to_string),
            backend: "drm".into(),
            ..Default::default()
        };
        if !m.modes.iter().any(|x| x.same(&m.mode)) && m.mode.w > 0 {
            m.modes.push(m.mode);
        }
        m.description = format!("{} {} {}", m.make, m.model, m.serial).trim().to_string();
        super::edid::fill(&mut m);
        out.push(m);
    }
    Ok(out)
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

pub fn command(setups: &[(String, Setup)]) -> String {
    let mut on = Vec::new();
    let mut off = Vec::new();
    for (n, s) in setups {
        if !s.on {
            off.push(format!("output {} disable", quote(n)));
            continue;
        }
        on.push(format!(
            "output {} enable mode {}x{}@{:.3}Hz position {} {} scale {} transform {} adaptive_sync {}",
            quote(n),
            s.mode.w,
            s.mode.h,
            s.mode.hz,
            s.x,
            s.y,
            s.scale,
            transform_name(s.transform),
            if s.vrr { "on" } else { "off" }
        ));
    }
    on.extend(off);
    on.join("; ")
}

pub fn apply(setups: &[(String, Setup)]) -> Result<(), String> {
    let out = run("swaymsg", &["--", &command(setups)])?;
    // swaymsg prints a JSON list of results and exits 0 even when one command failed.
    if let Ok(Value::Array(rs)) = serde_json::from_str::<Value>(&out) {
        for r in rs {
            if r.get("success").and_then(Value::as_bool) == Some(false) {
                return Err(r.get("error").and_then(Value::as_str).unwrap_or("Sway refused the layout").to_string());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes() {
        let json = r#"[{"name":"DP-1","make":"Dell Inc.","model":"DELL S2725DC","serial":"1SNKPC4","active":true,
          "rect":{"x":1920,"y":0,"width":2560,"height":1440},"scale":1.0,"transform":"90","adaptive_sync_status":"disabled",
          "current_mode":{"width":2560,"height":1440,"refresh":143973},
          "modes":[{"width":2560,"height":1440,"refresh":143973},{"width":1920,"height":1080,"refresh":60000}]}]"#;
        let ms = parse(json).unwrap();
        assert_eq!(ms[0].mode.key(), "2560x1440@143.97");
        assert_eq!((ms[0].x, ms[0].transform), (1920, 1));
        let s = Setup::of(&ms[0]);
        assert_eq!(
            command(&[("DP-1".into(), s)]),
            "output \"DP-1\" enable mode 2560x1440@143.973Hz position 1920 0 scale 1 transform 90 adaptive_sync off"
        );
    }
}
