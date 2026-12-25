use eframe::egui::{Align2, CornerRadius, FontId, Rect, Sense, Stroke, StrokeKind, Ui, pos2, text::{LayoutJob, TextWrapping}, vec2};

use super::{page_head, row, section, select};
use crate::app::{App, Popup};
use crate::sys::fonts;
use crate::sys::gtk::{self, Hinting, Smoothing};
use crate::theme::parts;
use crate::theme::{Theme, W};
use crate::worker::Change;

const SIZES: (f32, f32) = (7.0, 24.0);

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    page_head(ui, t, "Fonts", "Fonts for GTK and Qt apps. Terminals and editors keep their own font settings.");
    let Some(s) = app.snap.clone() else { return };
    for mono in [false, true] {
        let spec = if mono { &s.gtk.mono } else { &s.gtk.font };
        let (family, size) = fonts::split(spec);
        section(ui, t, if mono { "Monospace" } else { "Interface" }, None);
        preview(ui, t, app, &family, size, mono);
        let note = if mono { "Code, terminals that follow the system, fixed-width text." } else { "Menus, buttons, labels and most text in apps." };
        row(ui, t, "Family", note, |ui| {
            let open = app.popup.as_ref().is_some_and(|(p, _)| *p == Popup::Font { mono });
            let r = select(ui, t, &family, 280.0, open);
            if r.clicked() {
                app.open_popup(Popup::Font { mono }, r.rect);
            }
        });
        row(ui, t, "Size", "In points. 11 is the usual size.", |ui| {
            let step = parts::stepper(ui, t, &format!("{size}"), 54.0);
            if step != 0 {
                let next = (size + step as f32 * 0.5).clamp(SIZES.0, SIZES.1);
                set_font(app, mono, &family, next);
            }
        });
    }

    section(ui, t, "Rendering", None);
    row(ui, t, "Smoothing", "Subpixel is sharpest on most LCD screens. Grayscale suits high-DPI and OLED.", |ui| {
        for sm in Smoothing::ALL {
            if parts::chip(ui, t, sm.label(), s.gtk.smoothing == sm).clicked() && s.gtk.smoothing != sm {
                app.change(|x| x.gtk.smoothing = sm, Change::Gtk(gtk::Set::Smoothing(sm)));
            }
        }
    });
    row(ui, t, "Hinting", "Fits letters to the pixel grid. Slight keeps their shape.", |ui| {
        for h in Hinting::ALL {
            if parts::chip(ui, t, h.label(), s.gtk.hinting == h).clicked() && s.gtk.hinting != h {
                app.change(|x| x.gtk.hinting = h, Change::Gtk(gtk::Set::Hinting(h)));
            }
        }
    });
}

pub fn set_font(app: &mut App, mono: bool, family: &str, size: f32) {
    let spec = fonts::join(family, size);
    let change = Change::Font { mono, family: family.to_string(), size };
    app.change(
        |x| {
            if mono {
                x.gtk.mono = spec;
            } else {
                x.gtk.font = spec;
            }
        },
        change,
    );
}

/// Sample text in the font itself, at its size in pixels at 96 DPI.
fn preview(ui: &mut Ui, t: &Theme, app: &mut App, family: &str, size: f32, mono: bool) {
    let fam = app.preview_font(ui.ctx(), family);
    let px = size * 96.0 / 72.0;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), px * 2.0 + 58.0), Sense::hover());
    let p = ui.painter();
    p.rect(r, CornerRadius::same(10), t.base, Stroke::new(1.0, t.hl_low), StrokeKind::Inside);
    let (big, small) = if mono {
        ("fn main() { let x = 0x1F; }  // 0O Il1|", "{ } [ ] ( ) => != <= ~ @ # $ % & * ; :")
    } else {
        ("The quick brown fox jumps over the lazy dog", "Õuna äädikas, Šveits, Žürii · 0123456789 · ?!&@")
    };
    let id = |k: f32| match &fam {
        Some(f) => FontId::new(px * k, f.clone()),
        None => crate::theme::font(if mono { W::Mono } else { W::Regular }, px * k),
    };
    let clip = Rect::from_min_max(r.min + vec2(18.0, 0.0), r.max - vec2(18.0, 0.0));
    let p = p.with_clip_rect(clip);
    let line = |s: &str, f: FontId, c| {
        let mut job = LayoutJob::simple_singleline(s.into(), f, c);
        job.wrap = TextWrapping::truncate_at_width(clip.width());
        p.layout_job(job)
    };
    let g1 = line(big, id(1.45), t.text);
    p.galley(pos2(r.min.x + 18.0, r.min.y + 16.0), g1.clone(), t.text);
    let g2 = line(small, id(1.0), t.subtle);
    p.galley(pos2(r.min.x + 18.0, r.min.y + 24.0 + g1.size().y), g2, t.subtle);
    if fam.is_none() {
        parts::text(&p, pos2(r.max.x - 18.0, r.min.y + 14.0), Align2::RIGHT_TOP, "Preview in Tailor's font", W::Medium, 10.5, t.muted);
    }
}
