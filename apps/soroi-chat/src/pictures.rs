//! Pictures by server path, as textures. Views ask for a path while they draw, and the app loads what was missing.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::Duration;

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use image::{AnimationDecoder, RgbaImage};

use crate::backend::{emoji_path, noto_path};
use crate::emoji;
use crate::model::CustomEmoji;

/// Above this many bytes the pictures that were not on screen for the longest time go.
const KEEP: usize = 256 * 1024 * 1024;

const MOVING: usize = 96 * 1024 * 1024;
const OPTIONS: TextureOptions = TextureOptions {
    mipmap_mode: Some(egui::TextureFilter::Linear),
    ..TextureOptions::LINEAR
};

pub struct Picture(Vec<(RgbaImage, Duration)>);

impl Picture {
    pub fn decode(bytes: &[u8]) -> Result<Picture, String> {
        if let Some(moving) = moving(bytes) {
            return Ok(moving);
        }
        let img = image::load_from_memory(bytes).map_err(|_| "This picture does not show here.".to_string())?;
        let img = if img.width().max(img.height()) > 1800 {
            img.thumbnail(1800, 1800)
        } else {
            img
        };
        Ok(Picture(vec![(img.to_rgba8(), Duration::ZERO)]))
    }

    fn bytes(&self) -> usize {
        self.0.iter().map(|(img, _)| img.as_raw().len()).sum()
    }
}

fn moving(bytes: &[u8]) -> Option<Picture> {
    use image::codecs::{gif::GifDecoder, webp::WebPDecoder};
    let read = std::io::Cursor::new(bytes);
    let frames = match image::guess_format(bytes).ok()? {
        image::ImageFormat::Gif => GifDecoder::new(read).ok()?.into_frames(),
        image::ImageFormat::WebP => WebPDecoder::new(read).ok().filter(|d| d.has_animation())?.into_frames(),
        _ => return None,
    };
    let small = |img: &RgbaImage, by: u32| image::imageops::thumbnail(img, (img.width() / by).max(1), (img.height() / by).max(1));
    let (mut list, mut by) = (Picture(Vec::new()), 1);
    for frame in frames.map_while(Result::ok) {
        let wait = Duration::from(frame.delay());
        let wait = if wait < Duration::from_millis(20) {
            Duration::from_millis(100)
        } else {
            wait
        };
        let img = frame.into_buffer();
        let img = if by > 1 { small(&img, by) } else { img };
        list.0.push((img, wait));
        while list.bytes() > MOVING {
            by *= 2;
            for (img, _) in &mut list.0 {
                *img = small(img, 2);
            }
        }
    }
    (list.0.len() > 1).then_some(list)
}

fn color_image(img: &RgbaImage) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw())
}

struct Ready {
    tex: TextureHandle,
    seen: Cell<u64>,
    moves: Option<Moves>,
}

struct Moves {
    ctx: egui::Context,
    picture: Picture,
    total: f64,
    at: Cell<usize>,
}

impl Ready {
    fn bytes(&self) -> usize {
        self.tex.byte_size() + self.moves.as_ref().map_or(0, |m| m.picture.bytes())
    }

    fn play(&self) {
        let Some(m) = &self.moves else { return };
        let mut left = m.ctx.input(|i| i.time) % m.total;
        for (i, (img, wait)) in m.picture.0.iter().enumerate() {
            let wait = wait.as_secs_f64();
            if left < wait {
                if m.at.replace(i) != i {
                    self.tex.clone().set(color_image(img), OPTIONS);
                }
                m.ctx.request_repaint_after(Duration::from_secs_f64(wait - left));
                return;
            }
            left -= wait;
        }
    }
}

enum State {
    Loading,
    Ready(Ready),
    Failed,
}

#[derive(Default)]
pub struct Pictures {
    map: RefCell<HashMap<String, State>>,
    wanted: RefCell<Vec<String>>,
    frame: Cell<u64>,
}

impl Pictures {
    /// The picture, or None while it loads. The first call asks for it.
    pub fn get(&self, path: &str) -> Option<TextureHandle> {
        match self.map.borrow().get(path) {
            Some(State::Ready(p)) => {
                p.seen.set(self.frame.get());
                p.play();
                return Some(p.tex.clone());
            }
            Some(_) => return None,
            None => {}
        }
        self.map.borrow_mut().insert(path.to_string(), State::Loading);
        self.wanted.borrow_mut().push(path.to_string());
        None
    }

