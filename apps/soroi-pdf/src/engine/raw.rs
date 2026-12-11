//! The parts of a save that pdfium-render does not reach: form fields and page order. They run on
//! raw PDFium calls with a form-fill environment, so PDFium fills a field like a person typing and
//! writes a fresh appearance for it. Setting only the value would leave the old text showing.

use std::collections::{BTreeMap, HashSet};
use std::ffi::{c_int, c_ulong, c_void};
use std::pin::Pin;

use pdfium_render::prelude::*;

use super::PageInfo;
use crate::plan::{FieldValue, Rect};

const ANNOT_WIDGET: c_int = 20;
const FIELD_CHECKBOX: c_int = 2;
const FIELD_RADIO: c_int = 3;
const FIELD_COMBO: c_int = 4;
const FIELD_LIST: c_int = 5;
const FIELD_TEXT: c_int = 6;
const FLAG_READONLY: c_int = 1;
const FLAG_MULTILINE: c_int = 1 << 12;

#[derive(Clone, Debug, PartialEq)]
pub enum FieldKind {
    Text { multiline: bool },
    Check,
    Radio,
    Choice { options: Vec<String> },
}

/// One widget of a form field, where it shows on its page.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub page: u32,
    pub name: String,
    pub kind: FieldKind,
    /// Display space of the page.
    pub rect: Rect,
    pub value: String,
    pub checked: bool,
    /// The value a checkbox or radio button has when it is on.
    pub export: String,
    pub readonly: bool,
}

fn wide(f: impl Fn(*mut FPDF_WCHAR, c_ulong) -> c_ulong) -> String {
    let len = f(std::ptr::null_mut(), 0) as usize;
    if len <= 2 {
        return String::new();
    }
    let mut buf = vec![0u16; len / 2];
    f(buf.as_mut_ptr(), len as c_ulong);
    String::from_utf16_lossy(&buf).trim_end_matches('\0').to_string()
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// A document opened with raw calls, with its form environment. Closes both on drop.
struct RawDoc<'a> {
    b: &'a dyn PdfiumLibraryBindings,
    doc: FPDF_DOCUMENT,
    form: FPDF_FORMHANDLE,
    // PDFium keeps pointers to both until the document closes.
    _info: Pin<Box<FPDF_FORMFILLINFO>>,
    _bytes: Vec<u8>,
}

impl<'a> RawDoc<'a> {
    fn open(b: &'a dyn PdfiumLibraryBindings, bytes: &[u8]) -> Result<RawDoc<'a>, String> {
        let bytes = bytes.to_vec();
        let doc = unsafe { b.FPDF_LoadMemDocument64(&bytes, None) };
        if doc.is_null() {
            return Err("This PDF does not open.".into());
        }
        // Every callback stays empty: nothing here is shown, and PDFium checks each one before a call.
        let mut info: Pin<Box<FPDF_FORMFILLINFO>> = Box::pin(unsafe { std::mem::zeroed() });
        info.version = 1;
        let form = unsafe { b.FPDFDOC_InitFormFillEnvironment(doc, &mut *info) };
        Ok(RawDoc { b, doc, form, _info: info, _bytes: bytes })
    }

    fn page_count(&self) -> c_int {
        unsafe { self.b.FPDF_GetPageCount(self.doc) }
    }

    /// Runs `f` with a loaded page and its widgets, then closes them.
    fn with_widgets(&self, index: c_int, mut f: impl FnMut(FPDF_PAGE, FPDF_ANNOTATION)) {
        let b = self.b;
        unsafe {
            let page = b.FPDF_LoadPage(self.doc, index);
            if page.is_null() {
                return;
            }
            if !self.form.is_null() {
                b.FORM_OnAfterLoadPage(page, self.form);
            }
            for i in 0..b.FPDFPage_GetAnnotCount(page) {
                let annot = b.FPDFPage_GetAnnot(page, i);
                if annot.is_null() {
                    continue;
                }
                if b.FPDFAnnot_GetSubtype(annot) == ANNOT_WIDGET {
                    f(page, annot);
                }
                b.FPDFPage_CloseAnnot(annot);
            }
            if !self.form.is_null() {
                b.FORM_OnBeforeClosePage(page, self.form);
            }
            b.FPDF_ClosePage(page);
        }
    }

    fn name(&self, annot: FPDF_ANNOTATION) -> String {
        wide(|buf, len| unsafe { self.b.FPDFAnnot_GetFormFieldName(self.form, annot, buf, len) })
    }

    fn save(&self) -> Result<Vec<u8>, String> {
        #[repr(C)]
        struct Writer {
            base: FPDF_FILEWRITE,
            out: Vec<u8>,
        }
        unsafe extern "C" fn write_block(this: *mut FPDF_FILEWRITE, data: *const c_void, size: c_ulong) -> c_int {
            // `this` is the first field of a Writer, so the cast gets the whole Writer.
            let w = unsafe { &mut *(this as *mut Writer) };
            w.out.extend_from_slice(unsafe { std::slice::from_raw_parts(data as *const u8, size as usize) });
            1
        }
        let mut w = Writer { base: FPDF_FILEWRITE { version: 1, WriteBlock: Some(write_block) }, out: Vec::new() };
        let ok = unsafe { self.b.FPDF_SaveAsCopy(self.doc, &mut w.base, 0) };
        if ok == 0 { Err("PDFium could not write the PDF.".into()) } else { Ok(w.out) }
    }
}

impl Drop for RawDoc<'_> {
    fn drop(&mut self) {
        unsafe {
            if !self.form.is_null() {
                self.b.FPDFDOC_ExitFormFillEnvironment(self.form);
            }
            self.b.FPDF_CloseDocument(self.doc);
        }
    }
}

