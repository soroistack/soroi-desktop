use serde_json::Value;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mode {
    pub w: u32,
    pub h: u32,
    pub hz: f64,
}

impl Mode {
    /// The mode string for `hl.monitor`, like the old arranger wrote it: `2560x1440@143.97`.
    pub fn key(&self) -> String {
        format!("{}x{}@{:.2}", self.w, self.h, self.hz)
    }

    /// Parses `1920x1200@59.95Hz` from `availableModes`.
    pub fn parse(s: &str) -> Option<Mode> {
        let s = s.trim().trim_end_matches("Hz").trim_end_matches("hz");
        let (res, hz) = s.split_once('@')?;
        let (w, h) = res.split_once('x')?;
        let m = Mode { w: w.trim().parse().ok()?, h: h.trim().parse().ok()?, hz: hz.trim().parse().ok()? };
        (m.w > 0 && m.h > 0 && m.hz > 0.0).then_some(m)
    }

    pub fn same_res(&self, o: &Mode) -> bool {
        self.w == o.w && self.h == o.h
    }

    /// Two refresh rates within 0.01 Hz count as one. Hyprland rounds them differently in places.
    pub fn same(&self, o: &Mode) -> bool {
        self.same_res(o) && (self.hz - o.hz).abs() < 0.01
    }
}

/// "143.97" or "60". Trailing zeros go.
pub fn hz_label(hz: f64) -> String {
    let s = format!("{hz:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Monitor {
    pub name: String,
    pub description: String,
    pub make: String,
    pub model: String,
    pub serial: String,
    pub mode: Mode,
    pub modes: Vec<Mode>,
    pub x: i32,
    pub y: i32,
    pub scale: f64,
    pub transform: u8,
    pub disabled: bool,
    pub focused: bool,
    pub dpms: bool,
    pub vrr: bool,
    pub vrr_capable: bool,
    pub hdr: bool,
    pub phys_mm: (u32, u32),
    pub workspace: Option<String>,
    pub mirror_of: Option<String>,
    pub format: String,
    pub backend: String,
    /// The desktop's own mode names. GNOME and KDE set a mode by its name.
    pub mode_ids: Vec<(Mode, String)>,
    /// Scales GNOME takes for each mode. Empty means Lineup's own list.
    pub mode_scales: Vec<(Mode, Vec<f64>)>,
    /// The screen GNOME and X11 show the top bar and new windows on.
    pub primary: bool,
}

impl Monitor {
    pub fn from_json(v: &Value) -> Option<Monitor> {
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        let n = |k: &str| v.get(k).and_then(Value::as_f64).unwrap_or_default();
        let b = |k: &str| v.get(k).and_then(Value::as_bool).unwrap_or_default();
        let hw = v.get("hardwareDetails");
        let hwb = |k: &str| hw.and_then(|h| h.get(k)).and_then(Value::as_bool).unwrap_or_default();
        let mode = Mode { w: n("width") as u32, h: n("height") as u32, hz: n("refreshRate") };
        let mut modes: Vec<Mode> = v
            .get("availableModes")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).filter_map(Mode::parse).collect())
            .unwrap_or_default();
        if !modes.iter().any(|m| m.same(&mode)) && mode.w > 0 {
            modes.push(mode);
        }
        let ws = v.get("activeWorkspace").and_then(|w| w.get("name")).and_then(Value::as_str).filter(|s| !s.is_empty());
        let mirror = s("mirrorOf");
        Some(Monitor {
            name: v.get("name")?.as_str()?.to_string(),
            description: s("description"),
            make: s("make"),
            model: s("model"),
            serial: s("serial"),
            mode,
            modes,
            x: n("x") as i32,
            y: n("y") as i32,
            scale: if n("scale") > 0.0 { n("scale") } else { 1.0 },
            transform: (n("transform") as u8) & 7,
            disabled: b("disabled"),
            focused: b("focused"),
            dpms: b("dpmsStatus"),
            vrr: b("vrr"),
            vrr_capable: hwb("vrrCapable"),
            hdr: hwb("hdr"),
            phys_mm: (n("physicalWidth") as u32, n("physicalHeight") as u32),
            workspace: ws.map(str::to_string),
            mirror_of: (!mirror.is_empty() && mirror != "none").then_some(mirror),
            format: s("currentFormat"),
            backend: hw.and_then(|h| h.get("backend")).and_then(Value::as_str).unwrap_or("drm").to_string(),
            ..Default::default()
        })
    }

    /// Headless and nested outputs are test or virtual screens. Lineup hides them and never saves them.
    pub fn is_real(&self) -> bool {
        self.backend == "drm" && !self.name.starts_with("HEADLESS")
    }

    pub fn internal(&self) -> bool {
        is_internal_name(&self.name)
    }

    /// A short name for people: the model, or "Built-in display".
    pub fn label(&self) -> String {
        if self.internal() {
            return "Built-in display".into();
        }
        let model = self.model.trim();
        if model.is_empty() || model.starts_with("0x") {
            return if self.make.is_empty() { self.name.clone() } else { format!("{} display", self.make) };
        }
        // EDID models often repeat the make ("DELL S2725DC", "BenQ GW2480"). Two words are enough alone.
        if model.split_whitespace().count() > 1 {
            return model.to_string();
        }
        let first = self.make.split_whitespace().next().unwrap_or_default().trim_end_matches('.');
        if !first.is_empty() && model.to_lowercase().starts_with(&first.to_lowercase()) {
            return model.to_string();
        }
        if first.is_empty() { model.to_string() } else { format!("{first} {model}") }
    }

    pub fn diagonal_in(&self) -> Option<f64> {
        let (w, h) = self.phys_mm;
        (w > 0 && h > 0).then(|| ((w * w + h * h) as f64).sqrt() / 25.4)
    }

    pub fn ppi(&self) -> Option<f64> {
        let d = self.diagonal_in()?;
        let px = ((self.mode.w * self.mode.w + self.mode.h * self.mode.h) as f64).sqrt();
        Some(px / d)
    }

    /// Resolutions, largest first, without duplicates.
    pub fn resolutions(&self) -> Vec<(u32, u32)> {
        let mut out: Vec<(u32, u32)> = Vec::new();
        for m in &self.modes {
            if !out.contains(&(m.w, m.h)) {
                out.push((m.w, m.h));
            }
        }
        out.sort_by_key(|&(w, h)| std::cmp::Reverse((w as u64 * h as u64, w)));
        out
    }

    /// Refresh rates for one resolution, fastest first.
    pub fn rates(&self, w: u32, h: u32) -> Vec<Mode> {
        let mut out: Vec<Mode> = Vec::new();
        for m in self.modes.iter().filter(|m| m.w == w && m.h == h) {
            if !out.iter().any(|o| o.same(m)) {
                out.push(*m);
            }
        }
        out.sort_by(|a, b| b.hz.total_cmp(&a.hz));
        out
    }

    /// The largest resolution at its fastest refresh rate.
    pub fn mode_id(&self, mode: &Mode) -> Option<&str> {
        let find = |p: &dyn Fn(&Mode) -> bool| self.mode_ids.iter().find(|(m, _)| p(m)).map(|(_, id)| id.as_str());
        find(&|m| m.same(mode)).or_else(|| find(&|m| m.same_res(mode)))
    }

    /// Scales this mode takes, when the desktop limits them.
    pub fn scales_for(&self, mode: &Mode) -> Option<&[f64]> {
        self.mode_scales.iter().find(|(m, _)| m.same(mode)).map(|(_, s)| s.as_slice())
    }

    pub fn best_mode(&self) -> Mode {
        self.resolutions().first().and_then(|&(w, h)| self.rates(w, h).first().copied()).unwrap_or(self.mode)
    }
}

