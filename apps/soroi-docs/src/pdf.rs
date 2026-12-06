//! PDF export. Draws the same layout the editor shows: same line breaks, same page breaks. Text
//! stays text: each used font is embedded as a subset, with a Unicode map for copy and search.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use eframe::egui::{self, Color32, Galley, Pos2, pos2, vec2};
use pdf_writer::types::{CidFontType, FontFlags, SystemInfo, UnicodeCmap};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref, Str, TextStr};
use subsetter::GlyphRemapper;

use crate::fonts::{self, Face};
use crate::images::Images;
use crate::layout::{self, BASE_PT, LINE, Look, MUTED, PX_PER_PT, TH_BG};
use crate::model::Document;

/// PDF points per layout pixel.
const PT: f32 = 0.75;

struct Font {
    face: Face,
    name: String,
    remap: GlyphRemapper,
    /// New glyph id to the text it shows, and its width in 1/1000 em.
    glyphs: BTreeMap<u16, (char, f32)>,
}

struct Pages {
    content: Vec<Content>,
    page_h: f32,
    stride: f32,
    margin: f32,
    fonts: Vec<Font>,
    by_face: HashMap<(usize, bool, bool), usize>,
    images: Vec<(String, Arc<egui::ColorImage>)>,
    /// Images used on each page, by resource name.
    used: Vec<Vec<usize>>,
}

fn rgb(c: Color32) -> (f32, f32, f32) {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    (f32::from(r) / 255.0, f32::from(g) / 255.0, f32::from(b) / 255.0)
}

/// The font, bold and italic of a `doc-3-bi` family name.
fn face_key(family: &egui::FontFamily) -> (usize, bool, bool) {
    let egui::FontFamily::Name(name) = family else { return (fonts::DEFAULT_FONT, false, false) };
    let Some(rest) = name.strip_prefix("doc-") else { return (fonts::DEFAULT_FONT, false, false) };
    let (font, style) = rest.split_once('-').unwrap_or((rest, "r"));
    (font.parse().unwrap_or(fonts::DEFAULT_FONT), style.starts_with('b'), style.ends_with('i'))
}

impl Pages {
    /// The page of a column y, and the PDF y of that point on it.
    fn at(&mut self, y: f32) -> (usize, f32) {
        let page = (y / self.stride).floor().max(0.0) as usize;
        while self.content.len() <= page {
            self.content.push(Content::new());
            self.used.push(Vec::new());
        }
        let on_page = y - page as f32 * self.stride + self.margin;
        (page, (self.page_h - on_page) * PT)
    }

    fn x(&self, x: f32) -> f32 {
        (x + self.margin) * PT
    }

    /// Fills a rectangle given in column coordinates.
    fn fill(&mut self, r: egui::Rect, c: Color32) {
        if c.a() == 0 {
            return;
        }
        let (page, top) = self.at(r.min.y);
        let x = self.x(r.min.x);
        let (red, g, b) = rgb(blend(c));
        self.content[page].set_fill_rgb(red, g, b).rect(x, top - r.height() * PT, r.width() * PT, r.height() * PT).fill_nonzero();
    }

    fn line(&mut self, a: Pos2, b: Pos2, width: f32, c: Color32) {
        let (page, ya) = self.at(a.y);
        let yb = ya - (b.y - a.y) * PT;
        let (xa, xb) = (self.x(a.x), self.x(b.x));
        let (red, g, bl) = rgb(blend(c));
        self.content[page].set_stroke_rgb(red, g, bl).set_line_width(width * PT).move_to(xa, ya).line_to(xb, yb).stroke();
    }

    fn font(&mut self, key: (usize, bool, bool)) -> usize {
        if let Some(&i) = self.by_face.get(&key) {
            return i;
        }
        let face = fonts::faces().get(key.0, key.1, key.2).clone();
        let i = self.fonts.len();
        self.fonts.push(Font { face, name: format!("F{i}"), remap: GlyphRemapper::new(), glyphs: BTreeMap::new() });
        self.by_face.insert(key, i);
        i
    }