pub fn is_encrypted(b: &dyn PdfiumLibraryBindings, bytes: &[u8]) -> bool {
    RawDoc::open(b, bytes).is_ok_and(|d| unsafe { d.b.FPDF_GetSecurityHandlerRevision(d.doc) } != -1)
}

/// The form fields of a PDF, one entry per widget.
pub fn read_fields(b: &dyn PdfiumLibraryBindings, bytes: &[u8], pages: &[PageInfo]) -> Result<Vec<Field>, String> {
    let d = RawDoc::open(b, bytes)?;
    if d.form.is_null() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for index in 0..d.page_count() {
        let Some(info) = pages.get(index as usize) else { break };
        let to_display = info.to_user.inverse();
        d.with_widgets(index, |_, annot| unsafe {
            let kind = match b.FPDFAnnot_GetFormFieldType(d.form, annot) {
                FIELD_TEXT => {
                    let flags = b.FPDFAnnot_GetFormFieldFlags(d.form, annot);
                    FieldKind::Text { multiline: flags & FLAG_MULTILINE != 0 }
                }
                FIELD_CHECKBOX => FieldKind::Check,
                FIELD_RADIO => FieldKind::Radio,
                FIELD_COMBO | FIELD_LIST => {
                    let n = b.FPDFAnnot_GetOptionCount(d.form, annot);
                    let options = (0..n.max(0)).map(|i| wide(|buf, len| b.FPDFAnnot_GetOptionLabel(d.form, annot, i, buf, len))).collect();
                    FieldKind::Choice { options }
                }
                _ => return,
            };
            let mut r = FS_RECTF { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 };
            if b.FPDFAnnot_GetRect(annot, &mut r) == 0 {
                return;
            }
            let flags = b.FPDFAnnot_GetFormFieldFlags(d.form, annot);
            out.push(Field {
                page: index as u32,
                name: d.name(annot),
                kind,
                rect: to_display.rect_of(r.left.min(r.right), r.bottom.min(r.top), r.left.max(r.right), r.bottom.max(r.top)),
                value: wide(|buf, len| b.FPDFAnnot_GetFormFieldValue(d.form, annot, buf, len)),
                checked: b.FPDFAnnot_IsChecked(d.form, annot) != 0,
                export: wide(|buf, len| b.FPDFAnnot_GetFormFieldExportValue(d.form, annot, buf, len)),
                readonly: flags & FLAG_READONLY != 0,
            });
        });
    }
    Ok(out)
}