pub fn is_internal_name(name: &str) -> bool {
    let n = name.trim().to_ascii_uppercase();
    n.starts_with("EDP") || n.starts_with("LVDS") || n.starts_with("DSI") || n.starts_with("BUILT-IN")
}

pub fn parse_monitors(json: &str) -> Result<Vec<Monitor>, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("hyprctl gave bad JSON: {e}"))?;
    let arr = v.as_array().ok_or("hyprctl gave no monitor list")?;
    Ok(arr.iter().filter_map(Monitor::from_json).filter(Monitor::is_real).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"[{"id":0,"name":"eDP-1","description":"LG Display 0x06CE","make":"LG Display","model":"0x06CE","serial":"",
        "width":1920,"height":1200,"physicalWidth":290,"physicalHeight":180,"refreshRate":59.95,"x":0,"y":0,
        "activeWorkspace":{"name":""},"scale":1,"transform":0,"focused":false,"dpmsStatus":true,"vrr":false,
        "disabled":true,"currentFormat":"XRGB8888","mirrorOf":"none","availableModes":["1920x1200@59.95Hz"],
        "hardwareDetails":{"backend":"drm","hdr":false,"vrrCapable":true}},
      {"id":1,"name":"DP-3","description":"Dell Inc. DELL S2725DC 1SNKPC4","make":"Dell Inc.","model":"DELL S2725DC","serial":"1SNKPC4",
        "width":2560,"height":1440,"physicalWidth":600,"physicalHeight":340,"refreshRate":143.97301,"x":2560,"y":0,
        "activeWorkspace":{"id":2,"name":"2"},"scale":1,"transform":0,"focused":true,"dpmsStatus":true,"vrr":false,
        "disabled":false,"currentFormat":"XRGB8888","mirrorOf":"none",
        "availableModes":["2560x1440@59.95Hz","2560x1440@143.97Hz","1920x1080@60.00Hz"],
        "hardwareDetails":{"backend":"drm","hdr":false,"vrrCapable":true}},
      {"id":2,"name":"hidden-tests","description":"","make":"headless","model":"headless","width":1920,"height":1080,
        "refreshRate":60,"x":9000,"y":0,"scale":1,"transform":0,"disabled":false,"hardwareDetails":{"backend":"headless"}}]"#;

    #[test]
    fn parses_hyprctl_and_skips_headless() {
        let ms = parse_monitors(SAMPLE).unwrap();
        assert_eq!(ms.len(), 2);
        let dell = &ms[1];
        assert_eq!(dell.label(), "DELL S2725DC");
        assert_eq!(dell.mode.key(), "2560x1440@143.97");
        assert_eq!(dell.best_mode().key(), "2560x1440@143.97");
        assert_eq!(dell.resolutions(), vec![(2560, 1440), (1920, 1080)]);
        assert_eq!(dell.workspace.as_deref(), Some("2"));
        assert_eq!(ms[0].label(), "Built-in display");
        assert!(ms[0].disabled && ms[0].workspace.is_none());
        assert!((dell.diagonal_in().unwrap() - 27.2).abs() < 0.1);
    }

    #[test]
    fn hz_labels() {
        assert_eq!(hz_label(60.0), "60");
        assert_eq!(hz_label(143.97301), "143.97");
        assert_eq!(hz_label(59.95), "59.95");
    }
}
