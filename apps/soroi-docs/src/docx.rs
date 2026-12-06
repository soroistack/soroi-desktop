//! Word files. Export writes the doc with real Word styles, lists, tables, links and images.
//! Import reads paragraphs, headings, lists, runs, tables, page breaks and images; the rest of a
//! Word file (headers, footnotes, text boxes, comments) is dropped.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::doc::json::{cell_paras, doc_json, doc_of};
use crate::doc::{Align, Block, Doc, Kind, Para, Style};
use crate::fonts::{FONTS, font_of};
use crate::images::{Images, encode_base64};
use crate::layout::{PageSize, points_of};
use crate::model::Document;

// ---- Export ----

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // XML 1.0 has no other control characters.
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
    out
}

/// `#c00000` as Word's `C00000`.
fn hex(css: &str) -> Option<String> {
    let c = crate::layout::color_of(css)?;
    Some(format!("{:02X}{:02X}{:02X}", c.r(), c.g(), c.b()))
}

struct Out<'a> {
    xml: String,
    rels: Vec<(String, String, bool)>,
    media: Vec<(String, Vec<u8>)>,
    images: &'a Images,
    /// numbering.xml `w:num` entries: (abstract id, start).
    nums: Vec<(u32, u32)>,
}

impl Out<'_> {
    fn rel(&mut self, kind: &str, target: String, external: bool) -> String {
        let id = format!("rId{}", 10 + self.rels.len());
        self.rels.push((kind.to_string(), target, external));
        id
    }

    fn run_props(&mut self, st: &Style, code: bool) -> String {
        let mut p = String::new();
        let font = if code || st.code { Some("Courier New") } else { st.font.as_deref().map(|f| FONTS[font_of(Some(f))].0) };
        if let Some(f) = font {
            let _ = write!(p, r#"<w:rFonts w:ascii="{f}" w:hAnsi="{f}" w:cs="{f}" w:eastAsia="{f}"/>"#);
        }
        if st.bold {
            p.push_str("<w:b/><w:bCs/>");
        }
        if st.italic {
            p.push_str("<w:i/><w:iCs/>");
        }
        if st.strike {
            p.push_str("<w:strike/>");
        }
        if let Some(c) = st.color.as_deref().and_then(hex) {
            let _ = write!(p, r#"<w:color w:val="{c}"/>"#);
        } else if st.link.is_some() {
            p.push_str(r#"<w:color w:val="2457C5"/>"#);
        }
        if let Some(pt) = points_of(st.size.as_deref()) {
            let _ = write!(p, r#"<w:sz w:val="{0}"/><w:szCs w:val="{0}"/>"#, (pt * 2.0).round() as u32);
        }
        if st.underline || st.link.is_some() {
            p.push_str(r#"<w:u w:val="single"/>"#);
        }
        if let Some(h) = &st.highlight {
            let fill = if h.is_empty() { Some("FFF59D".to_string()) } else { hex(h) };
            if let Some(f) = fill {
                let _ = write!(p, r#"<w:shd w:val="clear" w:color="auto" w:fill="{f}"/>"#);
            }
        }
        if p.is_empty() { p } else { format!("<w:rPr>{p}</w:rPr>") }
    }

    fn runs(&mut self, para: &Para) {
        let code = matches!(para.kind, Kind::Code { .. });
        let mut open_link: Option<Arc<str>> = None;
        for (text, st) in para.runs() {
            if open_link != st.link {
                if open_link.is_some() {
                    self.xml.push_str("</w:hyperlink>");
                }
                if let Some(href) = st.href() {
                    let id = self.rel("http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink", href, true);
                    let _ = write!(self.xml, r#"<w:hyperlink r:id="{id}">"#);
                    open_link = st.link.clone();
                } else {
                    open_link = None;
                }
            }
            let props = self.run_props(st, code);
            let _ = write!(self.xml, "<w:r>{props}");
            let mut piece = String::new();
            let flush = |xml: &mut String, piece: &mut String| {
                if !piece.is_empty() {
                    let _ = write!(xml, r#"<w:t xml:space="preserve">{}</w:t>"#, esc(piece));
                    piece.clear();
                }
            };
            for c in text.chars() {
                match c {
                    '\n' => {
                        flush(&mut self.xml, &mut piece);
                        self.xml.push_str("<w:br/>");
                    }
                    '\t' => {
                        flush(&mut self.xml, &mut piece);
                        self.xml.push_str("<w:tab/>");
                    }
                    c => piece.push(c),
                }
            }
            flush(&mut self.xml, &mut piece);
            self.xml.push_str("</w:r>");
        }
        if open_link.is_some() {
            self.xml.push_str("</w:hyperlink>");
        }
    }

    fn para(&mut self, para: &Para, num: Option<u32>) {
        let mut pp = String::new();
        let style = match &para.kind {
            Kind::Heading(n) => Some(format!("Heading{n}")),
            Kind::Quote => Some("Quote".into()),
            Kind::Code { .. } => Some("Code".into()),
            Kind::Item { .. } => Some("ListParagraph".into()),
            Kind::Paragraph => None,
        };
        if let Some(s) = style {
            let _ = write!(pp, r#"<w:pStyle w:val="{s}"/>"#);
        }
        if let (Some(id), Kind::Item { depth, .. }) = (num, &para.kind) {
            let _ = write!(pp, r#"<w:numPr><w:ilvl w:val="{depth}"/><w:numId w:val="{id}"/></w:numPr>"#);
        }
        let jc = match para.align {
            Some(Align::Center) => Some("center"),
            Some(Align::Right) => Some("right"),
            Some(Align::Justify) => Some("both"),
            _ => None,
        };
        if let Some(j) = jc {
            let _ = write!(pp, r#"<w:jc w:val="{j}"/>"#);
        }
        self.xml.push_str("<w:p>");
        if !pp.is_empty() {
            let _ = write!(self.xml, "<w:pPr>{pp}</w:pPr>");
        }
        self.runs(para);
        self.xml.push_str("</w:p>");
    }

    fn table(&mut self, node: &Value, width_twips: u32) {
        let rows = node["content"].as_array().map(Vec::as_slice).unwrap_or_default();
        let cols = rows.iter().map(|r| r["content"].as_array().map_or(0, |c| c.iter().map(|c| c["attrs"]["colspan"].as_u64().unwrap_or(1) as u32).sum())).max().unwrap_or(1).max(1);
        let col_w = width_twips / cols;
        let border = r#"w:val="single" w:sz="4" w:space="0" w:color="BFBFBF""#;
        let _ = write!(
            self.xml,
            r#"<w:tbl><w:tblPr><w:tblW w:w="{width_twips}" w:type="dxa"/><w:tblBorders><w:top {border}/><w:left {border}/><w:bottom {border}/><w:right {border}/><w:insideH {border}/><w:insideV {border}/></w:tblBorders><w:tblLayout w:type="fixed"/><w:tblCellMar><w:left w:w="110" w:type="dxa"/><w:right w:w="110" w:type="dxa"/></w:tblCellMar></w:tblPr><w:tblGrid>"#
        );
        for _ in 0..cols {
            let _ = write!(self.xml, r#"<w:gridCol w:w="{col_w}"/>"#);
        }
        self.xml.push_str("</w:tblGrid>");
        for r in rows {
            self.xml.push_str("<w:tr>");
            for c in r["content"].as_array().map(Vec::as_slice).unwrap_or_default() {
                let span = c["attrs"]["colspan"].as_u64().unwrap_or(1).max(1) as u32;
                let header = c["type"] == "tableHeader";
                let _ = write!(self.xml, r#"<w:tc><w:tcPr><w:tcW w:w="{}" w:type="dxa"/>"#, col_w * span);
                if span > 1 {
                    let _ = write!(self.xml, r#"<w:gridSpan w:val="{span}"/>"#);
                }
                if header {
                    self.xml.push_str(r#"<w:shd w:val="clear" w:color="auto" w:fill="F5F5F5"/>"#);
                }
                self.xml.push_str("</w:tcPr>");
                let mut paras = cell_paras(c);
                if paras.is_empty() {
                    paras.push(Para::new(Kind::Paragraph));
                }
                for mut p in paras {
                    if header {
                        p.restyle(0, usize::MAX, &|s| s.bold = true);
                    }
                    self.para(&p, None);
                }
                self.xml.push_str("</w:tc>");
            }
            self.xml.push_str("</w:tr>");
        }
        self.xml.push_str("</w:tbl>");
    }

    fn image(&mut self, node: &Value, max_w: f32) {
        let src = node["attrs"]["src"].as_str().unwrap_or("");
        let Some(img) = self.images.ready(src) else {
            let alt = node["attrs"]["alt"].as_str().unwrap_or("Image");
            let _ = write!(self.xml, r#"<w:p><w:r><w:t xml:space="preserve">[{}]</w:t></w:r></w:p>"#, esc(alt));
            return;
        };
        let [pw, ph] = img.pixels.size;
        let want = node["attrs"]["width"].as_f64().map(|w| w as f32).unwrap_or(pw as f32).min(max_w);
        let h = want * ph as f32 / pw.max(1) as f32;
        // Word reads PNG, JPEG and GIF as they are; other formats become PNG.
        let (ext, bytes) = match img.bytes.get(..4) {
            Some([0x89, b'P', ..]) => ("png", (*img.bytes).clone()),
            Some([0xff, 0xd8, ..]) => ("jpeg", (*img.bytes).clone()),
            Some([b'G', b'I', b'F', ..]) => ("gif", (*img.bytes).clone()),
            _ => ("png", encode_png(&img.pixels)),
        };
        let n = self.media.len() + 1;
        let name = format!("image{n}.{ext}");
        self.media.push((name.clone(), bytes));
        let id = self.rel("http://schemas.openxmlformats.org/officeDocument/2006/relationships/image", format!("media/{name}"), false);
        let (cx, cy) = ((want * 9525.0) as u64, (h * 9525.0) as u64);
        let alt = esc(node["attrs"]["alt"].as_str().unwrap_or(""));
        let _ = write!(
            self.xml,
            r#"<w:p><w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{cx}" cy="{cy}"/><wp:docPr id="{n}" name="Picture {n}" descr="{alt}"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="{n}" name="{name}"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="{id}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#
        );
    }
}

fn encode_png(img: &eframe::egui::ColorImage) -> Vec<u8> {
    let mut out = Vec::new();
    let [w, h] = img.size;
    let mut enc = png::Encoder::new(&mut out, w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
    if let Ok(mut wr) = enc.write_header() {
        let _ = wr.write_image_data(&bytes);
    }
    out
}

fn numbering(nums: &[(u32, u32)]) -> String {
    let mut x = String::from(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">"#);
    for (id, ordered) in [(0, false), (1, true)] {
        let _ = write!(x, r#"<w:abstractNum w:abstractNumId="{id}"><w:multiLevelType w:val="hybridMultilevel"/>"#);
        for lvl in 0..9 {
            let indent = 360 * (lvl + 1) + 360;
            let (fmt, text, font) = if ordered {
                ("decimal", format!("%{}.", lvl + 1), "")
            } else if lvl == 0 {
                ("bullet", "•".to_string(), r#"<w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial"/></w:rPr>"#)
            } else {
                ("bullet", "◦".to_string(), r#"<w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial"/></w:rPr>"#)
            };
            let _ = write!(
                x,
                r#"<w:lvl w:ilvl="{lvl}"><w:start w:val="1"/><w:numFmt w:val="{fmt}"/><w:lvlText w:val="{text}"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="{indent}" w:hanging="360"/></w:pPr>{font}</w:lvl>"#
            );
        }
        x.push_str("</w:abstractNum>");
    }
    for (i, (abs, start)) in nums.iter().enumerate() {
        let _ = write!(x, r#"<w:num w:numId="{}"><w:abstractNumId w:val="{abs}"/>"#, i + 1);
        if *abs == 1 {
            let _ = write!(x, r#"<w:lvlOverride w:ilvl="0"><w:startOverride w:val="{start}"/></w:lvlOverride>"#);
        }
        x.push_str("</w:num>");
    }
    x.push_str("</w:numbering>");
    x
}

const STYLES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial" w:cs="Arial" w:eastAsia="Arial"/><w:color w:val="1B1D22"/><w:sz w:val="22"/><w:szCs w:val="22"/><w:lang w:val="en-US"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:before="0" w:after="132" w:line="348" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults>
<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>
<w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="440" w:after="160" w:line="300" w:lineRule="auto"/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:sz w:val="40"/><w:szCs w:val="40"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="352" w:after="132" w:line="300" w:lineRule="auto"/><w:outlineLvl w:val="1"/></w:pPr><w:rPr><w:sz w:val="32"/><w:szCs w:val="32"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Heading3"><w:name w:val="heading 3"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="297" w:after="132" w:line="300" w:lineRule="auto"/><w:outlineLvl w:val="2"/></w:pPr><w:rPr><w:b/><w:bCs/><w:sz w:val="27"/><w:szCs w:val="27"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Heading4"><w:name w:val="heading 4"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="264" w:after="132" w:line="300" w:lineRule="auto"/><w:outlineLvl w:val="3"/></w:pPr><w:rPr><w:b/><w:bCs/><w:color w:val="5B5E66"/><w:sz w:val="24"/><w:szCs w:val="24"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:pBdr><w:left w:val="single" w:sz="18" w:space="12" w:color="D1D2D4"/></w:pBdr><w:ind w:left="360"/></w:pPr><w:rPr><w:color w:val="5B5E66"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="Code"><w:name w:val="Code"/><w:basedOn w:val="Normal"/><w:pPr><w:shd w:val="clear" w:color="auto" w:fill="F2F2F2"/><w:spacing w:line="372" w:lineRule="auto"/></w:pPr><w:rPr><w:rFonts w:ascii="Courier New" w:hAnsi="Courier New" w:cs="Courier New"/><w:sz w:val="19"/><w:szCs w:val="19"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="ListParagraph"><w:name w:val="List Paragraph"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:spacing w:after="44"/><w:contextualSpacing/></w:pPr></w:style>
<w:style w:type="table" w:default="1" w:styleId="TableNormal"><w:name w:val="Normal Table"/><w:tblPr><w:tblInd w:w="0" w:type="dxa"/><w:tblCellMar><w:top w:w="0" w:type="dxa"/><w:left w:w="108" w:type="dxa"/><w:bottom w:w="0" w:type="dxa"/><w:right w:w="108" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style>
</w:styles>"#;

/// The document as a .docx file.
pub fn export(d: &Document, images: &Images) -> Result<Vec<u8>, String> {
    let (w_mm, h_mm) = d.page_size.mm();
    let twips = |mm: f32| (mm / 25.4 * 1440.0).round() as u32;
    let content_twips = twips(w_mm) - 2 * 1440;
    let content_px = (w_mm - 2.0 * 25.4) * crate::layout::PX_PER_MM;
    let mut out = Out { xml: String::new(), rels: Vec::new(), media: Vec::new(), images, nums: Vec::new() };
    let blocks = &d.doc.blocks;
    let mut list_num: Option<u32> = None;
    for (i, b) in blocks.iter().enumerate() {
        match b {
            Block::Para(p) => {
                let num = if let Kind::Item { ordered, depth, start } = p.kind {
                    let prev = i.checked_sub(1).and_then(|j| blocks[j].para()).map(|q| &q.kind);
                    let continues = matches!(prev, Some(Kind::Item { ordered: o, depth: pd, .. }) if *o == ordered || *pd > 0 || depth > 0);
                    if !continues || list_num.is_none() {
                        out.nums.push((u32::from(ordered), start.max(1)));
                        list_num = Some(out.nums.len() as u32);
                    }
                    list_num
                } else {
                    list_num = None;
                    None
                };
                out.para(p, num);
            }
            Block::PageBreak => out.xml.push_str(r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#),
            Block::Rule => out.xml.push_str(r#"<w:p><w:pPr><w:pBdr><w:bottom w:val="single" w:sz="6" w:space="1" w:color="D1D2D4"/></w:pBdr></w:pPr></w:p>"#),
            Block::Other(v) => match v["type"].as_str() {
                Some("table") => out.table(v, content_twips),
                Some("image") => out.image(v, content_px),
                _ => {
                    for p in cell_paras(&json!({ "content": [v.as_ref()] })) {
                        out.para(&p, None);
                    }
                }
            },
        }
        if !matches!(b, Block::Para(_)) {
            list_num = None;
        }
    }
    let body = std::mem::take(&mut out.xml);
    let document = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><w:body>{body}<w:sectPr><w:pgSz w:w="{}" w:h="{}"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr></w:body></w:document>"#,
        twips(w_mm),
        twips(h_mm)
    );
    let mut rels = String::from(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering" Target="numbering.xml"/>"#);
    for (i, (kind, target, external)) in out.rels.iter().enumerate() {
        let mode = if *external { r#" TargetMode="External""# } else { "" };
        let _ = write!(rels, r#"<Relationship Id="rId{}" Type="{kind}" Target="{}"{mode}/>"#, 10 + i, esc(target));
    }
    rels.push_str("</Relationships>");
    let title = esc(&d.shown_title());
    let core = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{title}</dc:title><dc:creator>Soroi Docs</dc:creator></cp:coreProperties>"#
    );
    let types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="jpeg" ContentType="image/jpeg"/><Default Extension="gif" ContentType="image/gif"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/></Types>"#;
    let root_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/></Relationships>"#;
    let numbering = numbering(&out.nums);
    let media: Vec<(String, Vec<u8>)> = out.media.iter().map(|(n, b)| (format!("word/media/{n}"), b.clone())).collect();
    let mut entries: Vec<(&str, &[u8])> = vec![
        ("[Content_Types].xml", types.as_bytes()),
        ("_rels/.rels", root_rels.as_bytes()),
        ("docProps/core.xml", core.as_bytes()),
        ("word/document.xml", document.as_bytes()),
        ("word/styles.xml", STYLES.as_bytes()),
        ("word/numbering.xml", numbering.as_bytes()),
        ("word/_rels/document.xml.rels", rels.as_bytes()),
    ];
    for (n, b) in &media {
        entries.push((n, b));
    }
    Ok(crate::zip::write(&entries))
}

// ---- Import ----

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn wattr<'a>(n: roxmltree::Node<'a, 'a>, name: &str) -> Option<&'a str> {
    n.attribute((W, name))
}

fn child<'a>(n: roxmltree::Node<'a, 'a>, name: &str) -> Option<roxmltree::Node<'a, 'a>> {
    n.children().find(|c| c.is_element() && c.tag_name().name() == name && c.tag_name().namespace() == Some(W))
}

/// An on/off property like `<w:b/>` or `<w:b w:val="0"/>`.
fn on(n: Option<roxmltree::Node>) -> bool {
    n.is_some_and(|n| !matches!(wattr(n, "val"), Some("0" | "false" | "none")))
}

/// Word's named highlight colours.
fn highlight_hex(name: &str) -> Option<&'static str> {
    Some(match name {
        "yellow" => "#fff59d",
        "green" | "darkGreen" => "#c8e6c9",
        "cyan" | "darkCyan" => "#b2ebf2",
        "magenta" | "darkMagenta" => "#f8bbd0",
        "blue" | "darkBlue" => "#bbdefb",
        "red" | "darkRed" => "#ffcdd2",
        "lightGray" | "darkGray" => "#eeeeee",
        _ => return None,
    })
}

struct Reader<'a> {
    /// Style id to heading level, or 0 for a quote style.
    styles: HashMap<String, u8>,
    /// (numId, ilvl) to whether it counts with numbers.
    ordered: HashMap<(String, u8), bool>,
    starts: HashMap<String, u32>,
    rels: HashMap<String, String>,
    files: &'a HashMap<String, Vec<u8>>,
}

fn read_styles(xml: &str) -> HashMap<String, u8> {
    let mut out = HashMap::new();
    let Ok(doc) = roxmltree::Document::parse(xml) else { return out };
    for s in doc.descendants().filter(|n| n.tag_name().name() == "style") {
        let Some(id) = wattr(s, "styleId") else { continue };
        let name = child(s, "name").and_then(|n| wattr(n, "val")).unwrap_or("").to_ascii_lowercase();
        let level = if let Some(n) = name.strip_prefix("heading ") {
            n.trim().parse::<u8>().ok().map(|l| l.clamp(1, 4))
        } else if name == "title" {
            Some(1)
        } else if name == "subtitle" {
            Some(2)
        } else if name.contains("quote") {
            Some(0)
        } else {
            None
        };
        if let Some(l) = level {
            out.insert(id.to_string(), l);
        }
    }
    out
}

fn read_numbering(xml: &str) -> (HashMap<(String, u8), bool>, HashMap<String, u32>) {
    let mut ordered = HashMap::new();
    let mut starts = HashMap::new();
    let Ok(doc) = roxmltree::Document::parse(xml) else { return (ordered, starts) };
    let mut abstracts: HashMap<String, HashMap<u8, (bool, u32)>> = HashMap::new();
    for a in doc.descendants().filter(|n| n.tag_name().name() == "abstractNum") {
        let Some(id) = wattr(a, "abstractNumId") else { continue };
        let mut levels = HashMap::new();
        for l in a.children().filter(|n| n.tag_name().name() == "lvl") {
            let ilvl: u8 = wattr(l, "ilvl").and_then(|v| v.parse().ok()).unwrap_or(0);
            let fmt = child(l, "numFmt").and_then(|n| wattr(n, "val")).unwrap_or("bullet");
            let start = child(l, "start").and_then(|n| wattr(n, "val")).and_then(|v| v.parse().ok()).unwrap_or(1);
            levels.insert(ilvl, (!matches!(fmt, "bullet" | "none"), start));
        }
        abstracts.insert(id.to_string(), levels);
    }
    for n in doc.descendants().filter(|n| n.tag_name().name() == "num") {
        let Some(id) = wattr(n, "numId") else { continue };
        let Some(abs) = child(n, "abstractNumId").and_then(|a| wattr(a, "val")) else { continue };
        for (ilvl, (ord, start)) in abstracts.get(abs).cloned().unwrap_or_default() {
            ordered.insert((id.to_string(), ilvl), ord);
            if ilvl == 0 {
                starts.insert(id.to_string(), start);
            }
        }
        for o in n.children().filter(|c| c.tag_name().name() == "lvlOverride") {
            if wattr(o, "ilvl") == Some("0")
                && let Some(s) = child(o, "startOverride").and_then(|s| wattr(s, "val")).and_then(|v| v.parse().ok())
            {
                starts.insert(id.to_string(), s);
            }
        }
    }
    (ordered, starts)
}

fn read_rels(xml: &str) -> HashMap<String, String> {
    let Ok(doc) = roxmltree::Document::parse(xml) else { return HashMap::new() };
    doc.descendants()
        .filter(|n| n.tag_name().name() == "Relationship")
        .filter_map(|n| Some((n.attribute("Id")?.to_string(), n.attribute("Target")?.to_string())))
        .collect()
}

fn style_of(rpr: Option<roxmltree::Node>) -> Style {
    let mut st = Style::default();
    let Some(rpr) = rpr else { return st };
    st.bold = on(child(rpr, "b"));
    st.italic = on(child(rpr, "i"));
    st.underline = on(child(rpr, "u"));
    st.strike = on(child(rpr, "strike")) || on(child(rpr, "dstrike"));
    if let Some(c) = child(rpr, "color").and_then(|c| wattr(c, "val"))
        && c.len() == 6
        && c != "000000"
        && c.chars().all(|ch| ch.is_ascii_hexdigit())
    {
        st.color = Some(Arc::from(format!("#{}", c.to_ascii_lowercase())));
    }
    if let Some(hp) = child(rpr, "sz").and_then(|s| wattr(s, "val")).and_then(|v| v.parse::<f32>().ok()) {
        let pt = hp / 2.0;
        if pt != crate::layout::BASE_PT {
            st.size = Some(Arc::from(format!("{pt}pt")));
        }
    }
    if let Some(f) = child(rpr, "rFonts").and_then(|f| wattr(f, "ascii").or(wattr(f, "hAnsi"))) {
        let i = FONTS.iter().position(|(n, alts)| n.eq_ignore_ascii_case(f) || alts.iter().any(|a| a.eq_ignore_ascii_case(f)));
        if let Some(i) = i.filter(|&i| i != crate::fonts::DEFAULT_FONT) {
            st.font = Some(Arc::from(crate::fonts::CSS[i]));
        }
    }
    if let Some(h) = child(rpr, "highlight").and_then(|h| wattr(h, "val")).and_then(highlight_hex) {
        st.highlight = Some(Arc::from(h));
    } else if let Some(fill) = child(rpr, "shd").and_then(|s| wattr(s, "fill")).filter(|f| f.len() == 6 && !f.eq_ignore_ascii_case("auto") && !f.eq_ignore_ascii_case("FFFFFF")) {
        st.highlight = Some(Arc::from(format!("#{}", fill.to_ascii_lowercase())));
    }
    st
}

impl Reader<'_> {
    /// The image of a `w:drawing` as a data URL.
    fn image(&self, drawing: roxmltree::Node) -> Option<Value> {
        let blip = drawing.descendants().find(|n| n.tag_name().name() == "blip")?;
        let rid = blip.attribute((R, "embed"))?;
        let target = self.rels.get(rid)?;
        let path = format!("word/{}", target.trim_start_matches('/').trim_start_matches("word/"));
        let bytes = self.files.get(&path)?;
        // Big images would make the document too large to sync.
        if bytes.len() > 3 * 1024 * 1024 {
            return None;
        }
        let mime = match path.rsplit('.').next()?.to_ascii_lowercase().as_str() {
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            _ => return None,
        };
        let width = drawing.descendants().find(|n| n.tag_name().name() == "extent").and_then(|e| e.attribute("cx")).and_then(|v| v.parse::<f64>().ok()).map(|emu| (emu / 9525.0).round());
        let alt = drawing.descendants().find(|n| n.tag_name().name() == "docPr").and_then(|d| d.attribute("descr")).unwrap_or("");
        Some(json!({ "type": "image", "attrs": { "src": format!("data:{mime};base64,{}", encode_base64(bytes)), "alt": alt, "title": null, "width": width, "height": null } }))
    }

    /// Reads a paragraph. Page breaks and images inside it become blocks of their own.
    fn para(&self, p: roxmltree::Node, out: &mut Vec<Block>) {
        let ppr = child(p, "pPr");
        let style = ppr.and_then(|x| child(x, "pStyle")).and_then(|s| wattr(s, "val"));
        let mut kind = match style.and_then(|s| self.styles.get(s)) {
            Some(0) => Kind::Quote,
            Some(l) => Kind::Heading(*l),
            None => Kind::Paragraph,
        };
        if let Some(num) = ppr.and_then(|x| child(x, "numPr")) {
            let id = child(num, "numId").and_then(|n| wattr(n, "val")).unwrap_or("0");
            let depth: u8 = child(num, "ilvl").and_then(|n| wattr(n, "val")).and_then(|v| v.parse().ok()).unwrap_or(0);
            if id != "0" {
                let ordered = self.ordered.get(&(id.to_string(), depth)).copied().unwrap_or(false);
                kind = Kind::Item { ordered, depth: depth.min(8), start: self.starts.get(id).copied().unwrap_or(1) };
            }
        }
        let align = match ppr.and_then(|x| child(x, "jc")).and_then(|j| wattr(j, "val")) {
            Some("center") => Some(Align::Center),
            Some("right" | "end") => Some(Align::Right),
            Some("both" | "distribute") => Some(Align::Justify),
            _ => None,
        };
        let new_para = |kind: &Kind| {
            let mut p = Para::new(kind.clone());
            p.align = align;
            p
        };
        let mut cur = new_para(&kind);
        let mut runs = Vec::new();
        collect_runs(p, None, &mut runs);
        for (r, link) in runs {
            let mut st = style_of(child(r, "rPr"));
            if let Some(href) = link.as_ref().and_then(|id| self.rels.get(id)) {
                st.link = Some(Arc::from(json!({ "href": href, "target": "_blank", "rel": "noopener noreferrer nofollow", "class": null }).to_string()));
            }
            for c in r.children().filter(|c| c.is_element()) {
                let at = cur.len();
                match c.tag_name().name() {
                    "t" => cur.insert(at, c.text().unwrap_or(""), &st),
                    "tab" => cur.insert(at, "\t", &st),
                    "cr" => cur.insert(at, "\n", &st),
                    "br" if wattr(c, "type") == Some("page") => {
                        out.push(Block::Para(std::mem::replace(&mut cur, new_para(&kind))));
                        out.push(Block::PageBreak);
                    }
                    "br" => cur.insert(at, "\n", &st),
                    "drawing" | "pict" => {
                        if let Some(img) = self.image(c) {
                            if !cur.is_empty() {
                                out.push(Block::Para(std::mem::replace(&mut cur, new_para(&kind))));
                            }
                            out.push(Block::Other(Arc::new(img)));
                        }
                    }
                    _ => {}
                }
            }
        }
        let image_only = cur.is_empty() && matches!(out.last(), Some(Block::Other(_)));
        if !image_only {
            out.push(Block::Para(cur));
        }
    }

    fn table(&self, tbl: roxmltree::Node) -> Value {
        let mut rows = Vec::new();
        for tr in tbl.children().filter(|n| n.tag_name().name() == "tr") {
            let mut cells = Vec::new();
            for tc in tr.children().filter(|n| n.tag_name().name() == "tc") {
                let span = tc.children().find(|n| n.tag_name().name() == "tcPr").and_then(|p| child(p, "gridSpan")).and_then(|g| wattr(g, "val")).and_then(|v| v.parse::<u64>().ok()).unwrap_or(1);
                let mut blocks = Vec::new();
                for p in tc.children().filter(|n| n.tag_name().name() == "p") {
                    self.para(p, &mut blocks);
                }
                let mut content: Vec<Value> = blocks
                    .into_iter()
                    .filter_map(|b| match b {
                        Block::Para(mut p) => {
                            p.kind = Kind::Paragraph;
                            doc_json(&Doc { blocks: vec![Block::Para(p)] })["content"][0].clone().into()
                        }
                        _ => None,
                    })
                    .collect();
                if content.is_empty() {
                    content.push(json!({ "type": "paragraph" }));
                }
                cells.push(json!({ "type": "tableCell", "attrs": { "colspan": span, "rowspan": 1, "colwidth": null }, "content": content }));
            }
            if !cells.is_empty() {
                rows.push(json!({ "type": "tableRow", "content": cells }));
            }
        }
        json!({ "type": "table", "content": rows })
    }
}

/// The runs of a paragraph in order, with the hyperlink relation id around them.
fn collect_runs<'a>(n: roxmltree::Node<'a, 'a>, link: Option<String>, out: &mut Vec<(roxmltree::Node<'a, 'a>, Option<String>)>) {
    for c in n.children().filter(|c| c.is_element() && c.tag_name().namespace() == Some(W)) {
        match c.tag_name().name() {
            "r" => out.push((c, link.clone())),
            "hyperlink" => collect_runs(c, c.attribute((R, "id")).map(str::to_string).or(link.clone()), out),
            "ins" | "smartTag" | "sdt" | "sdtContent" | "fldSimple" | "customXml" => collect_runs(c, link.clone(), out),
            _ => {}
        }
    }
}

/// Reads a .docx file into a doc, and its paper size when it is A4 or Letter.
pub fn import(bytes: &[u8]) -> Result<(Doc, Option<PageSize>), String> {
    let files = crate::zip::read(bytes)?;
    let text = |name: &str| files.get(name).map(|b| String::from_utf8_lossy(b).into_owned());
    let main = text("word/document.xml").ok_or("This is not a Word file (.docx).")?;
    let (ordered, starts) = read_numbering(&text("word/numbering.xml").unwrap_or_default());
    let reader = Reader {
        styles: read_styles(&text("word/styles.xml").unwrap_or_default()),
        ordered,
        starts,
        rels: read_rels(&text("word/_rels/document.xml.rels").unwrap_or_default()),
        files: &files,
    };
    let opts = roxmltree::ParsingOptions { allow_dtd: false, nodes_limit: 5_000_000, ..Default::default() };
    let doc = roxmltree::Document::parse_with_options(&main, opts).map_err(|e| format!("The Word file is broken: {e}"))?;
    let body = doc.descendants().find(|n| n.tag_name().name() == "body" && n.tag_name().namespace() == Some(W)).ok_or("The Word file has no text.")?;
    let mut blocks = Vec::new();
    let mut size = None;
    for n in body.children().filter(|c| c.is_element()) {
        match n.tag_name().name() {
            "p" => reader.para(n, &mut blocks),
            "tbl" => blocks.push(Block::Other(Arc::new(reader.table(n)))),
            "sdt" => {
                for p in n.descendants().filter(|d| d.tag_name().name() == "p" && d.parent().is_some_and(|x| x.tag_name().name() == "sdtContent")) {
                    reader.para(p, &mut blocks);
                }
            }
            "sectPr" => {
                let w = child(n, "pgSz").and_then(|s| wattr(s, "w")).and_then(|v| v.parse::<u32>().ok());
                size = match w {
                    Some(w) if (12000..12500).contains(&w) => Some(PageSize::Letter),
                    Some(w) if (11700..12000).contains(&w) => Some(PageSize::A4),
                    _ => None,
                };
            }
            _ => {}
        }
    }
    // Word puts an empty paragraph after a final table; the editor adds its own.
    let mut doc = Doc { blocks };
    // A round trip through the web's JSON keeps only what the web editor can show.
    doc = doc_of(&doc_json(&doc));
    if doc.blocks.is_empty() {
        doc = Doc::default();
    }
    Ok((doc, size))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::edit::Pos;

    fn sample() -> Document {
        let mut d = Document::new("Offer");
        let doc = &mut d.doc;
        let at = doc.insert_text(Pos::new(0, 0), "Offer for Acme\nDear Mari,\nOne\nTwo\nNested\nThanks & bye <3", &Style::default());
        let _ = at;
        doc.set_kind(Pos::new(0, 0), Pos::new(0, 0), &Kind::Heading(1));
        doc.toggle_list(Pos::new(2, 0), Pos::new(4, 0), true);
        doc.indent(Pos::new(4, 0), Pos::new(4, 0), true);
        doc.restyle(Pos::new(1, 0), Pos::new(1, 4), &|s| {
            s.bold = true;
            s.font = Some(Arc::from(crate::fonts::CSS[2]));
            s.size = Some(Arc::from("14pt"));
            s.color = Some(Arc::from("#c00000"));
        });
        doc.set_align(Pos::new(5, 0), Pos::new(5, 0), Some(Align::Center));
        doc.insert_page_break(Pos::new(5, 0));
        d
    }

    #[test]
    fn exports_and_imports_the_same_content() {
        let d = sample();
        let bytes = export(&d, &Images::default()).unwrap();
        let files = crate::zip::read(&bytes).unwrap();
        let xml = String::from_utf8(files["word/document.xml"].clone()).unwrap();
        assert!(roxmltree::Document::parse(&xml).is_ok());
        assert!(xml.contains("Thanks &amp; bye &lt;3"));
        assert!(xml.contains(r#"<w:br w:type="page"/>"#));
        let (back, size) = import(&bytes).unwrap();
        assert_eq!(size, Some(PageSize::A4));
        assert_eq!(back.plain_text(), d.doc.plain_text());
        let kinds: Vec<Kind> = back.blocks.iter().filter_map(|b| b.para().map(|p| p.kind.clone())).collect();
        assert_eq!(kinds[0], Kind::Heading(1));
        assert_eq!(kinds[2], Kind::Item { ordered: true, depth: 0, start: 1 });
        assert_eq!(kinds[4], Kind::Item { ordered: true, depth: 1, start: 1 });
        let st = back.para(1).unwrap().style_at(1);
        assert!(st.bold);
        assert_eq!(st.size.as_deref(), Some("14pt"));
        assert_eq!(st.color.as_deref(), Some("#c00000"));
        assert_eq!(font_of(st.font.as_deref()), 2);
        assert!(back.blocks.iter().any(|b| matches!(b, Block::PageBreak)));
        let last = back.blocks.iter().rev().find_map(Block::para).unwrap();
        assert_eq!(last.align, Some(Align::Center));
    }

    #[test]
    fn exports_tables_and_links() {
        let mut d = Document::new("T");
        let table = json!({ "type": "table", "content": [{ "type": "tableRow", "content": [
            { "type": "tableHeader", "attrs": { "colspan": 1, "rowspan": 1, "colwidth": null }, "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Item" }] }] },
            { "type": "tableHeader", "attrs": { "colspan": 1, "rowspan": 1, "colwidth": null }, "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Price" }] }] },
        ]}]});
        d.doc.blocks.insert(0, Block::Other(Arc::new(table)));
        d.doc.insert_text(Pos::new(1, 0), "soroi", &Style { link: Some(Arc::from(r#"{"href":"https://soroi.dev"}"#)), ..Style::default() });
        let bytes = export(&d, &Images::default()).unwrap();
        let files = crate::zip::read(&bytes).unwrap();
        let rels = String::from_utf8(files["word/_rels/document.xml.rels"].clone()).unwrap();
        assert!(rels.contains("https://soroi.dev"));
        let (back, _) = import(&bytes).unwrap();
        assert!(matches!(&back.blocks[0], Block::Other(v) if v["type"] == "table"));
        assert_eq!(back.para(1).unwrap().style_at(1).href().as_deref(), Some("https://soroi.dev"));
    }
}
