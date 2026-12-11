//! PDFium on a thread of its own. The UI sends requests and gets replies on a channel, so a slow
//! page never blocks a frame. PDFium is not thread safe, so only this thread touches it.

mod geometry;
mod raw;
mod save;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui::{self, ColorImage};
use pdfium_render::prelude::*;

pub use geometry::Affine;
pub use raw::{Field, FieldKind};

use crate::plan::Plan;
use crate::text::Ch;

/// What one page of a source looks like before any change here.
#[derive(Clone, Debug)]
pub struct PageInfo {
    /// The page as it shows: points, after its own rotation.
    pub w: f32,
    pub h: f32,
    /// From display space (points, y down) to the page's PDF user space.
    pub to_user: Affine,
}

#[derive(Clone, Debug)]
pub struct Opened {
    pub pages: Vec<PageInfo>,
    pub fields: Vec<Field>,
    /// Edits would be written back broken, so the editor only shows the file.
    pub locked: bool,
}

pub struct SaveJob {
    pub id: u64,
    /// The source keys, in plan order: source 0 of the plan is `sources[0]`.
    pub sources: Vec<u64>,
    pub plan: Plan,
}

pub enum Req {
    Open { key: u64, bytes: Arc<Vec<u8>> },
    Close { key: u64 },
    Render { key: u64, page: u32, scale: f32, rotate: i32 },
    Text { key: u64, page: u32 },
    Save(Box<SaveJob>),
}

pub enum Reply {
    Opened { key: u64, result: Result<Opened, String> },
    Rendered { key: u64, page: u32, scale: f32, rotate: i32, image: ColorImage },
    Text { key: u64, page: u32, chars: Vec<Ch> },
    Saved { id: u64, result: Result<Vec<u8>, String> },
}

pub struct Engine {
    tx: Sender<Req>,
    pub rx: Receiver<Reply>,
}

impl Engine {
    pub fn send(&self, req: Req) {
        let _ = self.tx.send(req);
    }
}

/// Where PDFium may be: next to the binary (release archive), in ../lib/soroi-pdf (packages),
/// in target/pdfium (development), or installed on the system.
fn library_candidates() -> Vec<PathBuf> {
    let name = Pdfium::pdfium_platform_library_name();
    let mut out = Vec::new();
    if let Some(p) = std::env::var_os("SOROI_PDFIUM") {
        out.push(PathBuf::from(p));
    }
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.canonicalize().ok()).and_then(|e| e.parent().map(PathBuf::from)) {
        out.push(dir.join("lib").join(&name));
        out.push(dir.join("../lib/soroi-pdf").join(&name));
        out.push(dir.join("../pdfium/lib").join(&name));
        out.push(dir.join("../../pdfium/lib").join(&name));
    }
    out
}

fn bind() -> Result<Pdfium, String> {
    for path in library_candidates() {
        if path.is_file() {
            return Pdfium::bind_to_library(&path).map(Pdfium::new).map_err(|e| format!("Cannot load PDFium from {}: {e}", path.display()));
        }
    }
    Pdfium::bind_to_system_library().map(Pdfium::new).map_err(|_| "PDFium is missing. Reinstall PDF, or set SOROI_PDFIUM to the path of libpdfium.".to_string())
}

/// Starts the engine thread. Fails when PDFium cannot be loaded.
pub fn start(ctx: egui::Context) -> Result<Engine, String> {
    let (tx, req_rx) = channel::<Req>();
    let (reply_tx, rx) = channel::<Reply>();
    let (ready_tx, ready_rx) = channel::<Result<(), String>>();
    std::thread::Builder::new()
        .name("pdfium".into())
        .spawn(move || {
            let pdfium: &'static Pdfium = match bind() {
                Ok(p) => {
                    let _ = ready_tx.send(Ok(()));
                    Box::leak(Box::new(p))
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                    return;
                }
            };
            run(pdfium, req_rx, reply_tx, ctx);
        })
        .map_err(|e| e.to_string())?;
    ready_rx.recv().map_err(|e| e.to_string())??;
    Ok(Engine { tx, rx })
}

struct Loaded {
    doc: PdfDocument<'static>,
    bytes: Arc<Vec<u8>>,
}

