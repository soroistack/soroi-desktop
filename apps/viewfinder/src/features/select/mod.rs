//! The first stage: a frozen picture of the monitor, where the user picks an area and what to do with it.

mod overlay;

use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};

use eframe::egui;

use crate::cli::Options;
use crate::features::trim::playable_width;
use crate::image::{Image, PxRect};
use crate::launch::{self, OVERLAY};
use crate::platform::{clipboard, hypr, notify, paths, pidfile};

/// What to do once the overlay window is gone. Work runs after the window closes,
/// so a slow PNG save never shows a stuck overlay and a recording never shows the overlay.
#[derive(Clone, Debug, PartialEq)]
pub enum Pending {
    Edit(PxRect),
    Copy(PxRect),
    /// Area in logical pixels, relative to the monitor.
    Record {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    },
}

pub fn run(opts: Options) -> Result<(), String> {
    pidfile::write(OVERLAY, std::process::id());
    let result = run_overlay(opts);
    pidfile::remove(OVERLAY);
    result
}

fn run_overlay(opts: Options) -> Result<(), String> {
    let mon = match &opts.monitor {
        Some(name) => hypr::monitor_named(name),
        None if hypr::running() => hypr::focused_monitor(),
        None => None,
    };
    let frozen = match &opts.frozen {
        Some(path) => Image::load_png(path)?,
        None => capture(mon.as_ref().map(|m| m.name.as_str()))?,
    };
    let windows = match (&mon, opts.frozen.is_some()) {
        (Some(m), false) => hypr::windows(m),
        _ => Vec::new(),
    };
    let pending: Arc<Mutex<Option<Pending>>> = Arc::default();
    let test = opts.screenshot.is_some();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Viewfinder")
        .with_app_id("viewfinder-select")
        .with_decorations(false)
        .with_fullscreen(!test);
    // The first frame can come before Hyprland sends the fullscreen size.
    // At the default size, that frame shows a small picture over garbage for one frame.
    if let Some(m) = mon.as_ref().filter(|_| !test) {
        viewport = viewport.with_inner_size([m.w, m.h]);
    }
    let image = Arc::new(frozen);
    let app_image = image.clone();
    let slot = pending.clone();
    let app_opts = opts.clone();
    eframe::run_native(
        "Viewfinder",
        crate::shell::native_options(viewport, test),
        Box::new(move |cc| {
            Ok(Box::new(overlay::Overlay::new(
                &cc.egui_ctx,
                app_opts,
                app_image,
                windows,
                slot,
            )))
        }),
    )
    .map_err(|e| e.to_string())?;

    let action = pending.lock().ok().and_then(|mut p| p.take());
    match action {
        None => Ok(()),
        Some(Pending::Copy(r)) => copy(&image.crop(r)),
        Some(Pending::Edit(r)) => edit(&image.crop(r), mon.as_ref(), &opts),
        Some(Pending::Record { x, y, w, h }) => record(mon.as_ref(), x, y, w, h, &opts),
    }
}

/// `viewfinder shot`: the whole screen, or one monitor, as a PNG file.
pub fn shot(path: &Path, output: Option<&str>) -> Result<(), String> {
    if cfg!(target_os = "macos") {
        let status = Command::new("screencapture").arg("-x").arg(path).status().map_err(|e| format!("screencapture: {e}"))?;
        return if status.success() { Ok(()) } else { Err("screencapture failed".into()) };
    }
    capture(output)?.save_png(path).map(drop)
}

/// Grabs one monitor, or every monitor when `output` is None.
fn capture(output: Option<&str>) -> Result<Image, String> {
    let mut cmd = Command::new("grim");
    cmd.args(["-t", "ppm"]);
    if let Some(o) = output {
        cmd.args(["-o", o]);
    }
    let out = cmd.arg("-").output().map_err(|e| format!("grim: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "grim: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Image::from_ppm(&out.stdout)
}

fn copy(img: &Image) -> Result<(), String> {
    let path = paths::new_screenshot();
    let png = img.save_png(&path)?;
    clipboard::copy_png(&png)?;
    notify::send(
        "Screenshot copied",
        &format!("Saved to {}", paths::tilde(&path)),
    );
    Ok(())
}

fn edit(img: &Image, mon: Option<&hypr::Monitor>, opts: &Options) -> Result<(), String> {
    let path = paths::runtime().join(format!("{}-{}.png", paths::timestamp(), std::process::id()));
    img.save_png(&path)?;
    let scale = mon.map(|m| m.scale).unwrap_or(1.0);
    let mut args = vec![
        "edit".to_string(),
        path.display().to_string(),
        "--fresh".into(),
    ];
    args.extend(opts.passed_on());
    // Room for the tool bar and the margins around the picture.
    launch::open_window(
        &args,
        (img.w as f32 / scale + 64.0).max(1000.0),
        img.h as f32 / scale + 150.0,
    )
}

fn record(
    mon: Option<&hypr::Monitor>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    opts: &Options,
) -> Result<(), String> {
    let (ox, oy) = mon.map(|m| (m.x, m.y)).unwrap_or((0, 0));
    let scale = mon.map(|m| m.scale).unwrap_or(1.0);
    // H.264 needs an even width and height. Some players and chat apps reject odd sizes.
    let even = |v: f32| ((v.round() as i32) / 2 * 2).max(2);
    let max = mon.map(|m| m.w).unwrap_or(f32::MAX);
    let (x, w) = playable_width(x * scale, w * scale, max * scale);
    let (x, w) = (x / scale, w / scale);
    let geometry = format!(
        "{},{} {}x{}",
        ox + x.round() as i32,
        oy + y.round() as i32,
        w.round() as i32,
        even(h)
    );
    let mut args = vec!["record".to_string(), geometry];
    args.extend(opts.passed_on());
    launch::spawn_detached(&launch::self_argv(&args))
}
