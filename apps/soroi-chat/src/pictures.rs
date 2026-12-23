//! Pictures by server path, as textures. Views ask for a path while they draw, and the app loads what was missing.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};

use crate::backend::{emoji_path, noto_path};
use crate::emoji;
use crate::model::CustomEmoji;

/// Above this many bytes the pictures that were not on screen for the longest time go.
const KEEP: usize = 256 * 1024 * 1024;

enum State {
    Loading,
    /// The picture and the last frame that showed it.
    Ready(TextureHandle, Cell<u64>),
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
            Some(State::Ready(tex, seen)) => {
                seen.set(self.frame.get());
                return Some(tex.clone());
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

    pub fn put(&self, ctx: &egui::Context, path: String, result: Result<ColorImage, String>) {
        let options = TextureOptions {
            mipmap_mode: Some(egui::TextureFilter::Linear),
            ..TextureOptions::LINEAR
        };
        let state = result.map_or(State::Failed, |img| {
            State::Ready(ctx.load_texture(&path, img, options), self.frame.clone())
        });
        self.map.borrow_mut().insert(path, state);
        self.shrink(KEEP);
    }

    fn shrink(&self, keep: usize) {
        let mut map = self.map.borrow_mut();
        let ready = map.iter().filter_map(|(path, s)| match s {
            State::Ready(tex, seen) => Some((seen.get(), tex.byte_size(), path.clone())),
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
            p.put(&ctx, path.into(), Ok(ColorImage::filled([10, 10], egui::Color32::RED)));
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
}
