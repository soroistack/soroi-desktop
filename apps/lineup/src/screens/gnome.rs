//! GNOME: Mutter's DisplayConfig D-Bus API. busctl prints the reply as JSON, so Lineup needs no
//! D-Bus library. Mutter takes the whole layout in one call and checks it before it applies it.

use serde_json::Value;

use super::run::run_owned;
use crate::hypr::model::{Mode, Monitor, is_internal_name};
use crate::layout::Setup;

const DEST: [&str; 3] = ["org.gnome.Mutter.DisplayConfig", "/org/gnome/Mutter/DisplayConfig", "org.gnome.Mutter.DisplayConfig"];
const APPLY_SIG: &str = "uua(iiduba(ssa{sv}))a{sv}";

/// Lasts until logout. GNOME shows no dialog for it.
pub const TEMPORARY: u32 = 1;
/// Mutter writes it to monitors.xml, and GNOME Shell asks to keep it.
pub const PERSISTENT: u32 = 2;

#[derive(Debug)]
pub struct State {
    pub serial: u64,
    pub monitors: Vec<Monitor>,
}

fn call(method: &str, args: &[String]) -> Result<String, String> {
    let mut all: Vec<String> = ["--user", "--json=short", "call"].iter().map(|s| s.to_string()).collect();
    all.extend(DEST.iter().map(|s| s.to_string()));
    all.push(method.into());
    all.extend(args.iter().cloned());
    run_owned("busctl", &all).map_err(|e| {
        if e.contains("ServiceUnknown") || e.contains("not provided") { "GNOME's display service is not running".into() } else { e }
    })
}

pub fn state() -> Result<State, String> {
    parse_state(&call("GetCurrentState", &[])?)
}

/// A value inside a D-Bus a{sv}, which busctl prints as {"key": {"type": "b", "data": true}}.
fn prop<'a>(props: &'a Value, key: &str) -> Option<&'a Value> {
    props.get(key).and_then(|v| v.get("data"))
}

pub fn parse_state(json: &str) -> Result<State, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("Mutter gave bad JSON: {e}"))?;
    let d = v.get("data").and_then(Value::as_array).ok_or("Mutter gave no screens")?;
    let serial = d.first().and_then(Value::as_u64).ok_or("Mutter gave no serial")?;
    let empty = Vec::new();
    let raw = d.get(1).and_then(Value::as_array).unwrap_or(&empty);
    let logical = d.get(2).and_then(Value::as_array).unwrap_or(&empty);
    let mut monitors: Vec<Monitor> = raw.iter().filter_map(monitor).collect();
    for m in &mut monitors {
        m.disabled = true;
    }
    for lm in logical {
        let Some(f) = lm.as_array() else { continue };
        let num = |i: usize| f.get(i).and_then(Value::as_f64).unwrap_or_default();
        let primary = f.get(4).and_then(Value::as_bool).unwrap_or(false);
        let names: Vec<String> = f
            .get(5)
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|s| s.get(0).and_then(Value::as_str)).map(str::to_string).collect())
            .unwrap_or_default();
        // Several screens in one logical monitor show the same picture. The first one leads.
        let lead = names.first().cloned();
        for (i, n) in names.iter().enumerate() {
            let Some(m) = monitors.iter_mut().find(|m| &m.name == n) else { continue };
            m.disabled = false;
            m.x = num(0) as i32;
            m.y = num(1) as i32;
            m.scale = if num(2) > 0.0 { num(2) } else { 1.0 };
            m.transform = (num(3) as u8) & 7;
            m.primary = primary;
            m.focused = primary;
            m.mirror_of = if i > 0 { lead.clone() } else { None };
        }
    }
    Ok(State { serial, monitors })
}

