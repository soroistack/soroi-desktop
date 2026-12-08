//! Other wlroots desktops (labwc, Wayfire, river and more): wlr-randr reads and sets the screens.
//! Changes last until logout.

use serde_json::Value;

use super::run::{run, run_owned};
use super::{transform_name, transform_of};
use crate::hypr::model::{Mode, Monitor};
use crate::layout::Setup;

pub fn monitors() -> Result<Vec<Monitor>, String> {
    parse(&run("wlr-randr", &["--json"])?)
}

pub fn parse(json: &str) -> Result<Vec<Monitor>, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("wlr-randr gave bad JSON: {e}"))?;
    let arr = v.as_array().ok_or("wlr-randr gave no screens")?;
    let mut out = Vec::new();
    for o in arr {
        let s = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        let mut m = Monitor {
            name: s("name"),
            description: s("description"),
            make: s("make"),
            model: s("model"),
            serial: s("serial"),
            scale: o.get("scale").and_then(Value::as_f64).filter(|s| *s > 0.0).unwrap_or(1.0),
            transform: transform_of(&s("transform")),
            disabled: o.get("enabled").and_then(Value::as_bool) != Some(true),
            vrr: o.get("adaptive_sync").and_then(Value::as_bool) == Some(true),
            backend: "drm".into(),
            ..Default::default()
        };
        if m.name.is_empty() || m.name.starts_with("HEADLESS") {
            continue;
        }
        let pos = o.get("position");
        m.x = pos.and_then(|p| p.get("x")).and_then(Value::as_i64).unwrap_or_default() as i32;
        m.y = pos.and_then(|p| p.get("y")).and_then(Value::as_i64).unwrap_or_default() as i32;
        let size = o.get("physical_size");
        let mm = |k: &str| size.and_then(|p| p.get(k)).and_then(Value::as_u64).unwrap_or_default() as u32;
        m.phys_mm = (mm("width"), mm("height"));
        let mut cur = None;
        for md in o.get("modes").and_then(Value::as_array).into_iter().flatten() {
            let n = |k: &str| md.get(k).and_then(Value::as_f64).unwrap_or_default();
            let mode = Mode { w: n("width") as u32, h: n("height") as u32, hz: n("refresh") };
            if mode.w == 0 || mode.h == 0 {
                continue;
            }
            if md.get("current").and_then(Value::as_bool) == Some(true) {
                cur = Some(mode);
            }
            if !m.modes.iter().any(|o| o.same(&mode)) {
                m.modes.push(mode);
            }
        }
        m.mode = cur.or_else(|| m.modes.first().copied()).unwrap_or_default();
        super::edid::fill(&mut m);
        out.push(m);
    }
    Ok(out)
}

pub fn args(setups: &[(String, Setup)]) -> Vec<String> {
    let mut on = Vec::new();
    let mut off = Vec::new();
    for (n, s) in setups {
        if !s.on {
            off.extend(["--output".to_string(), n.clone(), "--off".into()]);
            continue;
        }
        on.extend([
            "--output".to_string(),
            n.clone(),
            "--on".into(),
            "--mode".into(),
            format!("{}x{}@{:.3}Hz", s.mode.w, s.mode.h, s.mode.hz),
            "--pos".into(),
            format!("{},{}", s.x, s.y),
            "--scale".into(),
            format!("{}", s.scale),
            "--transform".into(),
            transform_name(s.transform).into(),
        ]);
    }
    on.extend(off);
    on
}

pub fn apply(setups: &[(String, Setup)]) -> Result<(), String> {
    run_owned("wlr-randr", &args(setups)).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_wlr_randr() {
        let json = r#"[{"name":"DP-1","description":"Dell Inc. DELL S2725DC 1SNKPC4 (DP-1)","make":"Dell Inc.","model":"DELL S2725DC",
          "serial":"1SNKPC4","physical_size":{"width":600,"height":340},"enabled":true,
          "modes":[{"width":2560,"height":1440,"refresh":143.973007,"preferred":true,"current":true}],
          "position":{"x":0,"y":0},"transform":"normal","scale":1.0,"adaptive_sync":false}]"#;
        let ms = parse(json).unwrap();
        assert_eq!(ms[0].mode.key(), "2560x1440@143.97");
        assert_eq!(
            args(&[("DP-1".into(), Setup::of(&ms[0]))]).join(" "),
            "--output DP-1 --on --mode 2560x1440@143.973Hz --pos 0,0 --scale 1 --transform normal"
        );
    }
}
