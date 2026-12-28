//! Start screen: the home folder, a path field and every mounted filesystem.

use std::path::PathBuf;

use eframe::egui::{Align2, CornerRadius, CursorIcon, Id, Rect, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, pos2, vec2};

use super::{bar, card, elided, label, topbar};
use crate::app::{App, PATH_ID, Screen};
use crate::format;
use crate::mounts::Mount;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font};

const GAP: f32 = 12.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let host = app.host.clone();
    let sub = format!("{} · pick a disk or a folder to see what fills it", format::count(app.mounts.len() as u64, "filesystem", "filesystems"));
    topbar(ui, t, app, &host, &sub);
    ui.add_space(18.0);
    ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| places(ui, t, app));
}

fn places(ui: &mut Ui, t: &Theme, app: &mut App) {
    let w = ui.available_width();
    let last = app.view.as_ref().map(|v| (v.tree.root_path.clone(), v.tree.root().size));
    let n = if last.is_some() { 3.0 } else { 2.0 };
    // Narrow windows put the cards under each other.
    let stack = w < 900.0;
    let card_h = 84.0;
    let row_h = if stack { n * card_h + (n - 1.0) * GAP } else { card_h };
    let row = ui.allocate_exact_size(vec2(w, row_h), Sense::hover()).0;
    let cw = if stack { w } else { (w - GAP * (n - 1.0)) / n };
    let mut at = row.min;
    let mut next = |width: f32| {
        let r = Rect::from_min_size(at, vec2(width, card_h));
        if stack {
            at.y += card_h + GAP;
        } else {
            at.x += width + GAP;
        }
        r
    };
    let home = if app.demo { Some(PathBuf::from(crate::demo::HOME)) } else { dirs::home_dir() };
    if let Some(home) = home {
        let r = next(cw);
        let sub = home.to_string_lossy().into_owned();
        if place_card(ui, t, r, "home", Icon::Home, "Home folder", &sub, None).clicked() {
            app.scan(ui.ctx(), home);
        }
    }
    if let Some((path, size)) = last {
        let r = next(cw);
        let sub = format!("{} · {}", format::tilde(&path), format::size(size));
        if place_card(ui, t, r, "last", Icon::Back, "Back to the last scan", &sub, Some("Esc")).clicked() {
            app.screen = Screen::Result;
        }
    }
    path_card(ui, t, app, next(cw));

    ui.add_space(22.0);
    let p = ui.painter().clone();
    let (head, _) = ui.allocate_exact_size(vec2(w, 20.0), Sense::hover());
    label(&p, head.left_center(), Align2::LEFT_CENTER, "Filesystems", W::SemiBold, 14.0, t.text);
    ui.add_space(10.0);

    let cols = if w > 1100.0 {
        3
    } else if w >= 640.0 {
        2
    } else {
        1
    };
    let cw = (w - GAP * (cols as f32 - 1.0)) / cols as f32;
    let mounts = app.mounts.clone();
    for chunk in mounts.chunks(cols) {
        let (row, _) = ui.allocate_exact_size(vec2(w, 112.0), Sense::hover());
        for (i, m) in chunk.iter().enumerate() {
            let r = Rect::from_min_size(pos2(row.min.x + i as f32 * (cw + GAP), row.min.y), vec2(cw, row.height()));
            if mount_card(ui, t, r, m).clicked() {
                app.scan(ui.ctx(), m.path.clone());
            }
        }
        ui.add_space(GAP);
    }
    if mounts.is_empty() {
        let (r, _) = ui.allocate_exact_size(vec2(w, 60.0), Sense::hover());
        label(&p, r.left_center(), Align2::LEFT_CENTER, "No disk filesystems found in /proc/self/mountinfo.", W::Medium, 13.0, t.muted);
    }
}