fn run(pdfium: &'static Pdfium, rx: Receiver<Req>, tx: Sender<Reply>, ctx: egui::Context) {
    let mut docs: HashMap<u64, Loaded> = HashMap::new();
    while let Ok(first) = rx.recv() {
        // Takes everything that waits, so renders for pages that scrolled away can be dropped.
        let mut batch = vec![first];
        batch.extend(rx.try_iter());
        let renders = batch.iter().filter(|r| matches!(r, Req::Render { .. })).count();
        let mut skip = renders.saturating_sub(24);
        for req in batch {
            let reply = match req {
                Req::Open { key, bytes } => {
                    let result = open(pdfium, &bytes).map(|(doc, opened)| {
                        docs.insert(key, Loaded { doc, bytes });
                        opened
                    });
                    Some(Reply::Opened { key, result })
                }
                Req::Close { key } => {
                    docs.remove(&key);
                    None
                }
                Req::Render { key, page, scale, rotate } => {
                    // Too many waiting renders: the oldest are for pages the person scrolled past.
                    if skip > 0 {
                        skip -= 1;
                        None
                    } else {
                        docs.get(&key).and_then(|d| render(&d.doc, page, scale, rotate).ok()).map(|image| Reply::Rendered { key, page, scale, rotate, image })
                    }
                }
                Req::Text { key, page } => docs.get(&key).map(|d| Reply::Text { key, page, chars: text(&d.doc, page).unwrap_or_default() }),
                Req::Save(job) => {
                    let result = save::save(pdfium, &docs.iter().map(|(k, d)| (*k, (&d.doc, d.bytes.clone()))).collect(), &job);
                    Some(Reply::Saved { id: job.id, result })
                }
            };
            if let Some(r) = reply {
                if tx.send(r).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        }
    }
}

fn open(pdfium: &'static Pdfium, bytes: &Arc<Vec<u8>>) -> Result<(PdfDocument<'static>, Opened), String> {
    let doc = pdfium.load_pdf_from_byte_vec(bytes.to_vec(), None).map_err(|e| match e {
        PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError) => "This PDF needs a password to open. PDF cannot open it.".to_string(),
        PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::FormatError) => "This file is not a PDF, or it is damaged.".to_string(),
        e => format!("This PDF does not open: {e}"),
    })?;
    let mut pages = Vec::new();
    for page in doc.pages().iter() {
        let (w, h) = (page.width().value, page.height().value);
        pages.push(PageInfo { w, h, to_user: geometry::to_user(&page, w, h).unwrap_or(Affine::flip(h)) });
    }
    let fields = raw::read_fields(pdfium.bindings(), bytes, &pages).unwrap_or_default();
    let locked = raw::is_encrypted(pdfium.bindings(), bytes);
    Ok((doc, Opened { pages, fields, locked }))
}

fn rotation(deg: i32) -> PdfPageRenderRotation {
    match crate::plan::normal_angle(deg) {
        90 => PdfPageRenderRotation::Degrees90,
        180 => PdfPageRenderRotation::Degrees180,
        270 => PdfPageRenderRotation::Degrees270,
        _ => PdfPageRenderRotation::None,
    }
}

fn render(doc: &PdfDocument, page: u32, scale: f32, rotate: i32) -> Result<ColorImage, PdfiumError> {
    let page = doc.pages().get(page as PdfPageIndex)?;
    let config = PdfRenderConfig::new().scale_page_by_factor(scale).rotate(rotation(rotate), false).render_form_data(false);
    let bitmap = page.render_with_config(&config)?;
    let (w, h) = (bitmap.width() as usize, bitmap.height() as usize);
    Ok(ColorImage::from_rgba_unmultiplied([w, h], &bitmap.as_rgba_bytes()))
}