    /// Draws a galley whose top left is at `origin` in column coordinates.
    fn galley(&mut self, origin: Pos2, galley: &Galley, tint: Option<Color32>) {
        let text = &galley.job.text;
        let sections = &galley.job.sections;
        let mut chars = text.char_indices().peekable();
        for row in &galley.rows {
            let mut runs: Vec<(f32, f32, f32, usize)> = Vec::new();
            for g in &row.row.glyphs {
                // Glyphs follow the text in order; wrap points and newlines have no glyph.
                let byte = loop {
                    match chars.next() {
                        Some((b, c)) if c == g.chr => break Some(b),
                        Some(_) => {}
                        None => break None,
                    }
                };
                let Some(byte) = byte else { return };
                let Some(si) = sections.iter().position(|s| s.byte_range.contains(&egui::epaint::text::ByteIndex(byte))) else { continue };
                let format = &sections[si].format;
                let base = origin + row.pos.to_vec2() + g.pos.to_vec2();
                if format.background.a() > 0 {
                    let top = origin.y + row.pos.y;
                    self.fill(egui::Rect::from_min_size(pos2(base.x, top), vec2(g.advance_width, row.row.size.y)), format.background);
                }
                if let Some(last) = runs.last_mut().filter(|r| r.3 == si && (r.1 - base.x).abs() < 0.5) {
                    last.1 = base.x + g.advance_width;
                } else {
                    runs.push((base.x, base.x + g.advance_width, base.y, si));
                }
                if g.chr.is_whitespace() {
                    continue;
                }
                self.glyph(base, g.chr, format, tint);
            }
            for (x0, x1, y, si) in runs {
                let f = &sections[si].format;
                let size = f.font_id.size;
                if f.underline.width > 0.0 {
                    self.line(pos2(x0, y + size * 0.12), pos2(x1, y + size * 0.12), f.underline.width, f.underline.color);
                }
                if f.strikethrough.width > 0.0 {
                    self.line(pos2(x0, y - size * 0.3), pos2(x1, y - size * 0.3), f.strikethrough.width, f.strikethrough.color);
                }
            }
        }
    }

    fn glyph(&mut self, base: Pos2, chr: char, format: &egui::TextFormat, tint: Option<Color32>) {
        let mut key = face_key(&format.font_id.family);
        let mut fi = self.font(key);
        let mut gid = glyph_of(&self.fonts[fi].face, chr);
        if gid.is_none() {
            // The document font lacks this letter: egui drew it from Geist.
            key = (usize::MAX, key.1, false);
            if !self.by_face.contains_key(&key) {
                let face = fonts::fallback(key.1);
                self.by_face.insert(key, self.fonts.len());
                self.fonts.push(Font { name: format!("F{}", self.fonts.len()), face, remap: GlyphRemapper::new(), glyphs: BTreeMap::new() });
            }
            fi = self.by_face[&key];
            gid = glyph_of(&self.fonts[fi].face, chr);
        }
        let Some((old, width)) = gid else { return };
        let font = &mut self.fonts[fi];
        let new = font.remap.remap(old);
        font.glyphs.insert(new, (chr, width));
        let name = font.name.clone();
        let skew = if format.italics { 0.2 } else { 0.0 };
        let (page, y) = self.at(base.y);
        let x = self.x(base.x);
        let (r, g, b) = rgb(blend(tint.unwrap_or(format.color)));
        let c = &mut self.content[page];
        c.begin_text()
            .set_fill_rgb(r, g, b)
            .set_font(Name(name.as_bytes()), format.font_id.size * PT)
            .set_text_matrix([1.0, 0.0, skew, 1.0, x, y])
            .show(Str(&new.to_be_bytes()))
            .end_text();
    }

    fn image(&mut self, src: &str, img: Arc<egui::ColorImage>, r: egui::Rect) {
        let i = match self.images.iter().position(|(s, _)| s == src) {
            Some(i) => i,
            None => {
                self.images.push((src.to_string(), img));
                self.images.len() - 1
            }
        };
        let (page, top) = self.at(r.min.y);
        if !self.used[page].contains(&i) {
            self.used[page].push(i);
        }
        let x = self.x(r.min.x);
        let name = format!("Im{i}");
        self.content[page]
            .save_state()
            .transform([r.width() * PT, 0.0, 0.0, r.height() * PT, x, top - r.height() * PT])
            .x_object(Name(name.as_bytes()))
            .restore_state();
    }
}

