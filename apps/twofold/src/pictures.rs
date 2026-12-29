//! Reads the pictures on another thread.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};

use crate::diff::{self, Difference};

pub enum Picture {
    Loading,
    Ready(TextureHandle),
    Failed(String),
}

type Loaded = (PathBuf, Result<ColorImage, String>);

pub struct Pictures {
    all: HashMap<PathBuf, Picture>,
    loaded: (Sender<Loaded>, Receiver<Loaded>),
}

impl Default for Pictures {
    fn default() -> Self {
        Pictures { all: HashMap::new(), loaded: mpsc::channel() }
    }
}

impl Pictures {
    pub fn get(&mut self, ctx: &egui::Context, file: &Path) -> &Picture {
        while let Ok((file, result)) = self.loaded.1.try_recv() {
            let picture = match result {
                Ok(image) => {
                    let options =
                        TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..TextureOptions::LINEAR };
                    Picture::Ready(ctx.load_texture(file.to_string_lossy(), image, options))
                }
                Err(e) => Picture::Failed(e),
            };
            self.all.insert(file, picture);
        }
        if !self.all.contains_key(file) {
            let (send, ctx, name) = (self.loaded.0.clone(), ctx.clone(), file.to_path_buf());
            let most = ctx.input(|i| i.max_texture_side) as u32;
            std::thread::spawn(move || {
                let _ = send.send((name.clone(), read(&name, most)));
                ctx.request_repaint();
            });
            self.all.insert(file.into(), Picture::Loading);
        }
        &self.all[file]
    }

    pub fn forget(&mut self) {
        self.all.clear();
    }
}

fn read(file: &Path, most: u32) -> Result<ColorImage, String> {
    let picture = open(file)?;
    let picture = if picture.width().max(picture.height()) > most { picture.thumbnail(most, most) } else { picture };
    let rgba = picture.into_rgba8();
    Ok(ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw()))
}

fn open(file: &Path) -> Result<image::DynamicImage, String> {
    let reader = image::ImageReader::open(file).and_then(|r| r.with_guessed_format());
    reader.map_err(|e| e.to_string())?.decode().map_err(|e| e.to_string())
}

pub fn compare(before: &Path, after: &Path) -> Result<Difference, String> {
    let (a, b) = (open(before)?.into_rgba8(), open(after)?.into_rgba8());
    let size = |p: &image::RgbaImage| [p.width() as usize, p.height() as usize];
    Ok(diff::find((a.as_raw(), size(&a)), (b.as_raw(), size(&b))))
}