/// Pass one of a save: fills the changed fields, then keeps only the pages in `order` (indexes of
/// this PDF), in that order. Returns the new bytes.
pub fn fill_and_order(b: &dyn PdfiumLibraryBindings, bytes: &[u8], fields: &BTreeMap<String, FieldValue>, order: &[u32]) -> Result<Vec<u8>, String> {
    let d = RawDoc::open(b, bytes)?;
    let count = d.page_count();
    let identity = order.len() == count as usize && order.iter().enumerate().all(|(i, &p)| i as u32 == p);
    if fields.is_empty() && identity {
        return Ok(bytes.to_vec());
    }
    if !fields.is_empty() && !d.form.is_null() {
        let mut done: HashSet<String> = HashSet::new();
        for index in 0..count {
            d.with_widgets(index, |page, annot| unsafe {
                let name = d.name(annot);
                let Some(value) = fields.get(&name) else { return };
                let kind = b.FPDFAnnot_GetFormFieldType(d.form, annot);
                let click = || {
                    let mut r = FS_RECTF { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 };
                    b.FPDFAnnot_GetRect(annot, &mut r);
                    let (x, y) = (((r.left + r.right) / 2.0) as f64, ((r.top + r.bottom) / 2.0) as f64);
                    b.FORM_OnLButtonDown(d.form, page, 0, x, y);
                    b.FORM_OnLButtonUp(d.form, page, 0, x, y);
                    b.FORM_ForceToKillFocus(d.form);
                };
                match (kind, value) {
                    (FIELD_TEXT, FieldValue::Text(text)) if !done.contains(&name) => {
                        b.FORM_SetFocusedAnnot(d.form, annot);
                        b.FORM_SelectAllText(d.form, page);
                        let w = to_wide(text);
                        b.FORM_ReplaceSelection(d.form, page, w.as_ptr());
                        b.FORM_ForceToKillFocus(d.form);
                        done.insert(name);
                    }
                    (FIELD_CHECKBOX, FieldValue::Checked(on)) if !done.contains(&name) => {
                        if (b.FPDFAnnot_IsChecked(d.form, annot) != 0) != *on {
                            click();
                        }
                        done.insert(name);
                    }
                    (FIELD_RADIO, FieldValue::Choice(export)) => {
                        let mine = wide(|buf, len| b.FPDFAnnot_GetFormFieldExportValue(d.form, annot, buf, len));
                        if &mine == export && b.FPDFAnnot_IsChecked(d.form, annot) == 0 {
                            click();
                        }
                    }
                    (FIELD_COMBO | FIELD_LIST, FieldValue::Text(label)) if !done.contains(&name) => {
                        let n = b.FPDFAnnot_GetOptionCount(d.form, annot);
                        if let Some(i) = (0..n.max(0)).find(|&i| &wide(|buf, len| b.FPDFAnnot_GetOptionLabel(d.form, annot, i, buf, len)) == label) {
                            b.FORM_SetFocusedAnnot(d.form, annot);
                            b.FORM_SetIndexSelected(d.form, page, i, 1);
                            b.FORM_ForceToKillFocus(d.form);
                        }
                        done.insert(name);
                    }
                    _ => {}
                }
            });
        }
    }
    if !identity {
        let mut kept: Vec<u32> = order.to_vec();
        kept.sort_unstable();
        kept.dedup();
        for index in (0..count as u32).rev() {
            if kept.binary_search(&index).is_err() {
                unsafe { b.FPDFPage_Delete(d.doc, index as c_int) };
            }
        }
        // After the deletes, page p sits at its rank among the kept pages.
        let now: Vec<c_int> = order.iter().filter_map(|p| kept.binary_search(p).ok().map(|i| i as c_int)).collect();
        if !now.is_empty() && unsafe { b.FPDF_MovePages(d.doc, now.as_ptr(), now.len() as c_ulong, 0) } == 0 {
            return Err("PDFium could not reorder the pages.".into());
        }
    }
    d.save()
}
