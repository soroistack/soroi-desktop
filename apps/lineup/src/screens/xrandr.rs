//! X11 desktops (Xfce, Cinnamon, MATE and others): xrandr reads and sets the screens.
//! X11 has no per-screen scale here, so Lineup keeps every screen at 100%.

use super::run::{run, run_owned};
use crate::hypr::model::{Mode, Monitor};
use crate::layout::Setup;

pub fn monitors() -> Result<Vec<Monitor>, String> {
    Ok(parse(&run("xrandr", &["--query"])?))
}

fn rotation(word: &str) -> Option<u8> {
    Some(match word {
        "normal" => 0,
        "left" => 1,
        "inverted" => 2,
        "right" => 3,
        _ => return None,
    })
}

fn rotation_name(t: u8) -> &'static str {
    match t & 3 {
        1 => "left",
        2 => "inverted",
        3 => "right",
        _ => "normal",
    }
}

/// Parses `xrandr --query`. A screen line is followed by its mode lines; `*` marks the current rate.
pub fn parse(out: &str) -> Vec<Monitor> {
    let mut list: Vec<Monitor> = Vec::new();
    let mut take_modes = false;
    for line in out.lines() {
        if !line.starts_with(char::is_whitespace) {
            take_modes = false;
            let f: Vec<&str> = line.split_whitespace().collect();
            if f.get(1) != Some(&"connected") {
                continue;
            }
            take_modes = true;
            let mut m = Monitor { name: f[0].to_string(), disabled: true, scale: 1.0, backend: "drm".into(), ..Default::default() };
            let mut i = 2;
            if f.get(i) == Some(&"primary") {
                m.primary = true;
                m.focused = true;
                i += 1;
            }
            // "2560x1440+1920+0" means the screen is on.
            if let Some(geo) = f.get(i).filter(|g| g.contains('+'))
                && let Some((size, rest)) = geo.split_once('+')
                && let Some((x, y)) = rest.split_once('+')
            {
                m.disabled = false;
                m.x = x.parse().unwrap_or(0);
                m.y = y.parse().unwrap_or(0);
                let _ = size;
                i += 1;
                if let Some(r) = f.get(i).and_then(|w| rotation(w)) {
                    m.transform = r;
                }
            }
            if let Some(at) = f.iter().position(|w| w.ends_with("mm") && *w != "mm")
                && let Some(h) = f.get(at + 2)
            {
                m.phys_mm = (f[at].trim_end_matches("mm").parse().unwrap_or(0), h.trim_end_matches("mm").parse().unwrap_or(0));
            }
            list.push(m);
            continue;
        }
        let Some(m) = list.last_mut().filter(|_| take_modes) else { continue };
        let mut f = line.split_whitespace();
        let Some((w, h)) = f.next().and_then(|r| r.trim_end_matches('i').split_once('x')) else { continue };
        let (Ok(w), Ok(h)) = (w.parse::<u32>(), h.parse::<u32>()) else { continue };
        for rate in f {
            let current = rate.contains('*');
            let Ok(hz) = rate.trim_end_matches(['*', '+']).parse::<f64>() else { continue };
            let mode = Mode { w, h, hz };
            if current && !m.disabled {
                m.mode = mode;
            }
            if !m.modes.iter().any(|o| o.same(&mode)) {
                m.modes.push(mode);
            }
        }
    }
    for m in &mut list {
        if m.mode.w == 0 {
            m.mode = m.modes.first().copied().unwrap_or_default();
        }
        super::edid::fill(m);
    }
    list
}

pub fn args(setups: &[(String, Setup)]) -> Vec<String> {
    let mut on = Vec::new();
    let mut off = Vec::new();
    for (n, s) in setups {
        if !s.on {
            off.extend(["--output".to_string(), n.clone(), "--off".into()]);
            continue;
        }
        on.extend(["--output".to_string(), n.clone(), "--mode".into(), format!("{}x{}", s.mode.w, s.mode.h), "--rate".into()]);
        on.push(format!("{:.2}", s.mode.hz));
        on.extend(["--rotate".to_string(), rotation_name(s.transform).into()]);
        match &s.mirror {
            Some(t) => on.extend(["--same-as".to_string(), t.clone()]),
            None => on.extend(["--pos".to_string(), format!("{}x{}", s.x, s.y)]),
        }
    }
    on.extend(off);
    on
}

pub fn apply(setups: &[(String, Setup)]) -> Result<(), String> {
    run_owned("xrandr", &args(setups)).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "Screen 0: minimum 320 x 200, current 4480 x 1440, maximum 16384 x 16384
eDP-1 connected primary 1920x1200+0+0 (normal left inverted right x axis y axis) 290mm x 180mm
   1920x1200     59.95*+  47.98
   1600x1200     59.95
DP-1 connected 1440x2560+1920+0 left (normal left inverted right x axis y axis) 600mm x 340mm
   2560x1440     59.95 +  143.97*
   1920x1080     60.00
HDMI-1 connected (normal left inverted right x axis y axis)
   1920x1080     60.00 +
HDMI-2 disconnected (normal left inverted right x axis y axis)
";

    #[test]
    fn reads_xrandr() {
        let ms = parse(SAMPLE);
        assert_eq!(ms.len(), 3);
        assert!(ms[0].primary && !ms[0].disabled);
        assert_eq!(ms[0].mode.key(), "1920x1200@59.95");
        assert_eq!((ms[1].x, ms[1].transform, ms[1].mode.key()), (1920, 1, "2560x1440@143.97".to_string()));
        assert_eq!(ms[1].phys_mm, (600, 340));
        assert!(ms[2].disabled);
        assert_eq!(ms[2].mode.key(), "1920x1080@60.00");
        let mut s = Setup::of(&ms[1]);
        s.transform = 0;
        assert_eq!(
            args(&[("DP-1".into(), s), ("HDMI-1".into(), Setup::of(&ms[2]))]).join(" "),
            "--output DP-1 --mode 2560x1440 --rate 143.97 --rotate normal --pos 1920x0 --output HDMI-1 --off"
        );
    }
}