fn text(doc: &PdfDocument, index: u32) -> Result<Vec<Ch>, PdfiumError> {
    let page = doc.pages().get(index as PdfPageIndex)?;
    let to_display = geometry::to_user(&page, page.width().value, page.height().value).unwrap_or(Affine::flip(page.height().value)).inverse();
    let text = page.text()?;
    let mut out = Vec::with_capacity(text.chars().len());
    for ch in text.chars().iter() {
        let Some(c) = ch.unicode_char() else { continue };
        let r = ch.loose_bounds().map(|b| to_display.rect_of(b.left().value, b.bottom().value, b.right().value, b.top().value)).unwrap_or([0.0; 4]);
        out.push(Ch { c, r });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::{FieldValue, Kind, Markup, PageKey, Plan};
    use std::time::Duration;

    fn fixture(name: &str) -> Arc<Vec<u8>> {
        Arc::new(std::fs::read(format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap())
    }

    fn wait(e: &Engine) -> Reply {
        e.rx.recv_timeout(Duration::from_secs(20)).expect("the engine answers")
    }

    fn open(e: &Engine, key: u64, bytes: Arc<Vec<u8>>) -> Opened {
        e.send(Req::Open { key, bytes });
        match wait(e) {
            Reply::Opened { result, .. } => result.unwrap(),
            _ => panic!("expected Opened"),
        }
    }

    fn text_of(e: &Engine, key: u64, page: u32) -> String {
        e.send(Req::Text { key, page });
        match wait(e) {
            Reply::Text { chars, .. } => chars.iter().map(|c| c.c).collect(),
            _ => panic!("expected Text"),
        }
    }

    // Needs libpdfium: run apps/soroi-pdf/scripts/fetch-pdfium.sh <target> target/pdfium first.
    #[test]
    fn saves_a_plan_into_a_new_pdf() {
        let Ok(e) = start(egui::Context::default()) else {
            eprintln!("skipped: PDFium is not installed");
            return;
        };
        let lease = open(&e, 1, fixture("lease.pdf"));
        open(&e, 2, fixture("appendix.pdf"));
        assert_eq!(lease.pages.len(), 6);
        assert!(!lease.locked);
        let name = lease.fields.iter().find(|f| f.name == "tenant.name").expect("a text field");
        assert_eq!(name.page, 5);
        assert!(matches!(name.kind, FieldKind::Text { .. }));
        assert!(name.rect[1] > 400.0, "display space has y going down: {:?}", name.rect);
        assert!(matches!(&lease.fields.iter().find(|f| f.name == "payment").unwrap().kind, FieldKind::Choice { options } if options.len() == 3));

        let mut plan = Plan::empty(6);
        plan.delete(&[1]);
        plan.move_pages(&[4], 0);
        plan.rotate(&[0], 90);
        plan.pages.insert(1, crate::plan::PageRef { key: PageKey { source: 1, index: 0 }, rotate: 0 });
        plan.fields.insert("tenant.name".into(), FieldValue::Text("Jüri Õunapuu".into()));
        plan.fields.insert("pets".into(), FieldValue::Checked(true));
        plan.fields.insert("payment".into(), FieldValue::Text("Card".into()));
        let first = PageKey { source: 0, index: 0 };
        plan.markups = vec![
            Markup { id: 1, page: first, kind: Kind::Highlight { rects: vec![[64.0, 60.0, 200.0, 14.0]], color: crate::plan::HIGHLIGHTS[0] } },
            Markup { id: 2, page: first, kind: Kind::Ink { points: vec![[70.0, 700.0], [120.0, 720.0], [170.0, 700.0]], color: crate::plan::INKS[0], width: 2.0 } },
            Markup { id: 3, page: first, kind: Kind::Text { at: [300.0, 760.0], text: "Approved by Mari".into(), size: 14.0, color: crate::plan::INKS[3], rotate: 0 } },
            Markup { id: 4, page: first, kind: Kind::Note { at: [500.0, 40.0], text: "Check the date".into() } },
        ];
        e.send(Req::Save(Box::new(SaveJob { id: 7, sources: vec![1, 2], plan })));
        let bytes = match wait(&e) {
            Reply::Saved { id: 7, result } => result.unwrap(),
            _ => panic!("expected Saved"),
        };
        let out = open(&e, 3, Arc::new(bytes));
        assert_eq!(out.pages.len(), 6);
        // Page 6 of the lease is first now and turned, so it shows landscape.
        assert!(out.pages[0].w > out.pages[0].h);
        assert!(text_of(&e, 3, 0).contains("Section 6"));
        assert!(text_of(&e, 3, 1).contains("Appendix 1"));
        assert!(text_of(&e, 3, 2).contains("Lease agreement") && text_of(&e, 3, 2).contains("Approved by Mari"));
        let filled = |n: &str| out.fields.iter().find(|f| f.name == n).cloned().unwrap();
        assert_eq!(filled("tenant.name").value, "Jüri Õunapuu");
        assert!(filled("pets").checked);
        assert_eq!(filled("payment").value, "Card");
    }
}
