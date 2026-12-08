//! niri: `niri msg --json outputs` reads the screens, `niri msg output` sets one thing per call.
//! Changes last until niri reloads its config.

use serde_json::Value;

use super::run::run;
use crate::hypr::model::{Mode, Monitor};
use crate::layout::Setup;

pub fn monitors() -> Result<Vec<Monitor>, String> {
    parse(&run("niri", &["msg", "--json", "outputs"])?)
}

/// niri writes transforms as "Normal", "_90", "Flipped270".
fn transform(s: &str) -> u8 {
    let s = s.to_ascii_lowercase();
    let flip = if s.starts_with("flipped") { 4 } else { 0 };
    let rot = if s.ends_with("90") {
        1
    } else if s.ends_with("180") {
        2
    } else if s.ends_with("270") {
        3
    } else {
        0
    };
    flip + rot
}

pub fn parse(json: &str) -> Result<Vec<Monitor>, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("niri gave bad JSON: {e}"))?;
    let map = v.as_object().ok_or("niri gave no screens")?;
    let mut out = Vec::new();
    for o in map.values() {
        let s = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        let modes: Vec<Mode> = o
            .get("modes")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|m| {
                        let n = |k: &str| m.get(k).and_then(Value::as_f64).unwrap_or_default();
                        let md = Mode { w: n("width") as u32, h: n("height") as u32, hz: n("refresh_rate") / 1000.0 };
                        (md.w > 0 && md.h > 0).then_some(md)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let current = o.get("current_mode").and_then(Value::as_u64).and_then(|i| modes.get(i as usize).copied());
        let logical = o.get("logical").filter(|l| !l.is_null());
        let l = |k: &str| logical.and_then(|l| l.get(k)).and_then(Value::as_f64).unwrap_or_default();
        let size = o.get("physical_size").and_then(Value::as_array);
        let mm = |i: usize| size.and_then(|a| a.get(i)).and_then(Value::as_u64).unwrap_or_default() as u32;
        let mut m = Monitor {
            name: s("name"),
            make: s("make"),
            model: s("model"),
            serial: s("serial"),
            mode: current.or_else(|| modes.first().copied()).unwrap_or_default(),
            modes,
            x: l("x") as i32,
            y: l("y") as i32,
            scale: if l("scale") > 0.0 { l("scale") } else { 1.0 },
            transform: transform(logical.and_then(|l| l.get("transform")).and_then(Value::as_str).unwrap_or("Normal")),
            disabled: logical.is_none(),
            vrr: o.get("vrr_enabled").and_then(Value::as_bool) == Some(true),
            vrr_capable: o.get("vrr_supported").and_then(Value::as_bool) == Some(true),
            phys_mm: (mm(0), mm(1)),
            backend: "drm".into(),
            ..Default::default()
        };
        if m.name.is_empty() {
            continue;
        }
        m.description = format!("{} {} {}", m.make, m.model, m.serial).trim().to_string();
        super::edid::fill(&mut m);
        out.push(m);
    }
    out.sort_by_key(|m| (m.x, m.y, m.name.clone()));
    Ok(out)
}

pub fn calls(setups: &[(String, Setup)]) -> Vec<Vec<String>> {
    let mut on = Vec::new();
    let mut off = Vec::new();
    for (n, s) in setups {
        let base = |rest: &[String]| {
            let mut v = vec!["msg".to_string(), "output".into(), n.clone()];
            v.extend(rest.iter().cloned());
            v
        };
        if !s.on {
            off.push(base(&["off".into()]));
            continue;
        }
        on.push(base(&["on".into()]));
        on.push(base(&["mode".into(), format!("{}x{}@{:.3}", s.mode.w, s.mode.h, s.mode.hz)]));
        on.push(base(&["scale".into(), format!("{}", s.scale)]));
        on.push(base(&["transform".into(), super::transform_name(s.transform).into()]));
        on.push(base(&["position".into(), "set".into(), s.x.to_string(), s.y.to_string()]));
        on.push(base(&["vrr".into(), if s.vrr { "on" } else { "off" }.into()]));
    }
    on.extend(off);
    on
}

pub fn apply(setups: &[(String, Setup)], live: &[Monitor]) -> Result<(), String> {
    for c in calls(setups) {
        // Skips the VRR call on screens without it, so niri does not stop on an error.
        if c.get(3).map(String::as_str) == Some("vrr") && !live.iter().any(|m| m.name == c[2] && m.vrr_capable) {
            continue;
        }
        super::run::run_owned("niri", &c)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_niri() {
        let json = r#"{"DP-1":{"name":"DP-1","make":"Dell Inc.","model":"DELL S2725DC","serial":"1SNKPC4","physical_size":[600,340],
          "modes":[{"width":2560,"height":1440,"refresh_rate":143973,"is_preferred":true}],"current_mode":0,"vrr_supported":true,
          "vrr_enabled":false,"logical":{"x":0,"y":0,"width":2048,"height":1152,"scale":1.25,"transform":"_90"}},
          "HDMI-A-1":{"name":"HDMI-A-1","make":"LG","model":"","serial":null,"physical_size":null,"modes":[],"current_mode":null,
          "vrr_supported":false,"vrr_enabled":false,"logical":null}}"#;
        let ms = parse(json).unwrap();
        let dell = ms.iter().find(|m| m.name == "DP-1").unwrap();
        assert_eq!((dell.scale, dell.transform, dell.vrr_capable), (1.25, 1, true));
        assert!(ms.iter().find(|m| m.name == "HDMI-A-1").unwrap().disabled);
        assert_eq!(calls(&[("DP-1".into(), Setup::of(dell))])[1].join(" "), "msg output DP-1 mode 2560x1440@143.973");
    }
}
