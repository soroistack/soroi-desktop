//! Writes a plan into a new PDF. Pass one (raw.rs) fills the form and puts the open file's pages in
//! order. Pass two adds pages from other PDFs, turns pages and draws the markups into the pages.

use std::collections::HashMap;
use std::sync::Arc;

use pdfium_render::prelude::*;

use super::{SaveJob, geometry, raw, rotation};
use crate::plan::{Kind, Rgb, normal_angle};

fn err(e: PdfiumError) -> String {
    format!("PDFium could not write the PDF: {e}")
}

fn color(c: Rgb, alpha: u8) -> PdfColor {
    PdfColor::new(c[0], c[1], c[2], alpha)
}

fn degrees(r: PdfPageRenderRotation) -> i32 {
    match r {
        PdfPageRenderRotation::Degrees90 => 90,
        PdfPageRenderRotation::Degrees180 => 180,
        PdfPageRenderRotation::Degrees270 => 270,
        PdfPageRenderRotation::None => 0,
    }
}

type Docs<'a> = HashMap<u64, (&'a PdfDocument<'static>, Arc<Vec<u8>>)>;

pub fn save(pdfium: &'static Pdfium, docs: &Docs, job: &SaveJob) -> Result<Vec<u8>, String> {
    let plan = &job.plan;
    let base_key = *job.sources.first().ok_or("Nothing to save.")?;
    let (_, base_bytes) = docs.get(&base_key).ok_or("The PDF is not open any more.")?;
    let order: Vec<u32> = plan.pages.iter().filter(|p| p.key.source == 0).map(|p| p.key.index).collect();
    let first = raw::fill_and_order(pdfium.bindings(), base_bytes, &plan.fields, &order)?;
    let mut doc = pdfium.load_pdf_from_byte_vec(first, None).map_err(err)?;

    // Pages from other PDFs go in at their final places, front to back, so the places stay right.
    for (at, page) in plan.pages.iter().enumerate() {
        if page.key.source == 0 {
            continue;
        }
        let key = job.sources.get(page.key.source as usize).ok_or("A merged PDF is missing.")?;
        let (src, _) = docs.get(key).ok_or("A merged PDF is not open any more.")?;
        doc.pages_mut().copy_page_from_document(src, page.key.index as PdfPageIndex, at as PdfPageIndex).map_err(err)?;
    }

    let font = doc.fonts_mut().load_true_type_from_bytes(soroi_desktop_theme::font_bytes(soroi_desktop_theme::W::Regular), true).ok();
    for (at, pref) in plan.pages.iter().enumerate() {
        let markups: Vec<_> = plan.markups_on(pref.key).collect();
        let extra = normal_angle(pref.rotate);
        if markups.is_empty() && extra == 0 {
            continue;
        }
        let font = match font {
            Some(f) => f,
            None => doc.fonts_mut().helvetica(),
        };
        let mut page = doc.pages().get(at as PdfPageIndex).map_err(err)?;
        let (w, h) = (page.width().value, page.height().value);
        // The map comes before the turn below: markups are placed as the page showed when they were drawn.
        let to_user = geometry::to_user(&page, w, h).unwrap_or(super::Affine::flip(h));
        for m in markups {
            draw(&doc, &mut page, &to_user, &m.kind, font).map_err(err)?;
        }
        if extra != 0 {
            let now = page.rotation().map(degrees).unwrap_or(0);
            page.set_rotation(rotation(now + extra));
        }
    }
    doc.save_to_bytes().map_err(err)
}

fn path<'a>(doc: &PdfDocument<'a>, pts: &[[f32; 2]], stroke: Option<(PdfColor, f32)>, fill: Option<PdfColor>) -> Result<PdfPagePathObject<'a>, PdfiumError> {
    let first = pts.first().copied().unwrap_or([0.0, 0.0]);
    let mut p = PdfPagePathObject::new(doc, PdfPoints::new(first[0]), PdfPoints::new(first[1]), stroke.map(|s| s.0), stroke.map(|s| PdfPoints::new(s.1)), fill)?;
    for q in &pts[1.min(pts.len())..] {
        p.line_to(PdfPoints::new(q[0]), PdfPoints::new(q[1]))?;
    }
    Ok(p)
}

fn draw<'a>(doc: &PdfDocument<'a>, page: &mut PdfPage<'a>, to_user: &super::Affine, kind: &Kind, font: PdfFontToken) -> Result<(), PdfiumError> {
    match kind {
        Kind::Highlight { rects, color: c } => {
            for &[x, y, w, h] in rects {
                let pts: Vec<[f32; 2]> = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]].iter().map(|&p| to_user.apply(p)).collect();
                let mut p = path(doc, &pts, None, Some(color(*c, 110)))?;
                p.close_path()?;
                p.set_blend_mode(PdfPageObjectBlendMode::Multiply)?;
                page.objects_mut().add_path_object(p)?;
            }
        }
        Kind::Ink { points, color: c, width } => {
            if points.len() < 2 {
                return Ok(());
            }
            let pts: Vec<[f32; 2]> = points.iter().map(|&p| to_user.apply(p)).collect();
            let mut p = path(doc, &pts, Some((color(*c, 255), *width)), None)?;
            p.set_line_cap(PdfPageObjectLineCap::Round)?;
            p.set_line_join(PdfPageObjectLineJoin::Round)?;
            page.objects_mut().add_path_object(p)?;
        }
        Kind::Text { at, text, size, color: c, rotate } => {
            // The text runs along the view's x axis, turned back by `rotate` into display space.
            let (s, co) = ((*rotate as f32).to_radians().sin(), (*rotate as f32).to_radians().cos());
            let along = [co, -s];
            let down = [s, co];
            let ux = to_user.dir(along);
            let uy = to_user.dir([-down[0], -down[1]]);
            for (i, line) in text.lines().enumerate() {
                if line.trim().is_empty() {
                    continue;
                }
                let drop = size * (0.85 + 1.25 * i as f32);
                let origin = to_user.apply([at[0] + down[0] * drop, at[1] + down[1] * drop]);
                let mut t = PdfPageTextObject::new(doc, line, font, PdfPoints::new(*size))?;
                t.set_fill_color(color(*c, 255))?;
                t.apply_matrix(PdfMatrix::new(ux[0], ux[1], uy[0], uy[1], origin[0], origin[1]))?;
                page.objects_mut().add_text_object(t)?;
            }
        }
        Kind::Note { at, text } => {
            let s = crate::plan::NOTE_SIZE;
            let [l, b, w, h] = to_user.rect_of(at[0], at[1], at[0] + s, at[1] + s);
            let mut note = page.annotations_mut().create_text_annotation(text)?;
            note.set_bounds(PdfRect::new_from_values(b, l, b + h, l + w))?;
        }
    }
    Ok(())
}
