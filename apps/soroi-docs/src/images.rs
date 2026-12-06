//! Images in documents. Uploads on Soroi (`/files/<id>`) load with the account's token and stay in
//! ~/.cache/soroi-docs/files, so they show offline after the first time. `data:` images decode in place.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions, Vec2};

use crate::account::Account;

pub struct Image {
    pub texture: TextureHandle,
    /// The decoded pixels, for PDF export.
    pub pixels: Arc<ColorImage>,
    /// The file as it came, for .docx export.
    pub bytes: Arc<Vec<u8>>,
}

pub enum State {
    Loading,
    Ready(Image),
    Failed(String),
}

pub struct Images {
    map: HashMap<String, State>,
    tx: Sender<(String, Result<Vec<u8>, String>)>,
    rx: Receiver<(String, Result<Vec<u8>, String>)>,
}

impl Default for Images {
    fn default() -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        Images { map: HashMap::new(), tx, rx }
    }
}

fn cache_path(src: &str) -> Option<PathBuf> {
    let id = src.strip_prefix("/files/")?;
    if id.len() != 36 || !id.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return None;
    }
    Some(dirs::cache_dir()?.join("soroi-docs").join("files").join(id))
}

pub fn decode_base64(s: &str) -> Option<Vec<u8>> {
    let val = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    };
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0);
    for c in s.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=') {
        acc = (acc << 6) | u32::from(val(c)?);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

pub fn encode_base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[(n >> (18 - 6 * i)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn fetch(src: &str, account: Option<&Account>) -> Result<Vec<u8>, String> {
    if let Some(data) = src.strip_prefix("data:") {
        let (_, b64) = data.split_once(";base64,").ok_or("Unknown image data.")?;
        return decode_base64(b64).ok_or_else(|| "Broken image data.".into());
    }
    let cached = cache_path(src);
    if let Some(bytes) = cached.as_ref().and_then(|p| std::fs::read(p).ok()) {
        return Ok(bytes);
    }
    let url = if src.starts_with("http://") || src.starts_with("https://") {
        src.to_string()
    } else {
        let a = account.ok_or("Connect to Soroi to see this image.")?;
        format!("{}{src}", a.server.trim_end_matches('/'))
    };
    let mut req = ureq::get(&url);
    if let Some(a) = account.filter(|a| url.starts_with(&a.server)) {
        req = req.header("Authorization", format!("Bearer {}", a.token));
    }
    let mut resp = req.call().map_err(|e| format!("Cannot load the image: {e}"))?;
    let bytes = resp.body_mut().with_config().limit(20 * 1024 * 1024).read_to_vec().map_err(|e| e.to_string())?;
    if let Some(p) = cached {
        let _ = std::fs::create_dir_all(p.parent().unwrap_or(&p));
        let _ = std::fs::write(&p, &bytes);
    }
    Ok(bytes)
}

pub fn decode(bytes: &[u8]) -> Result<ColorImage, String> {
    let img = image::load_from_memory(bytes).map_err(|e| format!("Cannot read the image: {e}"))?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Ok(ColorImage::from_rgba_unmultiplied(size, img.as_raw()))
}

impl Images {
    /// Starts loading every image source of the doc that is not loaded yet.
    pub fn want(&mut self, ctx: &egui::Context, sources: impl Iterator<Item = String>, account: Option<&Account>) {
        for src in sources {
            if src.is_empty() || self.map.contains_key(&src) {
                continue;
            }
            self.map.insert(src.clone(), State::Loading);
            let (tx, ctx, account) = (self.tx.clone(), ctx.clone(), account.cloned());
            std::thread::spawn(move || {
                let result = fetch(&src, account.as_ref());
                let _ = tx.send((src, result));
                ctx.request_repaint();
            });
        }
    }

    /// Takes finished loads. Returns true when an image arrived, so the layout changes.
    pub fn poll(&mut self, ctx: &egui::Context) -> bool {
        let mut any = false;
        while let Ok((src, result)) = self.rx.try_recv() {
            let state = match result.and_then(|b| decode(&b).map(|img| (b, img))) {
                Ok((bytes, img)) => {
                    let pixels = Arc::new(img);
                    let texture = ctx.load_texture(&src, (*pixels).clone(), TextureOptions::LINEAR);
                    State::Ready(Image { texture, pixels, bytes: Arc::new(bytes) })
                }
                Err(e) => State::Failed(e),
            };
            self.map.insert(src, state);
            any = true;
        }
        any
    }

    /// Forgets failed loads, so they try again (after connecting to Soroi).
    pub fn retry_failed(&mut self) {
        self.map.retain(|_, s| !matches!(s, State::Failed(_)));
    }

    pub fn size(&self, src: &str) -> Option<Vec2> {
        match self.map.get(src) {
            Some(State::Ready(i)) => Some(i.texture.size_vec2()),
            _ => None,
        }
    }

    pub fn get(&self, src: &str) -> Option<&State> {
        self.map.get(src)
    }

    pub fn ready(&self, src: &str) -> Option<&Image> {
        match self.map.get(src) {
            Some(State::Ready(i)) => Some(i),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trip() {
        for s in [&b""[..], b"a", b"ab", b"abc", b"hello world!"] {
            assert_eq!(decode_base64(&encode_base64(s)).unwrap(), s);
        }
        assert_eq!(encode_base64(b"hi"), "aGk=");
    }

    #[test]
    fn caches_only_upload_ids() {
        assert!(cache_path("/files/0b6f3c2e-1d2a-4f5b-9c3d-2e1f0a9b8c7d").is_some());
        assert!(cache_path("/files/../../etc/passwd").is_none());
        assert!(cache_path("https://x/y.png").is_none());
    }
}
