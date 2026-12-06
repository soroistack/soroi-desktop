//! The document fonts. The web app offers six fonts by name; this computer may not have them, so
//! each one has look-alikes to try, like the web's CSS fallbacks. A font with no file here uses Geist.
//! The same files go into PDF exports.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use eframe::egui::{self, FontData, FontFamily, FontId};
use eframe::epaint::text::{FontInsert, FontPriority, InsertFontFamily};

use crate::theme::{self, W};

/// Name, look-alikes to try, and whether it is a monospace font.
pub const FONTS: [(&str, &[&str]); 6] = [
    ("Arial", &["Arial", "Liberation Sans", "Arimo", "Helvetica", "Nimbus Sans"]),
    ("Calibri", &["Calibri", "Carlito", "Liberation Sans", "Arimo"]),
    ("Georgia", &["Georgia", "Gelasio", "DejaVu Serif"]),
    ("Times New Roman", &["Times New Roman", "Liberation Serif", "Tinos", "Times", "Nimbus Roman"]),
    ("Verdana", &["Verdana", "DejaVu Sans"]),
    ("Courier New", &["Courier New", "Liberation Mono", "Cousine", "Nimbus Mono PS"]),
];

/// The CSS value the web writes for each font, so a pick here looks the same there.
pub const CSS: [&str; 6] = [
    "Arial, \"Liberation Sans\", Arimo, Helvetica, sans-serif",
    "Calibri, Carlito, \"Liberation Sans\", sans-serif",
    "Georgia, \"Gelasio\", \"DejaVu Serif\", serif",
    "\"Times New Roman\", \"Liberation Serif\", Tinos, Times, serif",
    "Verdana, \"DejaVu Sans\", sans-serif",
    "\"Courier New\", \"Liberation Mono\", Cousine, monospace",
];

pub const DEFAULT_FONT: usize = 0;
/// The family code blocks use.
pub const MONO: usize = 6;

/// One face of a font: its file, the face index in it, and whether italic is drawn slanted because
/// the italic file is missing.
#[derive(Clone)]
pub struct Face {
    pub data: Arc<Vec<u8>>,
    pub index: u32,
    pub fake_italic: bool,
}

/// Faces by font (0..6, and MONO) and [bold][italic].
pub struct Faces {
    faces: HashMap<(usize, bool, bool), Face>,
    pub found: [bool; 7],
}

static FACES: OnceLock<Faces> = OnceLock::new();

pub fn faces() -> &'static Faces {
    FACES.get_or_init(load)
}

/// The font index of a CSS font-family value, by its first name, like the web's `fontOf`.
pub fn font_of(css: Option<&str>) -> usize {
    let Some(css) = css else { return DEFAULT_FONT };
    let first = css.split(',').next().unwrap_or("").trim().trim_matches(['"', '\'']);
    FONTS.iter().position(|(n, _)| n.eq_ignore_ascii_case(first)).unwrap_or(DEFAULT_FONT)
}

pub fn family_name(font: usize, bold: bool, italic: bool) -> String {
    format!("doc-{font}-{}{}", if bold { "b" } else { "r" }, if italic { "i" } else { "" })
}

pub fn font_id(font: usize, bold: bool, italic: bool, px: f32) -> FontId {
    FontId::new(px, FontFamily::Name(family_name(font, bold, italic).into()))
}

/// Geist, which egui uses for letters a document font lacks.
pub fn fallback(bold: bool) -> Face {
    Face { data: Arc::new(theme::font_bytes(if bold { W::Bold } else { W::Regular }).to_vec()), index: 0, fake_italic: true }
}

fn load() -> Faces {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let mut faces = HashMap::new();
    let mut found = [false; 7];
    for (i, (_, names)) in FONTS.iter().enumerate() {
        let families: Vec<fontdb::Family> = names.iter().map(|n| fontdb::Family::Name(n)).collect();
        for bold in [false, true] {
            for italic in [false, true] {
                let q = fontdb::Query {
                    families: &families,
                    weight: if bold { fontdb::Weight::BOLD } else { fontdb::Weight::NORMAL },
                    stretch: fontdb::Stretch::Normal,
                    style: if italic { fontdb::Style::Italic } else { fontdb::Style::Normal },
                };
                let face = db.query(&q).and_then(|id| {
                    let info = db.face(id)?;
                    let fake_italic = italic && info.style == fontdb::Style::Normal;
                    let (data, index) = db.with_face_data(id, |d, index| (d.to_vec(), index))?;
                    Some(Face { data: Arc::new(data), index, fake_italic })
                });
                found[i] |= face.is_some();
                faces.insert((i, bold, italic), face.unwrap_or_else(|| fallback(bold)));
            }
        }
    }
    let mono = Face { data: Arc::new(theme::font_bytes(W::Mono).to_vec()), index: 0, fake_italic: true };
    for bold in [false, true] {
        for italic in [false, true] {
            faces.insert((MONO, bold, italic), mono.clone());
        }
    }
    found[MONO] = true;
    Faces { faces, found }
}

impl Faces {
    pub fn get(&self, font: usize, bold: bool, italic: bool) -> &Face {
        &self.faces[&(font.min(MONO), bold, italic)]
    }
}

/// Adds the document fonts to egui. Glyphs a font lacks come from Geist and egui's own fonts.
pub fn install(ctx: &egui::Context) {
    let faces = faces();
    let mut fallback_families = Vec::new();
    for font in 0..=MONO {
        for bold in [false, true] {
            for italic in [false, true] {
                let face = faces.get(font, bold, italic);
                let name = family_name(font, bold, italic);
                let mut data = FontData::from_owned((*face.data).clone());
                data.index = face.index;
                ctx.add_font(FontInsert {
                    name: name.clone(),
                    data,
                    families: vec![InsertFontFamily { family: FontFamily::Name(name.clone().into()), priority: FontPriority::Highest }],
                });
                fallback_families.push(FontFamily::Name(name.into()));
            }
        }
    }
    let defaults = egui::FontDefinitions::default();
    let mut fallbacks = vec![("doc-fallback-geist".to_string(), FontData::from_static(theme::font_bytes(W::Regular)))];
    for name in defaults.families.get(&FontFamily::Proportional).cloned().unwrap_or_default() {
        if let Some(d) = defaults.font_data.get(&name) {
            fallbacks.push((format!("doc-fallback-{name}"), (**d).clone()));
        }
    }
    for (name, data) in fallbacks {
        ctx.add_font(FontInsert {
            name,
            data,
            families: fallback_families.iter().map(|f| InsertFontFamily { family: f.clone(), priority: FontPriority::Lowest }).collect(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_first_css_name() {
        assert_eq!(font_of(Some("Georgia, \"Gelasio\", serif")), 2);
        assert_eq!(font_of(Some("\"Times New Roman\", Tinos")), 3);
        assert_eq!(font_of(Some("Comic Sans MS")), DEFAULT_FONT);
        assert_eq!(font_of(None), DEFAULT_FONT);
        for (i, css) in CSS.iter().enumerate() {
            assert_eq!(font_of(Some(css)), i);
        }
    }
}
