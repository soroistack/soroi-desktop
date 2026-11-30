//! The video trimmer: cut the start and end, crop the picture, save and copy.

mod export;
mod media;
mod trimmer;

pub use export::playable_width;

use std::path::PathBuf;

use eframe::egui;

use crate::cli::Options;
use crate::platform::files;

pub fn run(path: PathBuf, opts: Options) -> Result<(), String> {
    let new_recording = (opts.fresh && opts.screenshot.is_none()).then(|| path.clone());
    let shown = open(path, opts);
    // A new recording is done when its window closes, saved or not. The trimmer saves it in place.
    match new_recording.filter(|p| p.exists()) {
        Some(p) => shown.and(files::reveal(&p)),
        None => shown,
    }
}

fn open(path: PathBuf, opts: Options) -> Result<(), String> {
    let info = media::probe(&path)?;
    let test = opts.screenshot.is_some();
    let size = [
        (info.w as f32 + 64.0).clamp(900.0, 1600.0),
        (info.h as f32 + 240.0).clamp(600.0, 1000.0),
    ];
    let viewport = egui::ViewportBuilder::default()
        .with_title("Viewfinder")
        .with_app_id("viewfinder")
        .with_inner_size(size)
        .with_min_inner_size([900.0, 560.0]);
    eframe::run_native(
        "Viewfinder",
        crate::shell::native_options(viewport, test),
        Box::new(move |cc| Ok(Box::new(trimmer::Trimmer::new(cc, path, info, &opts)))),
    )
    .map_err(|e| e.to_string())
}
