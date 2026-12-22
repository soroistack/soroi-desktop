//! Progress while a scan runs: counts, the folder it reads now and a cancel button.

use std::sync::atomic::Ordering;

use eframe::egui::{Align2, Rect, Sense, Ui, UiBuilder, pos2, vec2};

use super::{card, elided, label, spinner, topbar};
use crate::app::{App, Screen};
use crate::format;
use crate::theme::parts::{self, Btn};
use crate::theme::{Theme, W};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Screen::Scanning(scan) = &app.screen else { return };
    let path = format::tilde(&scan.path);
    let secs = scan.started.elapsed().as_secs_f64();
    let files = scan.progress.files.load(Ordering::Relaxed);
    let dirs = scan.progress.dirs.load(Ordering::Relaxed);
    let bytes = scan.progress.bytes.load(Ordering::Relaxed);
    let current = scan.progress.current.lock().map(|c| c.clone()).unwrap_or_default();
    let host = app.host.clone();
    topbar(ui, t, app, &host, "scanning");

    let area = ui.available_rect_before_wrap();
    ui.allocate_rect(area, Sense::hover());
    let r = Rect::from_center_size(area.center() - vec2(0.0, 40.0), vec2(area.width().min(560.0), 236.0));
    let narrow = r.width() < 560.0;
    let p = ui.painter().clone();
    card(&p, t, r);
    let inner = r.shrink(24.0);
    spinner(&p, ui.input(|i| i.time), pos2(inner.min.x + 8.0, inner.min.y + 12.0), 7.0, t.iris);
    let head = elided(&p, &format!("Scanning {path}"), W::SemiBold, 17.0, t.text, inner.width() - 30.0);
    p.galley(pos2(inner.min.x + 26.0, inner.min.y + 12.0 - head.size().y / 2.0), head, t.text);

    let stats = [
        ("Files", format::short_number(files)),
        ("Folders", format::short_number(dirs)),
        ("Size", format::size(bytes)),
        ("Time", format::duration(secs)),
    ];
    let cw = inner.width() / stats.len() as f32;
    for (i, (k, v)) in stats.iter().enumerate() {
        let x = inner.min.x + i as f32 * cw;
        label(&p, pos2(x, inner.min.y + 52.0), Align2::LEFT_CENTER, k, W::Medium, 12.0, t.muted);
        label(&p, pos2(x, inner.min.y + 78.0), Align2::LEFT_CENTER, v, W::MonoMedium, if narrow { 16.0 } else { 20.0 }, t.text);
    }
    let cur = elided(&p, &format::tilde(std::path::Path::new(&current)), W::Mono, 11.0, t.subtle, inner.width());
    p.galley(pos2(inner.min.x, inner.min.y + 112.0), cur, t.subtle);

    let note = "Stays on this filesystem. Other disks under it show as grey.";
    let note_y = if narrow { inner.max.y - 46.0 } else { inner.max.y - 14.0 };
    label(&p, pos2(inner.min.x, note_y), Align2::LEFT_CENTER, note, W::Medium, 12.0, t.muted);
    let btn = Rect::from_min_max(pos2(inner.max.x - 120.0, inner.max.y - 30.0), inner.max);
    let mut child = ui.new_child(UiBuilder::new().max_rect(btn).layout(eframe::egui::Layout::right_to_left(eframe::egui::Align::Center)));
    if parts::button(&mut child, t, "Cancel", Btn::Secondary, None, Some("Esc")).clicked() {
        let back = app.view.is_some();
        app.open_disks();
        if back {
            app.screen = Screen::Result;
        }
    }
}
