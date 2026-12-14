//! Fonts: finds the configured family, measures the cell, shapes rows with ligatures and fallback
//! fonts, and rasterizes glyphs into the atlas.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;

use cosmic_text::fontdb::{self, Database, Query};
use cosmic_text::{
    Attrs, AttrsList, CacheKey, CacheKeyFlags, Family, FeatureTag, FontFeatures, FontSystem,
    ShapeLine, Shaping, Style, SwashCache, SwashContent, Weight,
};

use crate::atlas::{Atlas, Entry, GlyphKey};
use crate::sprites;
use crate::theme::{W, font_bytes};

/// Geist Mono ships with Tether, so the default font never depends on what is installed.
const BUILTIN: &str = "Geist Mono";
const SHAPE_CACHE_MAX: usize = 4096;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Face {
    pub bold: bool,
    pub italic: bool,
}

/// One glyph of a shaped row, placed relative to the left edge of its cell.
#[derive(Clone, Copy, Debug)]
pub struct RowGlyph {
    pub col: u16,
    pub key: CacheKey,
    pub dx: f32,
    pub dy: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub w: u32,
    pub h: u32,
    /// From the cell top.
    pub baseline: f32,
    pub underline: f32,
    pub strike: f32,
    pub stroke: f32,
}

pub struct Fonts {
    pub sys: FontSystem,
    swash: SwashCache,
    family: String,
    weight: Weight,
    bold: Weight,
    /// The family has an italic face. Without one, italics are slanted by the rasterizer.
    italic: bool,
    pub size_px: f32,
    pub cell: Cell,
    ligatures: bool,
    rows: HashMap<u64, Arc<Vec<RowGlyph>>>,
}

/// The system fonts plus Geist Mono. Loading takes a while, so it runs while the window opens.
pub fn load_db() -> Database {
    let mut db = Database::new();
    crate::fontcache::load_system(&mut db);
    db.load_font_data(font_bytes(W::Mono).to_vec());
    db.load_font_data(font_bytes(W::MonoMedium).to_vec());
    db.set_monospace_family(BUILTIN);
    db
}

const WEIGHT_WORDS: [(&str, u16); 12] = [
    ("thin", 100),
    ("extralight", 200),
    ("ultralight", 200),
    ("light", 300),
    ("regular", 400),
    ("book", 400),
    ("medium", 500),
    ("semibold", 600),
    ("demibold", 600),
    ("bold", 700),
    ("extrabold", 800),
    ("black", 900),
];

/// Kitty takes family names like `GeistMono NF Medium`: a family with a weight at the end.
pub fn resolve(db: &Database, want: &str) -> (String, Weight) {
    let want = want.trim();
    let has_family = |name: &str| {
        db.faces()
            .any(|f| f.families.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)))
    };
    let canonical = |name: &str| {
        db.faces().find_map(|f| {
            f.families
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(name))
                .map(|(n, _)| n.clone())
        })
    };
    if want.is_empty() || want == "monospace" {
        return (BUILTIN.into(), Weight::NORMAL);
    }
    if has_family(want) {
        return (canonical(want).unwrap_or_default(), Weight::NORMAL);
    }
    let words: Vec<&str> = want.split_whitespace().collect();
    for cut in 1..words.len().min(3) {
        let tail = words[words.len() - cut..].join("").to_ascii_lowercase();
        if let Some((_, w)) = WEIGHT_WORDS.iter().find(|(n, _)| *n == tail) {
            let head = words[..words.len() - cut].join(" ");
            if has_family(&head) {
                return (canonical(&head).unwrap_or_default(), Weight(*w));
            }
        }
    }
    let ps: String = want.chars().filter(|c| !c.is_whitespace()).collect();
    if let Some(f) = db.faces().find(|f| {
        f.post_script_name.eq_ignore_ascii_case(&ps)
            || f.post_script_name.eq_ignore_ascii_case(want)
    }) && let Some((n, _)) = f.families.first()
    {
        return (n.clone(), f.weight);
    }
    (BUILTIN.into(), Weight::NORMAL)
}

