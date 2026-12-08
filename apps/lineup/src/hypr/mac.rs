//! macOS: screens come from CoreGraphics, and one display configuration applies a whole layout.
//! A mode's size is in pixels and its scale is pixels per point, so positions are in points,
//! as Hyprland's are in logical pixels. macOS has no public call to turn a screen off or rotate it.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use super::model::Mode;

/// One CoreGraphics mode: its pixel size, refresh rate and scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CgMode {
    pub mode: Mode,
    pub scale: f64,
}

/// The mode with this pixel size and rate whose scale is closest to the wanted one.
pub fn pick(modes: &[CgMode], want: &Mode, scale: f64) -> Option<usize> {
    let close = |m: &CgMode| (m.scale - scale).abs();
    let best = |pred: &dyn Fn(&CgMode) -> bool| {
        modes.iter().enumerate().filter(|(_, m)| pred(m)).min_by(|a, b| close(a.1).total_cmp(&close(b.1))).map(|(i, _)| i)
    };
    best(&|m| m.mode.same(want)).or_else(|| best(&|m| m.mode.same_res(want)))
}

/// One entry per pixel size and rate, biggest first. The scale is set apart in Lineup.
pub fn unique_modes(modes: &[CgMode]) -> Vec<Mode> {
    let mut out: Vec<Mode> = Vec::new();
    for m in modes {
        if !out.iter().any(|o| o.same(&m.mode)) {
            out.push(m.mode);
        }
    }
    out.sort_by(|a, b| (b.w * b.h).cmp(&(a.w * a.h)).then(b.hz.total_cmp(&a.hz)));
    out
}

#[cfg(target_os = "macos")]
pub use live::{apply, listen_never, monitors, save};

#[cfg(target_os = "macos")]
mod live {
    use std::ffi::c_void;

    use super::*;
    use crate::hypr::model::Monitor;
    use crate::layout::Setup;

