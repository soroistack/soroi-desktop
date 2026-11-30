//! The image editor: arrows, boxes, text and other marks on a screenshot, then save and copy.

mod editor;
pub mod marks;
mod paint;
mod prims;
mod render;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use eframe::egui;

use crate::cli::Options;
use crate::image::Image;
use crate::platform::{clipboard, notify, paths};
use editor::{Editor, Outcome};

pub fn run(path: PathBuf, opts: Options) -> Result<(), String> {
    let image = Image::load_png(&path)?;
    let out_path = if opts.fresh {
        paths::new_screenshot()
    } else {
        paths::edited_copy(&path, "png")
    };
    let outcome: Arc<Mutex<Option<Outcome>>> = Arc::default();
    let test = opts.screenshot.is_some();
    let size = [
        (image.w as f32 + 64.0).clamp(1000.0, 1600.0),
        (image.h as f32 + 150.0).clamp(560.0, 1000.0),
    ];
    let viewport = egui::ViewportBuilder::default()
        .with_title("Viewfinder")
        .with_app_id("viewfinder")
        .with_inner_size(size)
        .with_min_inner_size([1000.0, 520.0]);
    let slot = outcome.clone();
    let result = eframe::run_native(
        "Viewfinder",
        crate::shell::native_options(viewport, test),
        Box::new(move |cc| Ok(Box::new(Editor::new(cc, image, &opts, slot)))),
    )
    .map_err(|e| e.to_string());

    let done = outcome.lock().ok().and_then(|mut o| o.take());
    if let Some(Outcome::Save(img)) = done {
        let png = img.save_png(&out_path)?;
        let note = if clipboard::copy_png(&png).is_ok() {
            "Copied to the clipboard."
        } else {
            "Could not copy it."
        };
        notify::send(
            "Screenshot saved",
            &format!("{}\n{note}", paths::tilde(&out_path)),
        );
    }
    // A new capture waits in the runtime folder. Once the window closes, it is saved or discarded.
    if result.is_ok() && path.starts_with(paths::runtime()) {
        let _ = std::fs::remove_file(&path);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Saves the sample marks drawn by resvg, to compare with the editor on screen.
    /// Run: VF_IN=in.png VF_OUT=out.png cargo test -p viewfinder export_sample -- --ignored
    #[test]
    #[ignore]
    fn export_sample() {
        let (Some(input), Some(output)) = (std::env::var_os("VF_IN"), std::env::var_os("VF_OUT"))
        else {
            return;
        };
        let base = Image::load_png(std::path::Path::new(&input)).unwrap();
        let marks = editor::sample_marks(base.w as f32, base.h as f32);
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut out = None;
        let mut full = ctx.run_ui(egui::RawInput::default(), |ui| {
            let painter = ui.painter().clone();
            let measure = paint::measurer(&painter);
            out = Some(render::render(&base, &marks, None, &measure).unwrap());
        });
        full.textures_delta.clear();
        out.unwrap()
            .save_png(std::path::Path::new(&output))
            .unwrap();
    }
}