/// The bold weight the family really has, and whether it has italics. Asking cosmic-text for a
/// weight the family lacks makes it fall back to another, proportional font.
fn faces_of(db: &Database, family: &str, regular: Weight) -> (Weight, bool) {
    let faces: Vec<_> = db
        .faces()
        .filter(|f| f.families.iter().any(|(n, _)| n == family))
        .collect();
    let upright: Vec<u16> = faces
        .iter()
        .filter(|f| f.style == fontdb::Style::Normal)
        .map(|f| f.weight.0)
        .collect();
    let want = if regular.0 <= 500 { 700 } else { 800 };
    let heavier = upright
        .iter()
        .copied()
        .filter(|w| *w >= 600 && *w > regular.0)
        .min_by_key(|w| w.abs_diff(want));
    let bold = heavier
        .or_else(|| upright.iter().copied().filter(|w| *w > regular.0).max())
        .unwrap_or(regular.0);
    let italic = faces.iter().any(|f| f.style != fontdb::Style::Normal);
    (Weight(bold), italic)
}

/// Monospace families for the settings page.
pub fn monospace_families(db: &Database) -> Vec<String> {
    let mut v: Vec<String> = db
        .faces()
        .filter(|f| f.monospaced)
        .filter_map(|f| f.families.first().map(|(n, _)| n.clone()))
        .collect();
    v.sort_by_key(|s| s.to_lowercase());
    v.dedup();
    v
}

impl Fonts {
    pub fn new(db: Database, family: &str, size_px: f32, ligatures: bool) -> Fonts {
        let (family, weight) = resolve(&db, family);
        let locale = sys_locale();
        let sys = FontSystem::new_with_locale_and_db(locale, db);
        let (bold, italic) = faces_of(sys.db(), &family, weight);
        let mut f = Fonts {
            sys,
            swash: SwashCache::new(),
            family,
            weight,
            bold,
            italic,
            size_px,
            cell: Cell {
                w: 1,
                h: 1,
                baseline: 1.0,
                underline: 1.0,
                strike: 1.0,
                stroke: 1.0,
            },
            ligatures,
            rows: HashMap::new(),
        };
        f.measure();
        f
    }

    pub fn db(&self) -> &Database {
        self.sys.db()
    }

    /// Changes family, size or ligatures. Returns true when glyphs must be drawn again.
    pub fn configure(&mut self, family: &str, size_px: f32, ligatures: bool) -> bool {
        let (fam, weight) = resolve(self.sys.db(), family);
        if fam == self.family
            && weight == self.weight
            && size_px == self.size_px
            && ligatures == self.ligatures
        {
            return false;
        }
        (self.bold, self.italic) = faces_of(self.sys.db(), &fam, weight);
        self.family = fam;
        self.weight = weight;
        self.size_px = size_px;
        self.ligatures = ligatures;
        self.rows.clear();
        self.measure();
        true
    }

