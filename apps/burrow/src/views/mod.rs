pub mod connect;
pub mod details;
pub mod extract;
pub mod files;
pub mod grid;
pub mod password;
pub mod pick;
pub mod search;
pub mod sidebar;
pub mod soroi;
pub mod topbar;

use eframe::egui::{Area, Color32, CornerRadius, Id, Order, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};

use crate::app::App;
use crate::fs::{Entry, Kind};
use crate::theme::Theme;
use crate::theme::parts::{self, Icon};

/// Below this window width the sidebar folds away behind a button, and the path gets its own row.
pub const NARROW: f32 = 700.0;

const SIDE_W: f32 = 212.0;

/// Sidebar on the left, then the toolbar, the file table and the details panel.
pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, narrow: bool) {
    topbar::show(ui, t, app, narrow);
    ui.add_space(if narrow { 8.0 } else { 14.0 });
    let mut rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    let picking = app.picking();
    if picking {
        let bar = Rect::from_min_max(pos2(rect.min.x, rect.max.y - pick::height(rect.width())), rect.max);
        rect.max.y = bar.min.y - 12.0;
        pick::show(ui, t, app, bar);
    }
    if app.extract_to.is_some() && !picking {
        let bar = Rect::from_min_max(pos2(rect.min.x, rect.max.y - extract::height(rect.width())), rect.max);
        rect.max.y = bar.min.y - 12.0;
        extract::show(ui, t, app, bar);
    }
    let side_r = Rect::from_min_size(rect.min, vec2(SIDE_W, rect.height()));
    let main = if narrow {
        folded_sidebar(ui, t, app, side_r);
        rect
    } else {
        sidebar::show(ui, t, app, side_r);
        Rect::from_min_max(pos2(side_r.max.x + 14.0, rect.min.y), rect.max)
    };
    let tool_r = Rect::from_min_size(main.min, vec2(main.width(), 36.0));
    let searching = app.search.is_some();
    let toolbar = if searching { search::toolbar } else { files::toolbar };
    let table = if searching { search::table } else { files::table };
    toolbar(ui, t, app, tool_r);
    let body = Rect::from_min_max(pos2(main.min.x, tool_r.max.y + 10.0), main.max);
    // Narrow windows drop the details panel, so the file table keeps room for names.
    let (min_body, min_det) = if picking { (780.0, 260.0) } else { (DETAILS_MIN_BODY, 290.0) };
    if body.width() < min_body {
        table(ui, t, app, body);
        return;
    }
    let det_w = (body.width() * 0.3).clamp(min_det, 380.0);
    let det_r = Rect::from_min_max(pos2(body.max.x - det_w, body.min.y), body.max);
    let table_r = Rect::from_min_max(body.min, pos2(det_r.min.x - 12.0, body.max.y));
    table(ui, t, app, table_r);
    details::show(ui, t, app, det_r);
}

/// The sidebar over the files, after a click on its button. A new folder, Esc or a click next to it closes it.
fn folded_sidebar(ui: &Ui, t: &Theme, app: &mut App, rect: Rect) {
    if app.side_open.as_ref() != Some(&app.dir) {
        app.side_open = None;
        return;
    }
    let area = Area::new(Id::unique("burrow-sidebar")).order(Order::Middle).fixed_pos(rect.min).show(ui.ctx(), |ui| {
        ui.allocate_rect(rect, Sense::click());
        ui.painter().add(t.shadow().as_shape(rect, CornerRadius::same(10)));
        sidebar::show(ui, t, app, rect);
    });
    // The button in the top bar sits above `rect` and closes it by itself.
    let next_to_it = |p: Pos2| p.y > rect.min.y && !area.response.rect.contains(p);
    if ui.input(|i| i.pointer.any_click() && i.pointer.interact_pos().is_some_and(next_to_it)) {
        app.side_open = None;
    }
}

/// Width of the table and details area below which the details panel hides. About a 1240 px window.
const DETAILS_MIN_BODY: f32 = 980.0;

/// The open folder's name, as the window title and the details panel show it.
pub fn dir_label(app: &App) -> String {
    if app.search.is_some() {
        "Search".into()
    } else if app.dir == app.home {
        "Home".into()
    } else if app.in_trash() {
        "Trash".into()
    } else {
        app.dir.file_name().map_or("Computer".into(), |n| n.to_string_lossy().into_owned())
    }
}