fn monitor(v: &Value) -> Option<Monitor> {
    let f = v.as_array()?;
    let spec = f.first()?.as_array()?;
    let s = |i: usize| spec.get(i).and_then(Value::as_str).unwrap_or_default().to_string();
    let props = f.get(2).cloned().unwrap_or_default();
    let mut m = Monitor {
        name: s(0),
        make: s(1),
        model: prop(&props, "display-name")
            .and_then(Value::as_str)
            .filter(|_| s(2).is_empty() || s(2).starts_with("0x"))
            .map_or_else(|| s(2), str::to_string),
        serial: s(3),
        backend: "drm".into(),
        ..Default::default()
    };
    if m.make == "unknown" {
        m.make.clear();
    }
    m.description = format!("{} {} {}", m.make, m.model, m.serial).trim().to_string();
    if prop(&props, "is-builtin").and_then(Value::as_bool) == Some(true) && !is_internal_name(&m.name) {
        m.model.clear();
    }
    let mut current = None;
    for mode in f.get(1).and_then(Value::as_array).into_iter().flatten() {
        let Some(mf) = mode.as_array() else { continue };
        let n = |i: usize| mf.get(i).and_then(Value::as_f64).unwrap_or_default();
        let md = Mode { w: n(1) as u32, h: n(2) as u32, hz: n(3) };
        if md.w == 0 || md.h == 0 {
            continue;
        }
        let id = mf.first().and_then(Value::as_str).unwrap_or_default().to_string();
        let scales: Vec<f64> = mf.get(5).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
        let mprops = mf.get(6).cloned().unwrap_or_default();
        if prop(&mprops, "is-current").and_then(Value::as_bool) == Some(true) {
            current = Some(md);
        }
        if !m.modes.iter().any(|o| o.same(&md)) {
            m.modes.push(md);
            m.mode_ids.push((md, id));
            m.mode_scales.push((md, scales));
        }
    }
    m.mode = current.or_else(|| m.modes.first().copied()).unwrap_or_default();
    super::edid::fill(&mut m);
    Some(m)
}

/// The nearest scale Mutter takes for this mode. Mutter refuses others.
fn fit_scale(m: &Monitor, mode: &Mode, want: f64) -> f64 {
    match m.scales_for(mode) {
        Some(list) if !list.is_empty() => list.iter().copied().min_by(|a, b| (a - want).abs().total_cmp(&(b - want).abs())).unwrap_or(want),
        _ => want,
    }
}

/// Builds the busctl arguments for ApplyMonitorsConfig. Screens that are off are left out.
pub fn apply_args(state: &State, setups: &[(String, Setup)], method: u32) -> Result<Vec<String>, String> {
    let find = |n: &str| state.monitors.iter().find(|m| m.name == n);
    let placed: Vec<&(String, Setup)> = setups.iter().filter(|(_, s)| s.placed()).collect();
    if placed.is_empty() {
        return Err("At least one screen must stay on.".into());
    }
    // GNOME needs one primary screen: keep the one it had, or take the first.
    let primary = placed
        .iter()
        .find(|(n, _)| find(n).is_some_and(|m| m.primary))
        .or_else(|| placed.first())
        .map(|(n, _)| n.clone())
        .unwrap_or_default();
    let mut a = vec![APPLY_SIG.to_string(), state.serial.to_string(), method.to_string(), placed.len().to_string()];
    for (name, s) in &placed {
        let m = find(name).ok_or_else(|| format!("{name} was unplugged. Check the layout again."))?;
        let mirrors: Vec<&(String, Setup)> = setups.iter().filter(|(_, o)| o.on && o.mirror.as_deref() == Some(name.as_str())).collect();
        a.push(s.x.to_string());
        a.push(s.y.to_string());
        a.push(format!("{}", fit_scale(m, &s.mode, s.scale)));
        a.push((s.transform & 7).to_string());
        a.push((*name == primary).to_string());
        a.push((1 + mirrors.len()).to_string());
        for (n, ms) in std::iter::once(&(name.clone(), s.clone())).chain(mirrors.iter().copied()) {
            let mon = find(n).ok_or_else(|| format!("{n} was unplugged. Check the layout again."))?;
            // A mirror shows the lead's picture, so it runs the lead's resolution.
            let want = if n == name { ms.mode } else { Mode { w: s.mode.w, h: s.mode.h, hz: ms.mode.hz } };
            let id = mon.mode_id(&want).ok_or_else(|| format!("{n} has no {}x{} mode", want.w, want.h))?;
            a.extend([n.clone(), id.to_string(), "0".into()]);
        }
        a.push("0".into());
    }
    a.push("0".into());
    Ok(a)
}

