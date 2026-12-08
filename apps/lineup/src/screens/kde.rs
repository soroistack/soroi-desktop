//! KDE Plasma: kscreen-doctor reads the screens as JSON and sets them in one call.
//! KScreen saves each change by itself, so there is no separate save step.

use serde_json::Value;

use super::run::{run, run_owned};
use crate::hypr::model::{Mode, Monitor};
use crate::layout::Setup;

pub fn monitors() -> Result<Vec<Monitor>, String> {
    parse(&run("kscreen-doctor", &["-j"])?)
}

/// KScreen rotations are bit flags: none 1, left 2, inverted 4, right 8.
fn transform(rotation: u64) -> u8 {
    match rotation {
        2 => 1,
        4 => 2,
        8 => 3,
        _ => 0,
    }
}

fn rotation_name(transform: u8) -> &'static str {
    match transform & 3 {
        1 => "left",
        2 => "inverted",
        3 => "right",
        _ => "normal",
    }
}

pub fn parse(json: &str) -> Result<Vec<Monitor>, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("kscreen-doctor gave bad JSON: {e}"))?;
    let outputs = v.get("outputs").and_then(Value::as_array).ok_or("kscreen-doctor gave no screens")?;
    let mut out = Vec::new();
    for o in outputs {
        if o.get("connected").and_then(Value::as_bool) != Some(true) {
            continue;
        }
        let Some(name) = o.get("name").and_then(Value::as_str) else { continue };
        let num = |v: Option<&Value>| v.and_then(Value::as_f64).unwrap_or_default();
        let current = o.get("currentModeId").and_then(Value::as_str).unwrap_or_default();
        let mut m = Monitor { name: name.to_string(), backend: "drm".into(), ..Default::default() };
        let mut cur = None;
        for md in o.get("modes").and_then(Value::as_array).into_iter().flatten() {
            let size = md.get("size");
            let mode = Mode {
                w: num(size.and_then(|s| s.get("width"))) as u32,
                h: num(size.and_then(|s| s.get("height"))) as u32,
                hz: num(md.get("refreshRate")),
            };
            if mode.w == 0 || mode.h == 0 || mode.hz <= 0.0 {
                continue;
            }
            let id = match md.get("id") {
                Some(Value::String(s)) => s.clone(),
                Some(v) => v.to_string(),
                None => continue,
            };
            if id == current {
                cur = Some(mode);
            }
            if !m.modes.iter().any(|o| o.same(&mode)) {
                m.modes.push(mode);
                m.mode_ids.push((mode, id));
            }
        }
        let Some(mode) = cur.or_else(|| m.modes.first().copied()) else { continue };
        m.mode = mode;
        let pos = o.get("pos");
        m.x = num(pos.and_then(|p| p.get("x"))) as i32;
        m.y = num(pos.and_then(|p| p.get("y"))) as i32;
        m.scale = num(o.get("scale")).max(0.0);
        if m.scale == 0.0 {
            m.scale = 1.0;
        }
        m.transform = transform(o.get("rotation").and_then(Value::as_u64).unwrap_or(1));
        m.disabled = o.get("enabled").and_then(Value::as_bool) != Some(true);
        m.primary = o.get("priority").and_then(Value::as_u64) == Some(1);
        m.focused = m.primary;
        let mm = o.get("sizeMm");
        m.phys_mm = (num(mm.and_then(|s| s.get("width"))) as u32, num(mm.and_then(|s| s.get("height"))) as u32);
        super::edid::fill(&mut m);
        out.push(m);
    }
    Ok(out)
}

pub fn args(live: &[Monitor], setups: &[(String, Setup)]) -> Result<Vec<String>, String> {
    let mut on = Vec::new();
    let mut off = Vec::new();
    for (n, s) in setups {
        let m = live.iter().find(|m| &m.name == n).ok_or_else(|| format!("{n} was unplugged. Check the layout again."))?;
        let o = format!("output.{n}");
        if !s.on {
            off.push(format!("{o}.disable"));
            continue;
        }
        let id = m.mode_id(&s.mode).ok_or_else(|| format!("{n} has no {}x{} mode", s.mode.w, s.mode.h))?;
        on.push(format!("{o}.enable"));
        on.push(format!("{o}.mode.{id}"));
        on.push(format!("{o}.scale.{}", s.scale));
        on.push(format!("{o}.rotation.{}", rotation_name(s.transform)));
        on.push(format!("{o}.position.{},{}", s.x, s.y));
    }
    // Screens turn on before others turn off, so the session never has none.
    on.extend(off);
    Ok(on)
}

pub fn apply(setups: &[(String, Setup)]) -> Result<(), String> {
    let live = monitors()?;
    run_owned("kscreen-doctor", &args(&live, setups)?).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{"outputs":[
      {"connected":true,"currentModeId":"1","enabled":true,"id":1,"name":"eDP-1","pos":{"x":0,"y":0},"priority":2,
       "rotation":1,"scale":1.25,"sizeMm":{"height":180,"width":290},
       "modes":[{"id":"1","name":"1920x1200@60","refreshRate":59.95,"size":{"height":1200,"width":1920}}]},
      {"connected":true,"currentModeId":"3","enabled":true,"id":2,"name":"DP-3","pos":{"x":1536,"y":0},"priority":1,
       "rotation":8,"scale":1,"sizeMm":{"height":340,"width":600},
       "modes":[{"id":"2","name":"2560x1440@60","refreshRate":59.95,"size":{"height":1440,"width":2560}},
                {"id":"3","name":"2560x1440@144","refreshRate":143.97,"size":{"height":1440,"width":2560}}]},
      {"connected":false,"enabled":false,"id":3,"name":"HDMI-A-1","modes":[]}]}"#;

    #[test]
    fn reads_kscreen() {
        let ms = parse(SAMPLE).unwrap();
        assert_eq!(ms.len(), 2);
        assert_eq!(ms[1].mode.key(), "2560x1440@143.97");
        assert_eq!((ms[1].transform, ms[1].primary, ms[1].x), (3, true, 1536));
        assert_eq!(ms[0].scale, 1.25);
    }

    #[test]
    fn writes_args() {
        let ms = parse(SAMPLE).unwrap();
        let mut setups: Vec<(String, Setup)> = ms.iter().map(|m| (m.name.clone(), Setup::of(m))).collect();
        setups[0].1.on = false;
        setups[1].1.x = 0;
        setups[1].1.mode = Mode { w: 2560, h: 1440, hz: 59.95 };
        assert_eq!(
            args(&ms, &setups).unwrap().join(" "),
            "output.DP-3.enable output.DP-3.mode.2 output.DP-3.scale.1 output.DP-3.rotation.right output.DP-3.position.0,0 output.eDP-1.disable"
        );
    }
}
