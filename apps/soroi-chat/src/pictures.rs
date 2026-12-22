//! Pictures by server path, as textures. Views ask for a path while they draw, and the app loads what was missing.

use std::cell::RefCell;
use std::collections::HashMap;

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};

use crate::backend::{emoji_path, noto_path};
use crate::emoji;
use crate::model::CustomEmoji;

/// Above this many pictures the ones of other channels go.
const KEEP: usize = 400;

enum State {
    Loading,
    Ready(TextureHandle),
    Failed,
}

#[derive(Default)]
pub struct Pictures {
    map: RefCell<HashMap<String, State>>,
    wanted: RefCell<Vec<String>>,
}

impl Pictures {
    /// The picture, or None while it loads. The first call asks for it.
    pub fn get(&self, path: &str) -> Option<TextureHandle> {
        match self.map.borrow().get(path) {
            Some(State::Ready(tex)) => return Some(tex.clone()),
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

    pub fn take_wanted(&self) -> Vec<String> {
        std::mem::take(&mut self.wanted.borrow_mut())
    }

    pub fn put(&self, ctx: &egui::Context, path: String, result: Result<ColorImage, String>) {
        let options = TextureOptions {
            mipmap_mode: Some(egui::TextureFilter::Linear),
            ..TextureOptions::LINEAR
        };
        let state = result.map_or(State::Failed, |img| State::Ready(ctx.load_texture(&path, img, options)));
        self.map.borrow_mut().insert(path, state);
    }

    /// Failed pictures load again after the connection is back. Old ones go when there are many.
    pub fn trim(&self) {
        let mut map = self.map.borrow_mut();
        let many = map.len() > KEEP;
        map.retain(|_, s| match s {
            State::Loading => true,
            State::Ready(_) => !many,
            State::Failed => false,
        });
    }
}