    type Id = u32;
    type Ref = *const c_void;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Point {
        x: f64,
        y: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Size {
        w: f64,
        h: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Rect {
        origin: Point,
        size: Size,
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGGetOnlineDisplayList(max: u32, ids: *mut Id, count: *mut u32) -> i32;
        fn CGDisplayBounds(id: Id) -> Rect;
        fn CGDisplayIsBuiltin(id: Id) -> u32;
        fn CGDisplayIsMain(id: Id) -> u32;
        fn CGDisplayIsActive(id: Id) -> u32;
        fn CGDisplayMirrorsDisplay(id: Id) -> Id;
        fn CGDisplayVendorNumber(id: Id) -> u32;
        fn CGDisplayModelNumber(id: Id) -> u32;
        fn CGDisplaySerialNumber(id: Id) -> u32;
        fn CGDisplayScreenSize(id: Id) -> Size;
        fn CGDisplayRotation(id: Id) -> f64;
        fn CGDisplayCopyDisplayMode(id: Id) -> Ref;
        fn CGDisplayCopyAllDisplayModes(id: Id, options: Ref) -> Ref;
        fn CGDisplayModeGetWidth(m: Ref) -> usize;
        fn CGDisplayModeGetPixelWidth(m: Ref) -> usize;
        fn CGDisplayModeGetPixelHeight(m: Ref) -> usize;
        fn CGDisplayModeGetRefreshRate(m: Ref) -> f64;
        fn CGDisplayModeIsUsableForDesktopGUI(m: Ref) -> u8;
        fn CGDisplayModeRelease(m: Ref);
        fn CGBeginDisplayConfiguration(config: *mut Ref) -> i32;
        fn CGConfigureDisplayOrigin(config: Ref, id: Id, x: i32, y: i32) -> i32;
        fn CGConfigureDisplayWithDisplayMode(config: Ref, id: Id, mode: Ref, options: Ref) -> i32;
        fn CGConfigureDisplayMirrorOfDisplay(config: Ref, id: Id, master: Id) -> i32;
        fn CGCompleteDisplayConfiguration(config: Ref, option: u32) -> i32;
        fn CGCancelDisplayConfiguration(config: Ref) -> i32;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFArrayGetCount(a: Ref) -> isize;
        fn CFArrayGetValueAtIndex(a: Ref, i: isize) -> Ref;
        fn CFRelease(cf: Ref);
    }

    const FOR_SESSION: u32 = 1;
    const PERMANENTLY: u32 = 2;

    /// Lineup names screens by their display ID, so a name stays the same while the screen is plugged in.
    fn name_of(id: Id) -> String {
        if unsafe { CGDisplayIsBuiltin(id) } != 0 { format!("Built-in-{id}") } else { format!("Display-{id}") }
    }

    fn id_of(name: &str) -> Option<Id> {
        name.rsplit('-').next()?.parse().ok()
    }

    fn cg_mode(m: Ref) -> CgMode {
        // SAFETY: m is a valid CGDisplayModeRef for the length of this call.
        unsafe {
            let pw = CGDisplayModeGetPixelWidth(m);
            let w = CGDisplayModeGetWidth(m).max(1);
            let hz = CGDisplayModeGetRefreshRate(m);
            CgMode {
                mode: Mode { w: pw as u32, h: CGDisplayModeGetPixelHeight(m) as u32, hz: if hz > 0.0 { hz } else { 60.0 } },
                scale: pw as f64 / w as f64,
            }
        }
    }

    /// Calls `f` with every desktop mode of the display, then releases the list.
    fn with_modes<T>(id: Id, f: impl FnOnce(&[(Ref, CgMode)]) -> T) -> T {
        // SAFETY: the array and its modes stay alive until the CFRelease at the end.
        unsafe {
            let arr = CGDisplayCopyAllDisplayModes(id, std::ptr::null());
            let mut v = Vec::new();
            if !arr.is_null() {
                for i in 0..CFArrayGetCount(arr) {
                    let m = CFArrayGetValueAtIndex(arr, i);
                    if CGDisplayModeIsUsableForDesktopGUI(m) != 0 {
                        v.push((m, cg_mode(m)));
                    }
                }
            }
            let out = f(&v);
            if !arr.is_null() {
                CFRelease(arr);
            }
            out
        }
    }

    pub fn monitors() -> Result<Vec<Monitor>, String> {
        let mut ids = [0u32; 32];
        let mut n = 0u32;
        // SAFETY: the buffer holds 32 IDs and the call writes at most that many.
        if unsafe { CGGetOnlineDisplayList(32, ids.as_mut_ptr(), &mut n) } != 0 {
            return Err("CoreGraphics could not list the screens".into());
        }
        let mut out = Vec::new();
        for &id in &ids[..n as usize] {
            // SAFETY: plain getters on a display ID CoreGraphics just gave.
            let (bounds, current, mirror, mm, rot, vendor, model, serial, main, active) = unsafe {
                let m = CGDisplayCopyDisplayMode(id);
                let cur = if m.is_null() { None } else { Some(cg_mode(m)) };
                if !m.is_null() {
                    CGDisplayModeRelease(m);
                }
                (
                    CGDisplayBounds(id),
                    cur,
                    CGDisplayMirrorsDisplay(id),
                    CGDisplayScreenSize(id),
                    CGDisplayRotation(id),
                    CGDisplayVendorNumber(id),
                    CGDisplayModelNumber(id),
                    CGDisplaySerialNumber(id),
                    CGDisplayIsMain(id) != 0,
                    CGDisplayIsActive(id) != 0,
                )
            };
            let cur = current.unwrap_or(CgMode { mode: Mode { w: bounds.size.w as u32, h: bounds.size.h as u32, hz: 60.0 }, scale: 1.0 });
            let modes = with_modes(id, |v| unique_modes(&v.iter().map(|(_, m)| *m).collect::<Vec<_>>()));
            let builtin = unsafe { CGDisplayIsBuiltin(id) } != 0;
            out.push(Monitor {
                name: name_of(id),
                description: String::new(),
                make: if builtin { "Apple".into() } else { format!("0x{vendor:04x}") },
                model: if builtin { String::new() } else { format!("0x{model:04x}") },
                serial: if serial == 0 { String::new() } else { serial.to_string() },
                mode: cur.mode,
                modes,
                x: bounds.origin.x as i32,
                y: bounds.origin.y as i32,
                scale: cur.scale,
                transform: match rot as i32 {
                    90 => 1,
                    180 => 2,
                    270 => 3,
                    _ => 0,
                },
                disabled: !active,
                focused: main,
                dpms: true,
                vrr: false,
                vrr_capable: false,
                hdr: false,
                phys_mm: (mm.w as u32, mm.h as u32),
                workspace: None,
                mirror_of: (mirror != 0).then(|| name_of(mirror)),
                format: String::new(),
                backend: "drm".into(),
                primary: main,
                ..Default::default()
            });
        }
        Ok(out)
    }

    fn configure(setups: &[(String, Setup)], option: u32) -> Result<Vec<String>, String> {
        let mut config: Ref = std::ptr::null();
        // SAFETY: config is filled by Begin and ended by Complete or Cancel on every path below.
        if unsafe { CGBeginDisplayConfiguration(&mut config) } != 0 {
            return Err("CoreGraphics did not start a display change".into());
        }
        let mut notes = Vec::new();
        let mut err = None;
        for (name, s) in setups {
            let Some(id) = id_of(name) else { continue };
            if !s.on {
                notes.push(format!("{name} stays on: macOS turns screens off only when they are unplugged or mirrored"));
                continue;
            }
            if s.transform != 0 && unsafe { CGDisplayRotation(id) } as i32 != i32::from(s.transform) * 90 {
                notes.push(format!("Rotate {name} in System Settings > Displays"));
            }
            let master = s.mirror.as_deref().and_then(id_of).unwrap_or(0);
            let r = unsafe { CGConfigureDisplayMirrorOfDisplay(config, id, master) };
            if r != 0 {
                err = Some(format!("{name}: mirroring failed ({r})"));
                break;
            }
            if master != 0 {
                continue;
            }
            let r = with_modes(id, |v| {
                let cg: Vec<CgMode> = v.iter().map(|(_, m)| *m).collect();
                match pick(&cg, &s.mode, s.scale) {
                    Some(i) => unsafe { CGConfigureDisplayWithDisplayMode(config, id, v[i].0, std::ptr::null()) },
                    None => 0,
                }
            });
            if r == 0 {
                unsafe { CGConfigureDisplayOrigin(config, id, s.x, s.y) };
            } else {
                err = Some(format!("{name}: macOS refused the mode ({r})"));
                break;
            }
        }
        // SAFETY: config came from Begin above and is used once more here.
        unsafe {
            if let Some(e) = err {
                CGCancelDisplayConfiguration(config);
                return Err(e);
            }
            let r = CGCompleteDisplayConfiguration(config, option);
            if r != 0 {
                return Err(format!("macOS did not apply the layout ({r})"));
            }
        }
        Ok(notes)
    }

    /// Applies for this login only, so a bad layout goes away at logout. Save makes it stay.
    pub fn apply(setups: &[(String, Setup)]) -> Result<String, String> {
        configure(setups, FOR_SESSION).map(|n| n.join(", "))
    }

    /// Writes the screens as they are now into the macOS display preferences.
    pub fn save() -> Result<(), String> {
        let live = monitors()?;
        let setups: Vec<(String, Setup)> = live.iter().filter(|m| !m.disabled).map(|m| (m.name.clone(), Setup::of(m))).collect();
        configure(&setups, PERMANENTLY).map(|_| ())
    }

    /// The poll catches plugs. CoreGraphics callbacks need a run loop that the egui thread owns.
    pub fn listen_never() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(w: u32, h: u32, hz: f64, scale: f64) -> CgMode {
        CgMode { mode: Mode { w, h, hz }, scale }
    }

    #[test]
    fn picks_mode_by_scale() {
        let modes = [m(2880, 1800, 60.0, 2.0), m(2880, 1800, 60.0, 1.0), m(1440, 900, 60.0, 1.0)];
        assert_eq!(pick(&modes, &Mode { w: 2880, h: 1800, hz: 60.0 }, 2.0), Some(0));
        assert_eq!(pick(&modes, &Mode { w: 2880, h: 1800, hz: 60.0 }, 1.25), Some(1));
        assert_eq!(pick(&modes, &Mode { w: 1440, h: 900, hz: 120.0 }, 1.0), Some(2));
        assert_eq!(pick(&modes, &Mode { w: 800, h: 600, hz: 60.0 }, 1.0), None);
    }

    #[test]
    fn lists_unique_modes() {
        let modes = [m(1440, 900, 60.0, 1.0), m(2880, 1800, 60.0, 2.0), m(2880, 1800, 60.0, 1.0)];
        let u = unique_modes(&modes);
        assert_eq!(u.len(), 2);
        assert_eq!((u[0].w, u[1].w), (2880, 1440));
    }
}