    pub fn failed(&self, path: &str) -> bool {
        matches!(self.map.borrow().get(path), Some(State::Failed))
    }

    /// An emoji character, or a workspace emoji as ":name:".
    pub fn emoji(&self, emoji: &str, custom: &[CustomEmoji]) -> Option<TextureHandle> {
        match emoji.strip_prefix(':').and_then(|e| e.strip_suffix(':')) {
            Some(name) => self.get(&emoji_path(&custom.iter().find(|e| e.name == name)?.id)),
            None => self.get(&noto_path(&emoji::noto_key(emoji))),
        }
    }

    /// The pictures to load. The app asks once per frame.
    pub fn take_wanted(&self) -> Vec<String> {
        self.frame.set(self.frame.get() + 1);
        std::mem::take(&mut self.wanted.borrow_mut())
    }

    pub fn put(&self, ctx: &egui::Context, path: String, result: Result<Picture, String>) {
        let state = result.map_or(State::Failed, |picture| {
            State::Ready(Ready {
                tex: ctx.load_texture(&path, color_image(&picture.0[0].0), OPTIONS),
                seen: self.frame.clone(),
                moves: (picture.0.len() > 1).then(|| Moves {
                    ctx: ctx.clone(),
                    total: picture.0.iter().map(|(_, wait)| wait.as_secs_f64()).sum(),
                    at: Cell::new(0),
                    picture,
                }),
            })
        });
        self.map.borrow_mut().insert(path, state);
        self.shrink(KEEP);
    }

    fn shrink(&self, keep: usize) {
        let mut map = self.map.borrow_mut();
        let ready = map.iter().filter_map(|(path, s)| match s {
            State::Ready(p) => Some((p.seen.get(), p.bytes(), path.clone())),
            _ => None,
        });
        let mut ready: Vec<_> = ready.collect();
        let mut size: usize = ready.iter().map(|(_, bytes, _)| bytes).sum();
        if size <= keep {
            return;
        }
        ready.sort_unstable();
        for (seen, bytes, path) in ready {
            if size <= keep || seen + 1 >= self.frame.get() {
                return;
            }
            map.remove(&path);
            size -= bytes;
        }
    }

    /// Failed pictures load again after the connection is back.
    pub fn trim(&self) {
        self.map.borrow_mut().retain(|_, s| !matches!(s, State::Failed));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pictures_seen_last_stay() {
        let ctx = egui::Context::default();
        let p = Pictures::default();
        for path in ["a", "b", "c"] {
            p.put(&ctx, path.into(), Ok(Picture(vec![(RgbaImage::new(10, 10), Duration::ZERO)])));
        }
        for _ in 0..3 {
            p.take_wanted();
            p.get("a");
        }
        p.shrink(800);
        assert!(p.get("a").is_some());
        assert_eq!(p.map.borrow().values().filter(|s| matches!(s, State::Ready(..))).count(), 2);
        p.shrink(0);
        assert!(p.get("a").is_some());
        assert_eq!(p.map.borrow().values().filter(|s| matches!(s, State::Ready(..))).count(), 1);
    }

    #[test]
    fn a_gif_moves() {
        let mut bytes = Vec::new();
        let frame = |red: u8| {
            let img = RgbaImage::from_pixel(8, 4, image::Rgba([red, 0, 0, 255]));
            image::Frame::from_parts(img, 0, 0, image::Delay::from_numer_denom_ms(200, 1))
        };
        image::codecs::gif::GifEncoder::new(&mut bytes)
            .encode_frames([frame(0), frame(250)])
            .unwrap();
        let ctx = egui::Context::default();
        let p = Pictures::default();
        p.put(&ctx, "a".into(), Picture::decode(&bytes));
        let at = |time: f64| {
            let input = egui::RawInput {
                time: Some(time),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |_| {
                let _ = p.get("a");
            });
            out.textures_delta.clear();
            let map = p.map.borrow();
            let Some(State::Ready(Ready { moves: Some(m), .. })) = map.get("a") else {
                panic!("it stands still")
            };
            m.at.get()
        };
        assert_eq!([at(0.1), at(0.3), at(0.5)], [0, 1, 0]);
    }
}