    fn attrs(&self, face: Face) -> Attrs<'_> {
        let mut a = Attrs::new()
            .family(Family::Name(&self.family))
            .weight(if face.bold { self.bold } else { self.weight })
            .style(if face.italic && self.italic {
                Style::Italic
            } else {
                Style::Normal
            });
        if face.italic && !self.italic {
            a = a.cache_key_flags(CacheKeyFlags::FAKE_ITALIC);
        }
        if !self.ligatures {
            let mut feats = FontFeatures::new();
            feats
                .disable(FeatureTag::new(b"liga"))
                .disable(FeatureTag::new(b"calt"))
                .disable(FeatureTag::new(b"dlig"));
            a = a.font_features(feats);
        }
        a
    }

    fn measure(&mut self) {
        let ids = self.sys.db().query(&Query {
            families: &[fontdb::Family::Name(&self.family)],
            weight: self.weight,
            stretch: fontdb::Stretch::Normal,
            style: fontdb::Style::Normal,
        });
        let Some(id) = ids else { return };
        let Some(font) = self.sys.get_font(id, self.weight) else {
            return;
        };
        let sw = font.as_swash();
        let m = sw.metrics(&[]);
        let scale = self.size_px / m.units_per_em as f32;
        let gid = sw.charmap().map('0');
        let adv = sw.glyph_metrics(&[]).advance_width(gid) * scale;
        let ascent = m.ascent * scale;
        let descent = m.descent * scale;
        let w = adv.round().max(1.0) as u32;
        let h = (ascent + descent + m.leading.max(0.0) * scale)
            .ceil()
            .max(1.0) as u32;
        let extra = h as f32 - (ascent + descent);
        let baseline = (ascent + extra / 2.0).round();
        let stroke = (m.stroke_size * scale).round().max(1.0);
        let underline = (baseline - m.underline_offset * scale)
            .round()
            .min(h as f32 - stroke);
        let strike =
            (baseline - (m.strikeout_offset * scale).max(m.x_height * scale / 2.0)).round();
        self.cell = Cell {
            w,
            h,
            baseline,
            underline,
            strike,
            stroke,
        };
    }

    /// Shapes one row. `col_of` gives the cell column of each byte of `text`.
    pub fn shape_row(
        &mut self,
        text: &str,
        col_of: &[u16],
        faces: &[(Range<usize>, Face)],
    ) -> Arc<Vec<RowGlyph>> {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        text.hash(&mut h);
        col_of.hash(&mut h);
        for (r, f) in faces {
            r.hash(&mut h);
            f.hash(&mut h);
        }
        let key = h.finish();
        if let Some(r) = self.rows.get(&key) {
            return r.clone();
        }
        if self.rows.len() > SHAPE_CACHE_MAX {
            self.rows.clear();
        }
        let base = self.attrs(Face::default());
        let mut list = AttrsList::new(&base);
        for (r, f) in faces {
            if *f != Face::default() {
                let a = self.attrs(*f);
                list.add_span(r.clone(), &a);
            }
        }
        let shape = ShapeLine::new(&mut self.sys, text, &list, Shaping::Advanced, 8);
        let mut out = Vec::new();
        let size = self.size_px;
        let mut last_start = usize::MAX;
        let mut in_cluster = 0.0;
        for span in &shape.spans {
            for word in &span.words {
                for g in &word.glyphs {
                    if g.start == last_start {
                        in_cluster += g.x_advance * size;
                    } else {
                        in_cluster = 0.0;
                        last_start = g.start;
                    }
                    if word.blank {
                        continue;
                    }
                    let Some(&col) = col_of.get(g.start) else {
                        continue;
                    };
                    let (key, _, _) = CacheKey::new(
                        g.font_id,
                        g.glyph_id,
                        size,
                        (0.0, 0.0),
                        g.font_weight,
                        g.cache_key_flags,
                    );
                    out.push(RowGlyph {
                        col,
                        key,
                        dx: in_cluster + g.x_offset * size,
                        dy: -g.y_offset * size,
                    });
                }
            }
        }
        let out = Arc::new(out);
        self.rows.insert(key, out.clone());
        out
    }

    /// The system font file that the terminal's fallback picks for `c`, as (name, bytes, face index).
    pub fn fallback_file(&mut self, c: char) -> Option<(String, Vec<u8>, u32)> {
        let text = c.to_string();
        let list = AttrsList::new(&self.attrs(Face::default()));
        let shape = ShapeLine::new(&mut self.sys, &text, &list, Shaping::Advanced, 8);
        let g = shape
            .spans
            .iter()
            .flat_map(|s| &s.words)
            .flat_map(|w| &w.glyphs)
            .find(|g| g.glyph_id != 0)?;
        let db = self.sys.db();
        let name = db.face(g.font_id)?.post_script_name.clone();
        let (bytes, index) = db.with_face_data(g.font_id, |d, i| (d.to_vec(), i))?;
        Some((name, bytes, index))
    }

    /// Puts a glyph into the atlas when it is not there yet.
    pub fn glyph(&mut self, atlas: &mut Atlas, key: CacheKey) -> Option<Entry> {
        let gk = GlyphKey::Font(key);
        if let Some(e) = atlas.get(&gk) {
            return e;
        }
        let img = self.swash.get_image_uncached(&mut self.sys, key);
        let entry = match img {
            Some(img) if img.placement.width > 0 && img.placement.height > 0 => {
                let (w, h) = (img.placement.width, img.placement.height);
                let (rgba, color) = match img.content {
                    SwashContent::Mask => (
                        img.data
                            .iter()
                            .flat_map(|a| [*a, *a, *a, *a])
                            .collect::<Vec<u8>>(),
                        false,
                    ),
                    SwashContent::Color => (premultiply(&img.data), true),
                    SwashContent::SubpixelMask => (
                        img.data
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .flat_map(|p| {
                                let a = ((p[0] as u16 + p[1] as u16 + p[2] as u16) / 3) as u8;
                                [a, a, a, a]
                            })
                            .collect(),
                        false,
                    ),
                };
                atlas.insert(
                    gk,
                    w,
                    h,
                    img.placement.left,
                    img.placement.top,
                    color,
                    &rgba,
                )
            }
            _ => None,
        };
        if entry.is_none() {
            atlas.remember_empty(gk);
        }
        entry
    }

    /// A box drawing or block character, drawn to the cell size.
    pub fn sprite(&mut self, atlas: &mut Atlas, c: char, scale: f32) -> Option<Entry> {
        let gk = GlyphKey::Sprite(c);
        if let Some(e) = atlas.get(&gk) {
            return e;
        }
        let (w, h) = (self.cell.w, self.cell.h);
        let mask = sprites::draw(c, w as usize, h as usize, scale)?;
        let rgba: Vec<u8> = mask.iter().flat_map(|a| [*a, *a, *a, *a]).collect();
        let e = atlas.insert(gk, w, h, 0, 0, false, &rgba);
        if e.is_none() {
            atlas.remember_empty(gk);
        }
        e
    }

    /// A wavy underline, one cell wide.
    pub fn undercurl(&mut self, atlas: &mut Atlas) -> Option<Entry> {
        let gk = GlyphKey::Undercurl;
        if let Some(e) = atlas.get(&gk) {
            return e;
        }
        let w = self.cell.w as usize;
        let t = self.cell.stroke.max(1.0);
        let amp = (self.cell.h as f32 / 10.0).max(t * 1.5);
        let h = (amp * 2.0 + t * 2.0).ceil() as usize;
        let mut px = vec![0u8; w * h];
        for y in 0..h {
            for x in 0..w {
                let mut n = 0;
                for s in 0..16 {
                    let fx = x as f32 + (s % 4) as f32 / 4.0 + 0.125;
                    let fy = y as f32 + (s / 4) as f32 / 4.0 + 0.125;
                    let wave =
                        h as f32 / 2.0 + amp * (fx / w as f32 * std::f32::consts::TAU).cos() * 0.5;
                    if (fy - wave).abs() <= t / 2.0 + 0.3 {
                        n += 1;
                    }
                }
                px[y * w + x] = (n * 255 / 16) as u8;
            }
        }
        let rgba: Vec<u8> = px.iter().flat_map(|a| [*a, *a, *a, *a]).collect();
        atlas.insert(gk, w as u32, h as u32, 0, 0, false, &rgba)
    }
}

fn premultiply(data: &[u8]) -> Vec<u8> {
    data.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| {
            let a = p[3] as u16;
            [
                (p[0] as u16 * a / 255) as u8,
                (p[1] as u16 * a / 255) as u8,
                (p[2] as u16 * a / 255) as u8,
                p[3],
            ]
        })
        .collect()
}

fn sys_locale() -> String {
    std::env::var("LC_ALL")
        .or_else(|_| std::env::var("LC_CTYPE"))
        .or_else(|_| std::env::var("LANG"))
        .ok()
        .and_then(|l| l.split('.').next().map(|s| s.replace('_', "-")))
        .filter(|l| !l.is_empty() && l != "C" && l != "POSIX")
        .unwrap_or_else(|| "en-US".into())
}