pub fn apply(setups: &[(String, Setup)], method: u32) -> Result<(), String> {
    let state = state()?;
    let args = apply_args(&state, setups, method)?;
    call("ApplyMonitorsConfig", &args).map(|_| ())
}

/// Saves what runs now. Mutter writes monitors.xml, and GNOME Shell asks whether to keep it.
pub fn save() -> Result<(), String> {
    let state = state()?;
    let setups: Vec<(String, Setup)> = state.monitors.iter().map(|m| (m.name.clone(), Setup::of(m))).collect();
    let args = apply_args(&state, &setups, PERSISTENT)?;
    call("ApplyMonitorsConfig", &args).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{"type":"ua((ssss)a(siiddada{sv})a{sv})a(iiduba(ssss)a{sv})a{sv}","data":[7,
      [[["eDP-1","BOE","0x0bca","0x00000000"],
        [["1920x1200@59.950",1920,1200,59.95,1.0,[1.0,1.25,1.5,1.75,2.0],{"is-current":{"type":"b","data":true},"is-preferred":{"type":"b","data":true}}]],
        {"is-builtin":{"type":"b","data":true},"display-name":{"type":"s","data":"Built-in display"}}],
       [["DP-3","DEL","DELL S2725DC","1SNKPC4"],
        [["2560x1440@143.973",2560,1440,143.973,1.0,[1.0,1.25,1.5,2.0],{"is-current":{"type":"b","data":true}}],
         ["2560x1440@59.951",2560,1440,59.951,1.0,[1.0,1.25,1.5,2.0],{}],
         ["1920x1080@60.000",1920,1080,60.0,1.0,[1.0,1.25,1.5],{}]],
        {"is-builtin":{"type":"b","data":false},"display-name":{"type":"s","data":"Dell 27\""}}],
       [["HDMI-1","GSM","LG HDR 4K","ABC"],
        [["1920x1080@60.000",1920,1080,60.0,1.0,[1.0],{}]],{}]],
      [[0,0,1.25,0,false,[["eDP-1","BOE","0x0bca","0x00000000"]],{}],
       [1536,0,1.0,0,true,[["DP-3","DEL","DELL S2725DC","1SNKPC4"]],{}]],
      {"layout-mode":{"type":"u","data":1}}]}"#;

    #[test]
    fn reads_mutter_state() {
        let s = parse_state(SAMPLE).unwrap();
        assert_eq!(s.serial, 7);
        assert_eq!(s.monitors.len(), 3);
        let dell = &s.monitors[1];
        assert_eq!((dell.x, dell.y, dell.primary), (1536, 0, true));
        assert_eq!(dell.mode.key(), "2560x1440@143.97");
        assert_eq!(dell.mode_id(&Mode { w: 2560, h: 1440, hz: 59.951 }), Some("2560x1440@59.951"));
        assert_eq!(dell.label(), "DELL S2725DC");
        assert!(s.monitors[2].disabled);
        assert_eq!(s.monitors[0].scale, 1.25);
        assert!(!s.monitors[0].disabled && s.monitors[0].internal());
    }

    #[test]
    fn writes_apply_args() {
        let s = parse_state(SAMPLE).unwrap();
        let mut setups: Vec<(String, Setup)> = s.monitors.iter().map(|m| (m.name.clone(), Setup::of(m))).collect();
        setups[0].1.scale = 1.3;
        let a = apply_args(&s, &setups, TEMPORARY).unwrap();
        assert_eq!(
            a.join(" "),
            "uua(iiduba(ssa{sv}))a{sv} 7 1 2 0 0 1.25 0 false 1 eDP-1 1920x1200@59.950 0 0 \
             1536 0 1 0 true 1 DP-3 2560x1440@143.973 0 0 0"
        );
        setups[2].1.on = true;
        setups[2].1.mirror = Some("DP-3".into());
        assert_eq!(apply_args(&s, &setups, TEMPORARY).unwrap_err(), "HDMI-1 has no 2560x1440 mode");
    }
}
