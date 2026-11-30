//! Display ports on the graphics cards, from /sys/class/drm. Shows empty ports too.

#[derive(Clone, Debug, PartialEq)]
pub struct Port {
    pub name: String,
    pub connected: bool,
}

impl Port {
    /// "DisplayPort" for DP-2, "HDMI" for HDMI-A-1.
    pub fn kind(&self) -> &'static str {
        let n = self.name.to_ascii_uppercase();
        if n.starts_with("EDP") || n.starts_with("LVDS") || n.starts_with("DSI") {
            "Built-in"
        } else if n.starts_with("DP") {
            "DisplayPort"
        } else if n.starts_with("HDMI") {
            "HDMI"
        } else if n.starts_with("DVI") {
            "DVI"
        } else if n.starts_with("VGA") {
            "VGA"
        } else if n.starts_with("USB") {
            "USB-C"
        } else {
            "Port"
        }
    }
}

pub fn scan() -> Vec<Port> {
    let Ok(dir) = std::fs::read_dir("/sys/class/drm") else { return Vec::new() };
    let mut out: Vec<Port> = dir
        .flatten()
        .filter_map(|e| {
            let file = e.file_name().to_string_lossy().to_string();
            let (card, name) = file.split_once('-')?;
            if !card.starts_with("card") || name.starts_with("Writeback") {
                return None;
            }
            let status = std::fs::read_to_string(e.path().join("status")).ok()?;
            Some(Port { name: name.to_string(), connected: status.trim() == "connected" })
        })
        .collect();
    out.sort_by_key(|p| natural(&p.name));
    out.dedup_by(|a, b| a.name == b.name);
    out
}

/// Sorts eDP first, then DP-1 before DP-10.
fn natural(name: &str) -> (bool, String, u32) {
    let (head, num) = name.rsplit_once('-').unwrap_or((name, "0"));
    (!head.to_ascii_uppercase().starts_with("EDP"), head.to_string(), num.parse().unwrap_or(0))
}