/// Colours with alpha drawn on white paper.
fn blend(c: Color32) -> Color32 {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    if a == 255 {
        return c;
    }
    let t = f32::from(a) / 255.0;
    let mix = |v: u8| (f32::from(v) * t + 255.0 * (1.0 - t)).round() as u8;
    Color32::from_rgb(mix(r), mix(g), mix(b))
}

/// The glyph of a letter in a face, and its width in 1/1000 em.
fn glyph_of(face: &Face, chr: char) -> Option<(u16, f32)> {
    let f = ttf_parser::Face::parse(&face.data, face.index).ok()?;
    let gid = f.glyph_index(chr)?;
    let adv = f.glyph_hor_advance(gid).unwrap_or(0);
    Some((gid.0, f32::from(adv) * 1000.0 / f32::from(f.units_per_em())))
}

/// The document as a PDF file.
pub fn export(ctx: &egui::Context, d: &Document, images: &Images) -> Result<Vec<u8>, String> {
    let lay = layout::build(&d.doc, d.page_size, &(ctx, images), None);
    let (page_w, page_h, margin) = lay.page_px();
    let col_w = page_w - 2.0 * margin;
    let mut pg = Pages {
        content: Vec::new(),
        page_h,
        stride: lay.stride(),
        margin,
        fonts: Vec::new(),
        by_face: HashMap::new(),
        images: Vec::new(),
        used: Vec::new(),
    };
    pg.at((lay.pages.max(1) - 1) as f32 * pg.stride);
    for pl in &lay.placed {
        let top = pos2(0.0, pl.y);
        match &pl.look {
            Look::Text { galley, marker, quote, code } => {
                let mut at = pos2(pl.x, pl.y);
                if *code {
                    pg.fill(egui::Rect::from_min_size(top, vec2(col_w, pl.height)), layout::CODE_BG);
                    at.y += 0.7 * 9.5 * PX_PER_PT;
                }
                if *quote {
                    pg.fill(egui::Rect::from_min_size(top, vec2(3.0, pl.height)), LINE);
                }
                if let Some((text, font, color)) = marker
                    && let Some(row) = galley.rows.first()
                {
                    let m = ctx.fonts_mut(|f| f.layout_no_wrap(text.clone(), font.clone(), *color));
                    let r = row.rect();
                    let x = at.x - 0.45 * BASE_PT * PX_PER_PT - m.size().x;
                    let y = at.y + r.max.y - r.height() * 0.5 - m.size().y * 0.5;
                    pg.galley(pos2(x, y), &m, None);
                }
                pg.galley(at + vec2(layout::anchor(galley), 0.0), galley, None);
            }
            Look::PageBreak => {}
            Look::Rule => pg.line(top, top + vec2(col_w, 0.0), 1.0, LINE),
            Look::Table(cells) => {
                for c in cells {
                    let r = c.rect.translate(top.to_vec2());
                    if c.header {
                        pg.fill(r, TH_BG);
                    }
                    for (a, b) in [(r.left_top(), r.right_top()), (r.left_bottom(), r.right_bottom()), (r.left_top(), r.left_bottom()), (r.right_top(), r.right_bottom())] {
                        pg.line(a, b, 1.0, LINE);
                    }
                    for (gy, g) in &c.galleys {
                        pg.galley(r.min + vec2(0.5 * BASE_PT * PX_PER_PT + layout::anchor(g), *gy), g, None);
                    }
                }
            }
            Look::Image { src, alt } => {
                let r = egui::Rect::from_min_size(top, vec2(pl.width, pl.height));
                match images.ready(src) {
                    Some(img) => pg.image(src, img.pixels.clone(), r),
                    None => {
                        pg.fill(r, Color32::from_rgb(0xee, 0xee, 0xee));
                        let font = fonts::font_id(fonts::DEFAULT_FONT, false, false, 9.0 * PX_PER_PT);
                        let g = ctx.fonts_mut(|f| f.layout_no_wrap(if alt.is_empty() { "Image".into() } else { alt.clone() }, font, MUTED));
                        pg.galley(r.center() - g.size() / 2.0, &g, None);
                    }
                }
            }
            Look::Unknown(g) => pg.galley(top, g, Some(MUTED)),
        }
    }
    Ok(write(pg, d, page_w * PT, page_h * PT))
}