fn hover_card(ui: &Ui, t: &Theme, r: Rect, id: &str) -> eframe::egui::Response {
    let resp = ui.interact(r, ui.scope_id().with(("place", id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    card(p, t, r);
    if resp.hovered() {
        p.rect(r, CornerRadius::same(12), t.overlay, Stroke::new(1.0, t.hl_med), StrokeKind::Inside);
    }
    resp
}

#[allow(clippy::too_many_arguments)]
fn place_card(ui: &Ui, t: &Theme, r: Rect, id: &str, ic: Icon, name: &str, sub: &str, hint: Option<&str>) -> eframe::egui::Response {
    let resp = hover_card(ui, t, r, id);
    let p = ui.painter();
    let tile = Rect::from_center_size(pos2(r.min.x + 36.0, r.center().y), vec2(36.0, 36.0));
    p.rect_filled(tile, CornerRadius::same(9), Theme::tint(t.iris, 0.16));
    parts::icon(p, tile.center(), ic, 18.0, t.iris);
    let x = tile.max.x + 14.0;
    label(p, pos2(x, r.center().y - 10.0), Align2::LEFT_CENTER, name, W::SemiBold, 14.0, t.text);
    let g = elided(p, sub, W::Mono, 12.0, t.muted, r.max.x - x - 16.0);
    p.galley(pos2(x, r.center().y + 2.0), g, t.muted);
    if let Some(h) = hint {
        let size = parts::kbd_size(p, h);
        parts::kbd(p, t, pos2(r.max.x - 16.0 - size.x, r.min.y + 22.0), h);
    }
    resp
}

fn path_card(ui: &mut Ui, t: &Theme, app: &mut App, r: Rect) {
    let p = ui.painter().clone();
    card(&p, t, r);
    label(&p, pos2(r.min.x + 16.0, r.min.y + 22.0), Align2::LEFT_CENTER, "Scan a folder", W::SemiBold, 14.0, t.text);
    let field = Rect::from_min_max(pos2(r.min.x + 16.0, r.min.y + 40.0), pos2(r.max.x - 92.0, r.max.y - 14.0));
    p.rect(field, CornerRadius::same(6), t.base, Stroke::new(1.0, t.hl_med), StrokeKind::Inside);
    let mut go = false;
    {
        let ui = &mut ui.new_child(UiBuilder::new().max_rect(field.shrink2(vec2(10.0, 5.0))));
        let edit = TextEdit::singleline(&mut app.path_input)
            .id(Id::unique(PATH_ID))
            .font(font(W::Mono, 12.0))
            .hint_text("/path/to/folder")
            .frame(eframe::egui::Frame::NONE)
            .desired_width(f32::INFINITY);
        let resp = ui.add(edit);
        if std::mem::take(&mut app.focus_path_input) {
            resp.request_focus();
        }
        if resp.lost_focus() && ui.input(|i| i.key_pressed(eframe::egui::Key::Enter)) {
            go = true;
        }
    }
    if app.path_input.is_empty() {
        let size = parts::kbd_size(&p, "/");
        parts::kbd(&p, t, pos2(field.max.x - 8.0 - size.x, field.center().y), "/");
    }
    let btn = Rect::from_min_max(pos2(r.max.x - 82.0, field.min.y), pos2(r.max.x - 16.0, field.max.y));
    if parts::button(&mut ui.new_child(UiBuilder::new().max_rect(btn)), t, "Scan", Btn::Primary, None, None).clicked() {
        go = true;
    }
    if go && !app.path_input.trim().is_empty() {
        let raw = app.path_input.trim();
        let path = match raw.strip_prefix('~') {
            Some(rest) => dirs::home_dir().map(|h| h.join(rest.trim_start_matches('/'))).unwrap_or_else(|| PathBuf::from(raw)),
            None => PathBuf::from(raw),
        };
        app.scan(ui.ctx(), path);
    }
}

fn mount_card(ui: &Ui, t: &Theme, r: Rect, m: &Mount) -> eframe::egui::Response {
    let id = m.path.to_string_lossy();
    let resp = hover_card(ui, t, r, &id);
    let p = ui.painter();
    let inner = r.shrink2(vec2(18.0, 16.0));
    parts::icon(p, pos2(inner.min.x + 8.0, inner.min.y + 10.0), Icon::Drive, 16.0, t.subtle);
    let dev = m.device.trim_start_matches("/dev/");
    let meta = format!("{} · {dev}", m.fstype);
    let mw = parts::text_size(p, &meta, W::Mono, 11.0).x;
    let name = elided(p, &m.path.to_string_lossy(), W::SemiBold, 15.0, t.text, inner.width() - mw - 40.0);
    p.galley(pos2(inner.min.x + 26.0, inner.min.y + 10.0 - name.size().y / 2.0), name, t.text);
    label(p, pos2(inner.max.x, inner.min.y + 10.0), Align2::RIGHT_CENTER, &meta, W::Mono, 11.0, t.muted);
    let frac = m.frac();
    let c = t.load(frac);
    let br = Rect::from_min_size(pos2(inner.min.x, inner.center().y - 1.0), vec2(inner.width(), 8.0));
    bar(p, t, br, frac, c);
    let y = inner.max.y - 8.0;
    let left = label(p, pos2(inner.min.x, y), Align2::LEFT_CENTER, &format::size(m.used()), W::MonoMedium, 13.0, t.text);
    label(p, pos2(left.max.x + 6.0, y), Align2::LEFT_CENTER, &format!("used · {}", format::percent(m.used(), m.total)), W::Medium, 12.0, t.muted);
    let free = format!("{} free of {}", format::size(m.free), format::size(m.total));
    label(p, pos2(inner.max.x, y), Align2::RIGHT_CENTER, &free, W::Medium, 12.0, t.subtle);
    resp
}