pub fn kind_color(t: &Theme, k: Kind) -> Color32 {
    match k {
        Kind::Folder => t.iris,
        Kind::Image => t.rose,
        Kind::Video => t.love,
        Kind::Audio | Kind::Archive => t.gold,
        Kind::Document => t.foam,
        Kind::Code => t.pine,
        Kind::Program => t.love,
        Kind::Text => t.subtle,
        Kind::Other => t.muted,
    }
}

pub fn kind_icon(k: Kind) -> Icon {
    match k {
        Kind::Folder => Icon::Folder,
        Kind::Image => Icon::Picture,
        Kind::Video => Icon::Video,
        Kind::Audio => Icon::Music,
        Kind::Document | Kind::Text => Icon::Doc,
        Kind::Program => Icon::Terminal,
        Kind::Archive => Icon::Archive,
        Kind::Code | Kind::Other => Icon::File,
    }
}

/// The icon of an entry in its kind color. Folders get a tinted body, so they stand out from files.
pub fn glyph(p: &Painter, t: &Theme, center: Pos2, e: &Entry, size: f32, bg: Color32) {
    let c = if e.broken { t.love } else { t.readable(kind_color(t, e.kind), bg) };
    if e.dir {
        let k = size / 16.0;
        let pt = |x: f32, y: f32| center + vec2((x - 8.0) * k, (y - 8.0) * k);
        let body = vec![pt(2.0, 5.5), pt(14.0, 5.5), pt(14.0, 12.5), pt(2.0, 12.5)];
        p.add(Shape::convex_polygon(body, Theme::tint(c, 0.28), Stroke::NONE));
    }
    parts::icon(p, center, kind_icon(e.kind), size, c);
}

/// A large file icon with the extension written on it, for the details panel.
pub fn big_glyph(p: &Painter, t: &Theme, rect: Rect, e: Option<&Entry>) {
    let kind = e.map_or(Kind::Folder, |e| e.kind);
    let c = t.readable(kind_color(t, kind), t.overlay);
    let s = rect.height().min(rect.width());
    let r = Rect::from_center_size(rect.center(), vec2(s * 0.78, s));
    if kind == Kind::Folder {
        let body = Rect::from_min_max(pos2(r.min.x - s * 0.08, r.min.y + s * 0.2), pos2(r.max.x + s * 0.08, r.max.y - s * 0.08));
        let tab = Rect::from_min_size(body.min - vec2(0.0, s * 0.1), vec2(s * 0.36, s * 0.16));
        p.rect_filled(tab, CornerRadius::same(5), Theme::tint(c, 0.5));
        p.rect_filled(body, CornerRadius::same(8), Theme::tint(c, 0.32));
        p.rect_stroke(body, CornerRadius::same(8), Stroke::new(1.5, c), eframe::egui::StrokeKind::Inside);
        return;
    }
    p.rect_filled(r, CornerRadius::same(8), Theme::tint(c, 0.14));
    p.rect_stroke(r, CornerRadius::same(8), Stroke::new(1.5, Theme::tint(c, 0.7)), eframe::egui::StrokeKind::Inside);
    let ext = e
        .and_then(|e| e.base().rsplit_once('.').filter(|(s, _)| !s.is_empty()).map(|(_, x)| x.to_ascii_uppercase()))
        .filter(|x| x.len() <= 5);
    match ext {
        Some(x) => {
            parts::text(p, r.center() + vec2(0.0, s * 0.18), eframe::egui::Align2::CENTER_CENTER, &x, crate::theme::W::Bold, s * 0.15, c);
            parts::icon(p, r.center() - vec2(0.0, s * 0.12), kind_icon(kind), s * 0.32, c);
        }
        None => parts::icon(p, r.center(), kind_icon(kind), s * 0.4, c),
    }
}

/// A turning arc. Drawn by hand so it matches the 1.5 px icon strokes.
pub fn spinner(p: &Painter, time: f64, c: Pos2, radius: f32, color: Color32) {
    let start = (time * 5.0) as f32;
    let pts: Vec<_> = (0..=16)
        .map(|i| {
            let a = start + i as f32 / 16.0 * 4.2;
            c + vec2(a.cos(), a.sin()) * radius
        })
        .collect();
    p.add(Shape::line(pts, Stroke::new(1.6, color)));
}

/// A thin usage bar: track in hl_low, fill in the load color.
pub fn bar(p: &Painter, t: &Theme, r: Rect, frac: f32) {
    p.rect_filled(r, CornerRadius::same(2), t.hl_med.gamma_multiply(0.6));
    let w = r.width() * frac.clamp(0.0, 1.0);
    if w > 0.5 {
        p.rect_filled(Rect::from_min_size(r.min, vec2(w.max(3.0), r.height())), CornerRadius::same(2), t.load(frac));
    }
}