fn write(pg: Pages, d: &Document, w: f32, h: f32) -> Vec<u8> {
    let mut pdf = Pdf::new();
    let mut next = 1;
    let mut id = || {
        next += 1;
        Ref::new(next - 1)
    };
    let catalog = id();
    let tree = id();
    let info = id();
    let page_ids: Vec<(Ref, Ref)> = pg.content.iter().map(|_| (id(), id())).collect();
    let font_ids: Vec<[Ref; 5]> = pg.fonts.iter().map(|_| [id(), id(), id(), id(), id()]).collect();
    let image_ids: Vec<(Ref, Ref)> = pg.images.iter().map(|_| (id(), id())).collect();

    pdf.catalog(catalog).pages(tree);
    pdf.document_info(info).title(TextStr(&d.shown_title())).creator(TextStr("Soroi Docs"));
    pdf.pages(tree).kids(page_ids.iter().map(|p| p.0)).count(page_ids.len() as i32);

    for (i, (content, (page_id, content_id))) in pg.content.into_iter().zip(&page_ids).enumerate() {
        let mut page = pdf.page(*page_id);
        page.media_box(Rect::new(0.0, 0.0, w, h)).parent(tree).contents(*content_id);
        let mut res = page.resources();
        let mut fonts = res.fonts();
        for (f, ids) in pg.fonts.iter().zip(&font_ids) {
            fonts.pair(Name(f.name.as_bytes()), ids[0]);
        }
        fonts.finish();
        let mut xs = res.x_objects();
        for &im in &pg.used[i] {
            xs.pair(Name(format!("Im{im}").as_bytes()), image_ids[im].0);
        }
        xs.finish();
        res.finish();
        page.finish();
        let bytes = miniz_oxide::deflate::compress_to_vec_zlib(&content.finish(), 6);
        pdf.stream(*content_id, &bytes).filter(Filter::FlateDecode);
    }

    for (i, (f, ids)) in pg.fonts.iter().zip(&font_ids).enumerate() {
        let [type0, cid, desc, file, cmap] = *ids;
        let Ok(parsed) = ttf_parser::Face::parse(&f.face.data, f.face.index) else { continue };
        let upem = f32::from(parsed.units_per_em());
        let scale = |v: i16| f32::from(v) * 1000.0 / upem;
        let base = parsed
            .names()
            .into_iter()
            .filter(|n| n.name_id == ttf_parser::name_id::POST_SCRIPT_NAME)
            .find_map(|n| n.to_string())
            .unwrap_or_else(|| format!("Font{}", f.name))
            .replace(|c: char| !c.is_ascii_alphanumeric() && c != '-', "");
        // Subset fonts get a six-letter tag, unique per font in this file.
        let tag: String = (0..6u32).map(|k| (b'A' + ((i as u32 / 26u32.pow(k)) % 26) as u8) as char).collect();
        let base = format!("{tag}+{base}");
        let sub = subsetter::subset(&f.face.data, f.face.index, &f.remap).unwrap_or_default();
        let cff = sub.starts_with(b"OTTO");

        pdf.type0_font(type0).base_font(Name(base.as_bytes())).encoding_predefined(Name(b"Identity-H")).descendant_font(cid).to_unicode(cmap);
        let mut c = pdf.cid_font(cid);
        c.subtype(if cff { CidFontType::Type0 } else { CidFontType::Type2 })
            .base_font(Name(base.as_bytes()))
            .system_info(SystemInfo { registry: Str(b"Adobe"), ordering: Str(b"Identity"), supplement: 0 })
            .font_descriptor(desc)
            .default_width(0.0);
        if !cff {
            c.cid_to_gid_map_predefined(Name(b"Identity"));
        }
        let mut widths = c.widths();
        for (gid, (_, w)) in &f.glyphs {
            widths.consecutive(*gid, [*w]);
        }
        widths.finish();
        c.finish();

        let bbox = parsed.global_bounding_box();
        let mut flags = FontFlags::NON_SYMBOLIC;
        if parsed.is_monospaced() {
            flags |= FontFlags::FIXED_PITCH;
        }
        if parsed.is_italic() || f.face.fake_italic {
            flags |= FontFlags::ITALIC;
        }
        let mut fd = pdf.font_descriptor(desc);
        fd.name(Name(base.as_bytes()))
            .flags(flags)
            .bbox(Rect::new(scale(bbox.x_min), scale(bbox.y_min), scale(bbox.x_max), scale(bbox.y_max)))
            .italic_angle(parsed.italic_angle())
            .ascent(scale(parsed.ascender()))
            .descent(scale(parsed.descender()))
            .cap_height(scale(parsed.capital_height().unwrap_or(parsed.ascender())))
            .stem_v(80.0);
        if cff {
            fd.font_file3(file);
        } else {
            fd.font_file2(file);
        }
        fd.finish();

        let packed = miniz_oxide::deflate::compress_to_vec_zlib(&sub, 6);
        let mut s = pdf.stream(file, &packed);
        s.filter(Filter::FlateDecode);
        if cff {
            s.pair(Name(b"Subtype"), Name(b"OpenType"));
        }
        s.finish();

        let mut map = UnicodeCmap::new(Name(b"Custom"), SystemInfo { registry: Str(b"Adobe"), ordering: Str(b"UCS"), supplement: 0 });
        for (gid, (ch, _)) in &f.glyphs {
            map.pair(*gid, *ch);
        }
        let map = map.finish();
        pdf.cmap(cmap, &map);
    }

    for ((_, img), (im, mask)) in pg.images.iter().zip(&image_ids) {
        let [iw, ih] = img.size;
        let mut rgb = Vec::with_capacity(iw * ih * 3);
        let mut alpha = Vec::with_capacity(iw * ih);
        for p in &img.pixels {
            let [r, g, b, a] = p.to_srgba_unmultiplied();
            rgb.extend([r, g, b]);
            alpha.push(a);
        }
        let opaque = alpha.iter().all(|&a| a == 255);
        let rgb = miniz_oxide::deflate::compress_to_vec_zlib(&rgb, 6);
        let mut x = pdf.image_xobject(*im, &rgb);
        x.width(iw as i32).height(ih as i32).bits_per_component(8);
        x.filter(Filter::FlateDecode);
        x.color_space().device_rgb();
        if !opaque {
            x.s_mask(*mask);
        }
        x.finish();
        if !opaque {
            let alpha = miniz_oxide::deflate::compress_to_vec_zlib(&alpha, 6);
            let mut m = pdf.image_xobject(*mask, &alpha);
            m.width(iw as i32).height(ih as i32).bits_per_component(8);
            m.filter(Filter::FlateDecode);
            m.color_space().device_gray();
            m.finish();
        }
    }
    pdf.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::edit::Pos;
    use crate::doc::{Block, Kind, Style};

    #[test]
    fn writes_text_as_text() {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let mut d = Document::new("Offer");
        d.doc.insert_text(Pos::new(0, 0), "Hello PDF\nSecond page", &Style::default());
        d.doc.set_kind(Pos::new(0, 0), Pos::new(0, 0), &Kind::Heading(1));
        d.doc.insert_page_break(Pos::new(1, 0));
        assert!(d.doc.blocks.iter().any(|b| matches!(b, Block::PageBreak)));
        let mut bytes = Vec::new();
        let mut out = ctx.run_ui(Default::default(), |ui| bytes = export(ui.ctx(), &d, &Images::default()).unwrap());
        out.textures_delta.clear();
        assert!(bytes.starts_with(b"%PDF-"));
        let text = String::from_utf8_lossy(&bytes);
        assert_eq!(text.matches("/Type /Page\n").count() + text.matches("/Type /Page/").count() + text.matches("/Type /Page ").count(), 2, "two pages");
        assert!(text.contains("/FontFile"));
        assert!(text.contains("Identity-H"));
    }
}

