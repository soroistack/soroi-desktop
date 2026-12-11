//! The glyph atlas on the CPU side: where each glyph sits in the GPU texture, and the pixels that
//! still need to go up. When it is full, it starts over and the next frames draw glyphs again.

use std::collections::HashMap;

use cosmic_text::CacheKey;

pub const SIZE: u32 = 2048;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GlyphKey {
    Font(CacheKey),
    Sprite(char),
    Undercurl,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entry {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub left: i32,
    pub top: i32,
    pub color: bool,
}

pub struct Upload {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

struct Shelf {
    y: u32,
    h: u32,
    x: u32,
}

#[derive(Default)]
pub struct Atlas {
    map: HashMap<GlyphKey, Option<Entry>>,
    shelves: Vec<Shelf>,
    next_y: u32,
    pub uploads: Vec<Upload>,
    /// Counts resets, so the renderer knows to clear the texture.
    pub generation: u64,
    full: bool,
}

impl Atlas {
    pub fn get(&self, k: &GlyphKey) -> Option<Option<Entry>> {
        self.map.get(k).copied()
    }

    pub fn remember_empty(&mut self, k: GlyphKey) {
        self.map.insert(k, None);
    }

    pub fn clear(&mut self) {
        self.map.clear();
        self.shelves.clear();
        self.next_y = 0;
        self.uploads.clear();
        self.generation += 1;
        self.full = false;
    }

    /// True once after the atlas ran out of room in a frame. The frame is then drawn again.
    pub fn take_full(&mut self) -> bool {
        std::mem::take(&mut self.full)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn insert(
        &mut self,
        k: GlyphKey,
        w: u32,
        h: u32,
        left: i32,
        top: i32,
        color: bool,
        rgba: &[u8],
    ) -> Option<Entry> {
        // One pixel of space keeps linear sampling from bleeding into neighbours.
        let (pw, ph) = (w + 1, h + 1);
        if pw > SIZE || ph > SIZE {
            self.map.insert(k, None);
            return None;
        }
        let Some((x, y)) = self.place(pw, ph) else {
            self.full = true;
            return None;
        };
        let e = Entry {
            x,
            y,
            w,
            h,
            left,
            top,
            color,
        };
        self.uploads.push(Upload {
            x,
            y,
            w,
            h,
            rgba: rgba.to_vec(),
        });
        self.map.insert(k, Some(e));
        Some(e)
    }

    fn place(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        let best = self
            .shelves
            .iter_mut()
            .filter(|s| s.h >= h && s.h <= h + h / 4 + 2 && s.x + w <= SIZE)
            .min_by_key(|s| s.h);
        if let Some(s) = best {
            let pos = (s.x, s.y);
            s.x += w;
            return Some(pos);
        }
        if self.next_y + h > SIZE {
            return None;
        }
        let s = Shelf {
            y: self.next_y,
            h,
            x: w,
        };
        self.next_y += h;
        let pos = (0, s.y);
        self.shelves.push(s);
        Some(pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_without_overlap_and_fills_up() {
        let mut a = Atlas::default();
        let mut placed = Vec::new();
        for i in 0..20000u32 {
            let k = GlyphKey::Sprite(char::from_u32(0x4e00 + i).unwrap());
            match a.insert(k, 20 + i % 7, 30 + i % 5, 0, 0, false, &[]) {
                Some(e) => placed.push(e),
                None => break,
            }
        }
        assert!(a.take_full());
        for (i, p) in placed.iter().enumerate() {
            assert!(p.x + p.w <= SIZE && p.y + p.h <= SIZE);
            for q in &placed[i + 1..] {
                let apart =
                    p.x + p.w <= q.x || q.x + q.w <= p.x || p.y + p.h <= q.y || q.y + q.h <= p.y;
                assert!(apart, "{p:?} overlaps {q:?}");
            }
        }
    }
}
