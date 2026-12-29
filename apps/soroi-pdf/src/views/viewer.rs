//! The open PDF: toolbar, page thumbnails, the pages with their marks and form fields, and search.

use std::collections::HashSet;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, Id, Key, Layout, Pos2, Rect, ScrollArea, Sense, Shape, Stroke,
    TextEdit, Ui, UiBuilder, Vec2, epaint::TextShape, pos2, vec2,
};

use crate::app::{App, Drag, Origin, TexKey, TextSel, Tool};
use crate::engine::{Field, FieldKind};
use crate::files::Purpose;
use crate::plan::{FieldValue, HIGHLIGHTS, INK_WIDTH, INKS, Kind, Markup, NOTE_SIZE, PageRef, Rgb, TEXT_SIZE, normal_angle};
use crate::text::{self, Ch};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font};
use crate::views::{message, separator};

const BAR_H: f32 = 46.0;
/// The height each extra toolbar row adds when the toolbar wraps.
const ROW_H: f32 = 34.0;
const RAIL_W: f32 = 168.0;
const THUMB_W: f32 = 104.0;
const GAP: f32 = 18.0;
const PAD: f32 = 28.0;
const MIN_ZOOM: f32 = 0.25;
const MAX_ZOOM: f32 = 5.0;
const FIELD_FILL: Color32 = Color32::from_rgba_premultiplied(15, 31, 57, 34);
const NOTE_FILL: Color32 = Color32::from_rgb(0xff, 0xd4, 0x00);

/// Maps a page's display space (points, y down, before the turn the plan adds) to the screen.
#[derive(Clone, Copy)]
struct View {
    origin: Pos2,
    zoom: f32,
    w: f32,
    h: f32,
    rotate: i32,
}

fn turned(w: f32, h: f32, rotate: i32) -> Vec2 {
    if rotate % 180 == 90 { vec2(h, w) } else { vec2(w, h) }
}

impl View {
    fn to_screen(self, p: [f32; 2]) -> Pos2 {
        let [x, y] = p;
        let (u, v) = match self.rotate {
            90 => (self.h - y, x),
            180 => (self.w - x, self.h - y),
            270 => (y, self.w - x),
            _ => (x, y),
        };
        self.origin + vec2(u, v) * self.zoom
    }

    fn to_page(self, s: Pos2) -> [f32; 2] {
        let d = (s - self.origin) / self.zoom;
        let [x, y] = match self.rotate {
            90 => [d.y, self.h - d.x],
            180 => [self.w - d.x, self.h - d.y],
            270 => [self.w - d.y, d.x],
            _ => [d.x, d.y],
        };
        [x.clamp(0.0, self.w), y.clamp(0.0, self.h)]
    }

    fn rect(self, r: [f32; 4]) -> Rect {
        Rect::from_two_pos(self.to_screen([r[0], r[1]]), self.to_screen([r[0] + r[2], r[1] + r[3]]))
    }
}

fn rgb(c: Rgb) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn alpha(c: Rgb, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], a)
}

pub fn zoom_by(app: &mut App, f: f32) {
    if let Some(d) = &mut app.doc {
        d.zoom = (d.zoom * f).clamp(MIN_ZOOM, MAX_ZOOM);
        d.fit = false;
        d.scroll_to = Some(d.current);
    }
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let full = ui.max_rect();
    let Some(d) = &app.doc else { return };
    if let Some(e) = d.error.clone() {
        let back = Rect::from_center_size(full.center() + vec2(0.0, 80.0), vec2(160.0, 32.0));
        message(ui, t, Icon::X, "This PDF cannot be opened", &e);
        let b = ui.scope_builder(UiBuilder::new().max_rect(back).layout(Layout::top_down(Align::Center)), |ui| {
            parts::button(ui, t, "All PDFs", Btn::Secondary, Some(Icon::Back), None)
        });
        if b.inner.clicked() {
            app.close();
        }
        return;
    }
    if !d.ready {
        message(ui, t, Icon::Page, "Opening…", &d.name.clone());
        return;
    }
    let rows: &[&[Tools]] = match full.width() {
        w if w < 700.0 => &[&[edit_tools], &[page_tools, view_tools], &[]],
        w if w < 1170.0 => &[&[edit_tools], &[page_tools, view_tools]],
        _ => &[&[edit_tools, page_tools, view_tools]],
    };
    // The save buttons go on a row of their own when the first one has no room.
    let files = if rows.len() == 3 { 2 } else { 0 };
    let mut top = full.min.y;
    for (i, groups) in rows.iter().enumerate() {
        let h = if i == 0 { BAR_H } else { ROW_H };
        let row = Rect::from_min_size(pos2(full.min.x + 14.0, top), vec2(full.width() - 28.0, h));
        ui.scope_builder(UiBuilder::new().max_rect(row).layout(Layout::left_to_right(Align::Center)), |ui| {
            ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
            for (j, tools) in groups.iter().enumerate() {
                if j > 0 {
                    separator(ui, t);
                }
                tools(ui, t, app);
            }
            if i == files {
                file_tools(ui, t, app);
            }
        });
        top += h;
    }
    if rows.len() > 1 {
        top += 6.0;
    }
    if app.doc.as_ref().is_some_and(|d| d.locked) {
        let line = "This PDF is protected. You can read, search and print it, but PDF cannot change it.";
        let c = t.readable(t.gold, t.base);
        let line = ui.painter().layout(line.into(), font(W::Medium, 12.5), c, full.width() - 40.0);
        let extra = line.size().y - line.rows[0].height();
        let r = Rect::from_min_size(pos2(full.min.x, top), vec2(full.width(), 32.0 + extra));
        ui.painter().rect_filled(r, 0.0, Theme::tint(t.gold, 0.14));
        let at = Align2::LEFT_CENTER.anchor_size(pos2(r.min.x + 20.0, r.center().y), line.size());
        ui.painter().galley(at.min, line, c);
        top = r.max.y;
    }
    // A narrow window gives the room of the thumbnails to the page.
    let rail_w = if full.width() < 640.0 { 0.0 } else { RAIL_W };
    let rail = Rect::from_min_max(pos2(full.min.x, top), pos2(full.min.x + rail_w, full.max.y));
    let pages = Rect::from_min_max(pos2(rail.max.x, top), full.max);
    ui.painter().rect_filled(rail, 0.0, t.surface);
    ui.painter().rect_filled(pages, 0.0, t.base);
    let mut keep = HashSet::new();
    if rail_w > 0.0 {
        ui.scope_builder(UiBuilder::new().max_rect(rail), |ui| thumbnails(ui, t, app, &mut keep));
    }
    ui.scope_builder(UiBuilder::new().max_rect(pages), |ui| page_view(ui, t, app, &mut keep));
    if app.doc.as_ref().is_some_and(|d| d.search.open) {
        search_bar(ui, t, app, pages);
    }
    app.trim_textures(&keep);
}

fn tool_button(ui: &mut Ui, t: &Theme, app: &mut App, ic: Icon, tool: Tool, tip: &str) {
    let on = app.doc.as_ref().is_some_and(|d| d.tool == tool);
    if parts::icon_button(ui, t, ic, on).on_hover_text(tip).clicked()
        && let Some(d) = &mut app.doc
    {
        d.tool = tool;
        d.sel = None;
    }
}

fn swatches(ui: &mut Ui, t: &Theme, colors: &[Rgb], current: Rgb) -> Option<Rgb> {
    let mut out = None;
    for &c in colors {
        let (r, resp) = ui.allocate_exact_size(vec2(24.0, 29.0), Sense::click());
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
        if c == current {
            ui.painter().rect_filled(r.shrink2(vec2(0.0, 2.5)), CornerRadius::same(7), Theme::tint(t.iris, 0.2));
        } else if resp.hovered() {
            ui.painter().rect_filled(r.shrink2(vec2(0.0, 2.5)), CornerRadius::same(7), t.hl_low);
        }
        ui.painter().circle_filled(r.center(), 7.0, rgb(c));
        if resp.clicked() {
            out = Some(c);
        }
    }
    out
}

type Tools = fn(&mut Ui, &Theme, &mut App);

fn edit_tools(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(d) = &app.doc else { return };
    let locked = d.locked;
    let (tool, hl, ink) = (d.tool, d.highlight, d.ink);
    let (can_undo, can_redo) = (d.history.can_undo(), d.history.can_redo());
    ui.add_enabled_ui(!locked, |ui| {
        tool_button(ui, t, app, Icon::Pointer, Tool::Select, "Select text and fill in forms (V)");
        tool_button(ui, t, app, Icon::Highlight, Tool::Highlight, "Highlight text (H)");
        tool_button(ui, t, app, Icon::Pen, Tool::Draw, "Draw (D)");
        tool_button(ui, t, app, Icon::Text, Tool::Text, "Add text (T)");
        tool_button(ui, t, app, Icon::Note, Tool::Note, "Add a note (N)");
    });
    let picked = match tool {
        Tool::Highlight => swatches(ui, t, &HIGHLIGHTS, hl).map(|c| (true, c)),
        Tool::Draw | Tool::Text => swatches(ui, t, &INKS, ink).map(|c| (false, c)),
        _ => None,
    };
    if let (Some((is_hl, c)), Some(d)) = (picked, &mut app.doc) {
        if is_hl { d.highlight = c } else { d.ink = c }
    }
    separator(ui, t);
    ui.add_enabled_ui(can_undo, |ui| {
        if parts::icon_button(ui, t, Icon::Undo, false).on_hover_text(format!("Undo  {}", parts::key_hint("Ctrl+Z"))).clicked() {
            app.undo();
        }
    });
    ui.add_enabled_ui(can_redo, |ui| {
        if parts::icon_button(ui, t, Icon::Redo, false).on_hover_text(format!("Redo  {}", parts::key_hint("Ctrl+Y"))).clicked() {
            app.redo();
        }
    });
}

fn page_tools(ui: &mut Ui, t: &Theme, app: &mut App) {
    let ctx = ui.ctx().clone();
    let Some(d) = &app.doc else { return };
    let locked = d.locked;
    let many = d.targets().len() > 1;
    let which = if many { "the selected pages" } else { "this page" };
    ui.add_enabled_ui(!locked, |ui| {
        if parts::icon_button(ui, t, Icon::RotateLeft, false).on_hover_text(format!("Turn {which} left")).clicked() {
            app.rotate(-90);
        }
        if parts::icon_button(ui, t, Icon::RotateRight, false).on_hover_text(format!("Turn {which} right")).clicked() {
            app.rotate(90);
        }
        if parts::icon_button(ui, t, Icon::Trash, false).on_hover_text(format!("Delete {which}")).clicked() {
            app.delete_pages();
        }
        if parts::icon_button(ui, t, Icon::AddPages, false).on_hover_text("Add the pages of another PDF at the end").clicked() {
            app.pick_file(&ctx, Purpose::AddPages);
        }
    });
    if parts::icon_button(ui, t, Icon::Split, false).on_hover_text(format!("Save {which} as a new PDF")).clicked() {
        app.extract();
    }
}

fn view_tools(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(d) = &app.doc else { return };
    let n = d.plan().pages.len();
    let current = d.current;
    let zoom = d.zoom;
    if parts::icon_button(ui, t, Icon::ZoomOut, false).on_hover_text("Zoom out").clicked() {
        zoom_by(app, 1.0 / 1.2);
    }
    let label = format!("{:.0}%", zoom * 100.0);
    let (r, resp) = ui.allocate_exact_size(vec2(46.0, 29.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Fit the width");
    if resp.hovered() {
        ui.painter().rect_filled(r, CornerRadius::same(7), t.hl_low);
    }
    parts::text(ui.painter(), r.center(), Align2::CENTER_CENTER, &label, W::MonoMedium, 11.5, t.subtle);
    if resp.clicked()
        && let Some(d) = &mut app.doc
    {
        d.fit = true;
    }
    if parts::icon_button(ui, t, Icon::ZoomIn, false).on_hover_text("Zoom in").clicked() {
        zoom_by(app, 1.2);
    }
    separator(ui, t);
    page_jump(ui, t, app, current, n);
    if parts::icon_button(ui, t, Icon::Search, app.doc.as_ref().is_some_and(|d| d.search.open)).on_hover_text(format!("Search  {}", parts::key_hint("Ctrl+F"))).clicked()
        && let Some(d) = &mut app.doc
    {
        d.search.open = !d.search.open;
        d.search.focus = d.search.open;
    }
}

fn file_tools(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(d) = &app.doc else { return };
    let locked = d.locked;
    let dirty = d.dirty();
    let saving = d.saving;
    let in_file = matches!(d.origin, Origin::File(_));
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
        ui.add_enabled_ui(dirty && !saving && !locked, |ui| {
            if parts::button(ui, t, "Save", Btn::Primary, None, Some(&parts::key_hint("Ctrl+S"))).on_hover_text("Save over this PDF").clicked() {
                app.save();
            }
        });
        ui.add_enabled_ui(!saving, |ui| {
            let tip = if in_file { "Save the result as a new file" } else { "Save the result as a new PDF and keep this one" };
            if parts::button(ui, t, "Save as new", Btn::Secondary, None, None).on_hover_text(tip).clicked() {
                app.save_as_new();
            }
        });
        ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
        if parts::icon_button(ui, t, Icon::Print, false).on_hover_text(format!("Print  {}", parts::key_hint("Ctrl+P"))).clicked() {
            app.print();
        }
        if parts::icon_button(ui, t, Icon::Download, false).on_hover_text("Save a copy as a file").clicked() {
            app.export();
        }
        if parts::icon_button(ui, t, Icon::Folder, false).on_hover_text(if in_file { super::SHOW } else { super::SAVE_AND_SHOW }).clicked() {
            app.show_file();
        }
        if parts::icon_button(ui, t, Icon::Copy, false).on_hover_text("Copy the file, to paste it in a folder, mail or chat").clicked() {
            app.copy_file();
        }
        if in_file && parts::icon_button(ui, t, Icon::Bookmark, false).on_hover_text("Keep a copy in your PDFs, where it syncs").clicked() {
            app.keep_in_library();
        }
    });
}

fn page_jump(ui: &mut Ui, t: &Theme, app: &mut App, current: usize, n: usize) {
    let id = Id::unique("page-jump");
    let focused = ui.memory(|m| m.has_focus(id));
    let Some(d) = &mut app.doc else { return };
    if !focused {
        d.page_input = (current + 1).to_string();
    }
    let (r, _) = ui.allocate_exact_size(vec2(40.0, 26.0), Sense::hover());
    ui.painter().rect_filled(r, CornerRadius::same(6), t.overlay);
    {
        let out = ui.put(
            r,
            TextEdit::singleline(&mut d.page_input)
                .id(id)
                .frame(egui::Frame::NONE)
                .font(font(W::MonoMedium, 12.0))
                .align(Align2::CENTER_CENTER)
                .desired_width(r.width())
                .char_limit(5),
        );
        if out.lost_focus()
            && ui.input(|i| i.key_pressed(Key::Enter))
            && let Ok(p) = d.page_input.trim().parse::<usize>()
        {
            let to = p.clamp(1, n.max(1)) - 1;
            d.current = to;
            d.scroll_to = Some(to);
        }
        out.on_hover_text("Go to page");
    }
    let (r, _) = ui.allocate_exact_size(vec2(parts::text_size(ui.painter(), &format!("/ {n}"), W::MonoMedium, 12.0).x + 12.0, 29.0), Sense::hover());
    parts::text(ui.painter(), r.left_center() + vec2(6.0, 0.0), Align2::LEFT_CENTER, &format!("/ {n}"), W::MonoMedium, 12.0, t.muted);
}

struct Slot {
    pref: PageRef,
    src: u64,
    w: f32,
    h: f32,
    top: f32,
    size: Vec2,
}

/// The page list with each page's place, at `zoom` screen points per PDF point.
fn layout(app: &App, zoom: f32, gap: f32, pad: f32) -> (Vec<Slot>, f32, f32) {
    let Some(d) = &app.doc else { return (Vec::new(), 0.0, 0.0) };
    let mut y = pad;
    let mut widest: f32 = 0.0;
    let mut out = Vec::with_capacity(d.plan().pages.len());
    for pref in &d.plan().pages {
        let (w, h) = d.info(pref.key).map_or((612.0, 792.0), |i| (i.w, i.h));
        let size = turned(w, h, normal_angle(pref.rotate)) * zoom;
        let src = d.sources.get(pref.key.source as usize).map_or(0, |s| s.key);
        out.push(Slot { pref: *pref, src, w, h, top: y, size });
        y += size.y + gap;
        widest = widest.max(size.x);
    }
    (out, y - gap + pad, widest)
}

fn fit_zoom(app: &App, width: f32) -> f32 {
    let Some(d) = &app.doc else { return 1.0 };
    let widest = d
        .plan()
        .pages
        .iter()
        .map(|p| d.info(p.key).map_or(612.0, |i| turned(i.w, i.h, normal_angle(p.rotate)).x))
        .fold(1.0_f32, f32::max);
    ((width - 2.0 * PAD - 14.0) / widest).clamp(MIN_ZOOM, MAX_ZOOM)
}

fn page_view(ui: &mut Ui, t: &Theme, app: &mut App, keep: &mut HashSet<TexKey>) {
    let area = ui.max_rect();
    if app.doc.as_ref().is_some_and(|d| d.fit) {
        let z = fit_zoom(app, area.width());
        if let Some(d) = &mut app.doc {
            d.zoom = z;
        }
    }
    if ui.rect_contains_pointer(area) {
        let z = ui.input(|i| i.zoom_delta());
        if (z - 1.0).abs() > 0.001 {
            zoom_by(app, z);
        }
    }
    let Some(d) = &app.doc else { return };
    let zoom = d.zoom;
    let (slots, height, widest) = layout(app, zoom, GAP, PAD);
    let width = area.width().max(widest + 2.0 * PAD);
    let mut sa = ScrollArea::both().id_salt("pages").auto_shrink([false, false]);
    let jump = app.doc.as_mut().and_then(|d| d.scroll_to.take());
    if let Some(i) = jump.and_then(|i| slots.get(i)) {
        sa = sa.vertical_scroll_offset((i.top - 12.0).max(0.0));
    }
    sa.show_viewport(ui, |ui, vp| {
        ui.set_min_size(vec2(width, height));
        let origin = ui.min_rect().min;
        let mid = vp.center().y;
        let mut seen = None;
        for (i, s) in slots.iter().enumerate() {
            if seen.is_none() && mid < s.top + s.size.y + GAP {
                seen = Some(i);
            }
            if s.top > vp.max.y + 300.0 || s.top + s.size.y < vp.min.y - 300.0 {
                continue;
            }
            let r = Rect::from_min_size(origin + vec2((width - s.size.x) / 2.0, s.top), s.size);
            let view = View { origin: r.min, zoom, w: s.w, h: s.h, rotate: normal_angle(s.pref.rotate) };
            // A turned page draws from its turned corner, so the view's origin is the rect's top left.
            page(ui, t, app, i, r, view, s, keep);
        }
        if jump.is_none()
            && let (Some(i), Some(d)) = (seen, &mut app.doc)
            && d.drag.is_none()
        {
            d.current = i;
        }
    });
}

fn hit(hits: &[(u64, Rect)], p: Pos2) -> Option<u64> {
    hits.iter().rev().find(|(_, r)| r.expand(3.0).contains(p)).map(|(id, _)| *id)
}

fn text_galley(ui: &Ui, s: &str, size: f32, c: Color32) -> std::sync::Arc<egui::Galley> {
    let s = if s.is_empty() { " " } else { s };
    ui.fonts_mut(|f| f.layout_no_wrap(s.to_string(), font(W::Regular, size), c))
}

#[allow(clippy::too_many_arguments)]
fn page(ui: &mut Ui, t: &Theme, app: &mut App, i: usize, r: Rect, view: View, s: &Slot, keep: &mut HashSet<TexKey>) {
    let p = ui.painter().clone();
    p.add(t.shadow_sm().as_shape(r, CornerRadius::same(2)));
    p.rect_filled(r, CornerRadius::same(2), Color32::WHITE);
    let ppp = ui.ctx().pixels_per_point();
    let tk = TexKey { key: s.src, page: s.pref.key.index, rotate: view.rotate };
    keep.insert(tk);
    match app.texture(s.src, tk.page, tk.rotate, view.zoom * ppp, false) {
        Some(tex) => {
            p.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => {
            parts::text(&p, r.center(), Align2::CENTER_CENTER, &format!("Page {}", i + 1), W::Medium, 13.0, Color32::from_gray(150));
        }
    }
    app.want_text(s.pref.key);
    let Some(d) = &app.doc else { return };
    let (tool, locked, hl, ink) = (d.tool, d.locked, d.highlight, d.ink);
    let chars: Vec<Ch> = d.chars(s.pref.key).cloned().unwrap_or_default();
    let markups: Vec<Markup> = d.plan().markups_on(s.pref.key).cloned().collect();
    let fields: Vec<(Field, FieldValue)> = d.fields_on(s.pref.key).map(|f| (f.clone(), d.field_value(f))).collect();
    let sel = d.sel.filter(|x| x.page == i);
    let (picked, editing) = (d.picked, d.editing);
    let hits_here: Vec<(usize, usize, bool)> = if d.search.open {
        d.search.hits.iter().enumerate().filter(|(_, h)| h.0 == i).map(|(k, h)| (h.1, h.2, k == d.search.current)).collect()
    } else {
        Vec::new()
    };
    let live = match &d.drag {
        Some(Drag::Ink { page, points }) if *page == i => Some(points.clone()),
        _ => None,
    };
    let live_box = match &d.drag {
        Some(Drag::Box { page, from, to }) if *page == i => Some([from[0].min(to[0]), from[1].min(to[1]), (from[0] - to[0]).abs(), (from[1] - to[1]).abs()]),
        _ => None,
    };

    for (a, b, now) in hits_here {
        for rr in text::line_rects(&chars, a, b) {
            let c = if now { Color32::from_rgba_unmultiplied(255, 140, 0, 150) } else { Color32::from_rgba_unmultiplied(255, 200, 0, 90) };
            p.rect_filled(view.rect(rr).expand(1.0), CornerRadius::same(2), c);
        }
    }

    // Marks, as they will be written. Each leaves the screen rect that picks it.
    let mut hits: Vec<(u64, Rect)> = Vec::new();
    for m in &markups {
        let rect = match &m.kind {
            Kind::Highlight { rects, color } => {
                let mut all = Rect::NOTHING;
                for rr in rects {
                    let sr = view.rect(*rr);
                    p.rect_filled(sr, CornerRadius::ZERO, alpha(*color, 100));
                    all = all.union(sr);
                }
                all
            }
            Kind::Ink { points, color, width } => {
                let pts: Vec<Pos2> = points.iter().map(|q| view.to_screen(*q)).collect();
                let all = Rect::from_points(&pts);
                p.add(Shape::line(pts, Stroke::new(width * view.zoom, rgb(*color))));
                all.expand(width * view.zoom)
            }
            Kind::Text { at, text, size, color, rotate } => {
                let g = text_galley(ui, text, size * view.zoom, rgb(*color));
                let angle = (normal_angle(view.rotate - rotate) as f32).to_radians();
                let pos = view.to_screen(*at);
                let gsize = g.size();
                if editing != Some(m.id) {
                    p.add(TextShape::new(pos, g, rgb(*color)).with_angle(angle));
                }
                let rot = egui::emath::Rot2::from_angle(angle);
                let corners = [vec2(0.0, 0.0), vec2(gsize.x, 0.0), vec2(0.0, gsize.y), gsize].map(|c| pos + rot * c);
                Rect::from_points(&corners)
            }
            Kind::Note { at, text } => {
                let nr = view.rect([at[0], at[1], NOTE_SIZE, NOTE_SIZE]);
                p.rect_filled(nr, CornerRadius::same(3), NOTE_FILL);
                parts::icon(&p, nr.center(), Icon::Note, nr.width() * 0.7, Color32::from_rgb(0x5c, 0x46, 0x00));
                if editing != Some(m.id) && !text.is_empty() {
                    ui.interact(nr, Id::unique(("note-tip", m.id)), Sense::hover()).on_hover_text(text);
                }
                nr
            }
        };
        if picked == Some(m.id) {
            p.rect_filled(rect.expand(4.0), CornerRadius::same(4), Theme::tint(t.iris, 0.16));
        }
        hits.push((m.id, rect));
    }
    if let Some(pts) = live {
        let pts: Vec<Pos2> = pts.iter().map(|q| view.to_screen(*q)).collect();
        p.add(Shape::line(pts, Stroke::new(INK_WIDTH * view.zoom, rgb(ink))));
    }
    if let Some(b) = live_box {
        p.rect_filled(view.rect(b), CornerRadius::ZERO, alpha(hl, 100));
    }
    if let Some(x) = sel {
        for rr in text::line_rects(&chars, x.from, x.to) {
            p.rect_filled(view.rect(rr), CornerRadius::ZERO, Color32::from_rgba_unmultiplied(66, 133, 244, 80));
        }
    }

    let resp = ui.interact(r, Id::unique(("page", i)), Sense::click_and_drag());
    let fields_live = tool == Tool::Select && !locked;
    form_fields(ui, app, &fields, view, fields_live);
    edit_markups(ui, t, app, &markups, view);

    let reach = 24.0 / view.zoom;
    if resp.hovered()
        && let Some(pp) = resp.hover_pos()
    {
        let pt = view.to_page(pp);
        let icon = match tool {
            _ if locked => {
                if text::nearest(&chars, pt, 2.0).is_some() { CursorIcon::Text } else { CursorIcon::Default }
            }
            Tool::Select if hit(&hits, pp).is_some() => CursorIcon::Grab,
            Tool::Select | Tool::Highlight if text::nearest(&chars, pt, 2.0).is_some() => CursorIcon::Text,
            Tool::Highlight | Tool::Draw => CursorIcon::Crosshair,
            Tool::Text => CursorIcon::Text,
            Tool::Note => CursorIcon::Cell,
            Tool::Select => CursorIcon::Default,
        };
        ui.ctx().set_cursor_icon(icon);
    }
    let tool = if locked { Tool::Select } else { tool };
    if resp.drag_started()
        && let Some(start) = ui.input(|x| x.pointer.press_origin())
    {
        let pt = view.to_page(start);
        let near = text::nearest(&chars, pt, reach).map(|k| k + text::past_middle(&chars, k, pt) as usize);
        let drag = match tool {
            Tool::Select if !locked && hit(&hits, start).is_some() => {
                let id = hit(&hits, start).unwrap_or_default();
                Some(Drag::Move { id, last: pt, moved: false })
            }
            Tool::Select | Tool::Highlight if near.is_some() => {
                let k = near.unwrap_or_default();
                Some(Drag::Select(TextSel { page: i, anchor: k, from: k, to: k }))
            }
            Tool::Highlight => Some(Drag::Box { page: i, from: pt, to: pt }),
            Tool::Draw => Some(Drag::Ink { page: i, points: vec![pt] }),
            _ => None,
        };
        if let Some(d) = &mut app.doc {
            if let Some(Drag::Move { id, .. }) = &drag {
                d.picked = Some(*id);
            } else {
                d.picked = None;
            }
            d.sel = None;
            d.current = i;
            d.drag = drag;
        }
    }
    if resp.dragged()
        && let Some(pp) = resp.interact_pointer_pos()
    {
        let pt = view.to_page(pp);
        let mut shift = None;
        if let Some(d) = &mut app.doc {
            match &mut d.drag {
                Some(Drag::Select(x)) => {
                    if let Some(k) = text::nearest(&chars, pt, f32::MAX) {
                        let end = k + text::past_middle(&chars, k, pt) as usize;
                        (x.from, x.to) = (x.anchor.min(end), x.anchor.max(end));
                        d.sel = Some(*x);
                    }
                }
                Some(Drag::Ink { points, .. }) => {
                    let last = points.last().copied().unwrap_or(pt);
                    if (last[0] - pt[0]).hypot(last[1] - pt[1]) * view.zoom > 1.5 {
                        points.push(pt);
                    }
                }
                Some(Drag::Box { to, .. }) => *to = pt,
                Some(Drag::Move { id, last, moved }) => {
                    let by = [pt[0] - last[0], pt[1] - last[1]];
                    if by != [0.0, 0.0] {
                        shift = Some((*id, by, !*moved));
                        *last = pt;
                        *moved = true;
                    }
                }
                _ => {}
            }
        }
        if let Some((id, by, first)) = shift {
            app.shift_markup(id, by, first);
        }
    }
    if resp.drag_stopped() {
        let drag = app.doc.as_mut().and_then(|d| d.drag.take());
        let key = s.pref.key;
        match drag {
            Some(Drag::Select(x)) if tool == Tool::Highlight => {
                if x.to > x.from {
                    let rects = text::line_rects(&chars, x.from, x.to);
                    app.add_markup(key, Kind::Highlight { rects, color: hl });
                }
                if let Some(d) = &mut app.doc {
                    d.sel = None;
                }
            }
            Some(Drag::Ink { points, .. }) if points.len() > 1 => {
                app.add_markup(key, Kind::Ink { points, color: ink, width: INK_WIDTH });
            }
            Some(Drag::Box { from, to, .. }) => {
                let b = [from[0].min(to[0]), from[1].min(to[1]), (from[0] - to[0]).abs(), (from[1] - to[1]).abs()];
                if b[2] * view.zoom > 4.0 && b[3] * view.zoom > 4.0 {
                    app.add_markup(key, Kind::Highlight { rects: vec![b], color: hl });
                }
            }
            _ => {}
        }
    }
    if resp.clicked()
        && let Some(pp) = resp.interact_pointer_pos()
    {
        let pt = view.to_page(pp);
        let on = hit(&hits, pp);
        let kind_of = |id: u64| markups.iter().find(|m| m.id == id).map(|m| &m.kind);
        app.finish_editing();
        if let Some(d) = &mut app.doc {
            d.current = i;
            d.sel = None;
            d.picked = None;
        }
        match tool {
            Tool::Select => {
                if let Some(id) = on {
                    let editable = matches!(kind_of(id), Some(Kind::Text { .. } | Kind::Note { .. }));
                    if editable && resp.double_clicked() {
                        app.start_editing(id, false);
                    } else if let Some(d) = &mut app.doc {
                        d.picked = Some(id);
                    }
                }
            }
            Tool::Text => match on.filter(|id| matches!(kind_of(*id), Some(Kind::Text { .. }))) {
                Some(id) => app.start_editing(id, false),
                None => {
                    let at = [pt[0], (pt[1] - TEXT_SIZE * 0.6).max(0.0)];
                    let id = app.add_markup(s.pref.key, Kind::Text { at, text: String::new(), size: TEXT_SIZE, color: ink, rotate: view.rotate });
                    app.start_editing(id, true);
                }
            },
            Tool::Note => match on.filter(|id| matches!(kind_of(*id), Some(Kind::Note { .. }))) {
                Some(id) => app.start_editing(id, false),
                None => {
                    let at = [(pt[0] - NOTE_SIZE / 2.0).max(0.0), (pt[1] - NOTE_SIZE / 2.0).max(0.0)];
                    let id = app.add_markup(s.pref.key, Kind::Note { at, text: String::new() });
                    app.start_editing(id, true);
                }
            },
            _ => {}
        }
    }
}

/// Form widgets over the page. With another tool than Select they only show their values.
fn form_fields(ui: &mut Ui, app: &mut App, fields: &[(Field, FieldValue)], view: View, live: bool) {
    let black = Color32::from_gray(20);
    let p = ui.painter().clone();
    for (k, (f, value)) in fields.iter().enumerate() {
        let r = view.rect(f.rect);
        let enabled = live && !f.readonly;
        if !f.readonly {
            p.rect_filled(r, CornerRadius::same(1), FIELD_FILL);
        }
        let id = Id::unique(("field", &f.name, f.page, k));
        match (&f.kind, value) {
            (FieldKind::Text { multiline }, FieldValue::Text(v)) => {
                let size = if *multiline { (11.0 * view.zoom).min(r.height() * 0.8) } else { (r.height() * 0.62).clamp(4.0, 12.0 * view.zoom) };
                if !enabled {
                    p.with_clip_rect(r).text(r.left_center() + vec2(2.0 * view.zoom, 0.0), Align2::LEFT_CENTER, v, font(W::Regular, size), black);
                    continue;
                }
                let mut buf = v.clone();
                let edit = if *multiline { TextEdit::multiline(&mut buf) } else { TextEdit::singleline(&mut buf) };
                let out = ui.put(
                    r,
                    edit.id(id)
                        .frame(egui::Frame::NONE)
                        .font(font(W::Regular, size))
                        .text_color(black)
                        .margin(vec2(2.0 * view.zoom, 0.0))
                        .align(if *multiline { Align2::LEFT_TOP } else { Align2::LEFT_CENTER })
                        .desired_width(r.width()),
                );
                if out.changed() {
                    app.set_field(&f.name, FieldValue::Text(buf));
                }
            }
            (FieldKind::Check, FieldValue::Checked(on)) => {
                if *on {
                    parts::icon(&p, r.center(), Icon::Check, r.height().min(r.width()) * 0.9, black);
                }
                if enabled {
                    let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                    if resp.clicked() {
                        app.set_field(&f.name, FieldValue::Checked(!on));
                    }
                }
            }
            (FieldKind::Radio, FieldValue::Choice(v)) => {
                if *v == f.export {
                    p.circle_filled(r.center(), r.height().min(r.width()) * 0.25, black);
                }
                if enabled {
                    let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                    if resp.clicked() {
                        app.set_field(&f.name, FieldValue::Choice(f.export.clone()));
                    }
                }
            }
            (FieldKind::Choice { options }, FieldValue::Text(v)) => {
                let size = (r.height() * 0.6).clamp(4.0, 12.0 * view.zoom);
                p.with_clip_rect(r).text(r.left_center() + vec2(3.0 * view.zoom, 0.0), Align2::LEFT_CENTER, v, font(W::Regular, size), black);
                if !enabled {
                    continue;
                }
                let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                let mut chosen = None;
                egui::Popup::menu(&resp).width(r.width().max(140.0)).show(|ui| {
                    for o in options {
                        if ui.selectable_label(o == v, o).clicked() {
                            chosen = Some(o.clone());
                        }
                    }
                });
                if let Some(o) = chosen {
                    app.set_field(&f.name, FieldValue::Text(o));
                }
            }
            _ => {}
        }
    }
}

/// The editor of the text or note being typed into.
fn edit_markups(ui: &mut Ui, t: &Theme, app: &mut App, markups: &[Markup], view: View) {
    let Some(id) = app.doc.as_ref().and_then(|d| d.editing) else { return };
    let Some(m) = markups.iter().find(|m| m.id == id) else { return };
    let focus = app.doc.as_ref().is_some_and(|d| d.focus_edit);
    let eid = Id::unique(("markup-edit", id));
    let (changed, lost, value) = match &m.kind {
        Kind::Text { at, text, size, color, .. } => {
            let mut buf = text.clone();
            let fs = size * view.zoom;
            let g = text_galley(ui, &buf, fs, rgb(*color));
            let r = Rect::from_min_size(view.to_screen(*at), vec2(g.size().x + fs * 2.0, g.size().y).max(vec2(fs * 6.0, fs * 1.3)));
            ui.painter().rect_filled(r.expand(3.0), CornerRadius::same(3), Theme::tint(t.iris, 0.12));
            let out = ui.put(r, TextEdit::multiline(&mut buf).id(eid).frame(egui::Frame::NONE).font(font(W::Regular, fs)).text_color(rgb(*color)).margin(vec2(0.0, 0.0)).desired_width(r.width()).desired_rows(1));
            (out.changed(), out.lost_focus(), buf)
        }
        Kind::Note { at, text } => {
            let nr = view.rect([at[0], at[1], NOTE_SIZE, NOTE_SIZE]);
            let mut buf = text.clone();
            let mut out = None;
            egui::Area::new(Id::unique(("note-pop", id))).order(egui::Order::Foreground).fixed_pos(nr.left_bottom() + vec2(0.0, 6.0)).show(ui.ctx(), |ui| {
                egui::Frame::NONE.fill(Color32::from_rgb(0xff, 0xf3, 0xb0)).corner_radius(8).shadow(t.shadow_sm()).inner_margin(10).show(ui, |ui| {
                    out = Some(
                        ui.add(
                            TextEdit::multiline(&mut buf)
                                .id(eid)
                                .frame(egui::Frame::NONE)
                                .font(font(W::Regular, 13.0))
                                .text_color(Color32::from_gray(25))
                                .hint_text(egui::RichText::new("Write a note").color(Color32::from_gray(120)))
                                .desired_width(220.0)
                                .desired_rows(4),
                        ),
                    );
                });
            });
            let out = out.expect("the note editor runs");
            (out.changed(), out.lost_focus(), buf)
        }
        _ => return,
    };
    if focus {
        ui.memory_mut(|mem| mem.request_focus(eid));
        if let Some(d) = &mut app.doc {
            d.focus_edit = false;
        }
    }
    if changed {
        app.set_markup_text(id, value);
    }
    if lost {
        app.finish_editing();
    }
}

fn thumbnails(ui: &mut Ui, t: &Theme, app: &mut App, keep: &mut HashSet<TexKey>) {
    let area = ui.max_rect();
    let Some(d) = &app.doc else { return };
    let n = d.plan().pages.len();
    let (current, selected) = (d.current, d.selected.clone());
    let scroll_to = d.scroll_to;
    let dragging = matches!(d.drag, Some(Drag::Pages { .. }));
    let p = ui.painter().clone();
    parts::text(&p, pos2(area.min.x + 18.0, area.min.y + 20.0), Align2::LEFT_CENTER, "Pages", W::SemiBold, 12.0, t.subtle);
    parts::text(&p, pos2(area.max.x - 18.0, area.min.y + 20.0), Align2::RIGHT_CENTER, &n.to_string(), W::MonoMedium, 11.0, t.muted);
    let list = Rect::from_min_max(pos2(area.min.x, area.min.y + 38.0), area.max);
    // Thumbnails show every page at one width, so a turned page is as wide as the others.
    let slots: Vec<(Slot, f32)> = {
        let (s, _, _) = layout(app, 1.0, 0.0, 0.0);
        let mut y = 6.0;
        s.into_iter()
            .map(|mut s| {
                let k = (THUMB_W / s.size.x).min(140.0 / s.size.y);
                s.size *= k;
                s.top = y;
                y += s.size.y + 34.0;
                (s, k)
            })
            .collect()
    };
    let total = slots.last().map_or(0.0, |(s, _)| s.top + s.size.y + 34.0);
    let mut act: Option<(usize, bool, bool)> = None;
    let mut drag_start = None;
    let mut drop_at = None;
    let mut released = false;
    ui.scope_builder(UiBuilder::new().max_rect(list), |ui| {
        let mut sa = ScrollArea::vertical().id_salt("thumbs").auto_shrink([false, false]);
        if let Some(i) = scroll_to.and_then(|i| slots.get(i)) {
            sa = sa.vertical_scroll_offset((i.0.top - 60.0).max(0.0));
        }
        sa.show_viewport(ui, |ui, vp| {
            ui.set_min_size(vec2(list.width(), total));
            let origin = ui.min_rect().min;
            let pointer = ui.input(|x| x.pointer.hover_pos());
            for (i, (s, k)) in slots.iter().enumerate() {
                let cell = Rect::from_min_size(origin + vec2(10.0, s.top - 4.0), vec2(list.width() - 20.0, s.size.y + 30.0));
                if dragging && let Some(pp) = pointer {
                    if pp.y >= cell.min.y && pp.y < cell.center().y {
                        drop_at = Some(i);
                    } else if pp.y >= cell.center().y && pp.y < cell.max.y {
                        drop_at = Some(i + 1);
                    }
                }
                if s.top > vp.max.y + 200.0 || s.top + s.size.y < vp.min.y - 200.0 {
                    continue;
                }
                let on = selected.contains(&i);
                let fill = if i == current { Theme::tint(t.iris, 0.2) } else if on { Theme::tint(t.iris, 0.12) } else { Color32::TRANSPARENT };
                let resp = ui.interact(cell, Id::unique(("thumb", i)), Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
                let fill = if fill == Color32::TRANSPARENT && resp.hovered() { t.hl_low } else { fill };
                ui.painter().rect_filled(cell, CornerRadius::same(8), fill);
                let r = Rect::from_min_size(pos2(cell.center().x - s.size.x / 2.0, origin.y + s.top + 4.0), s.size);
                ui.painter().rect_filled(r, CornerRadius::same(2), Color32::WHITE);
                let rotate = normal_angle(s.pref.rotate);
                let tk = TexKey { key: s.src, page: s.pref.key.index, rotate };
                keep.insert(tk);
                let ppp = ui.ctx().pixels_per_point();
                if let Some(tex) = app.texture(s.src, tk.page, rotate, k * ppp, true) {
                    ui.painter().image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
                let label_c = if i == current { t.text } else { t.muted };
                parts::text(ui.painter(), pos2(cell.center().x, r.max.y + 13.0), Align2::CENTER_CENTER, &(i + 1).to_string(), W::MonoMedium, 11.0, label_c);
                if resp.drag_started() {
                    drag_start = Some(i);
                }
                if resp.drag_stopped() {
                    released = true;
                }
                if resp.clicked() {
                    let m = ui.input(|x| x.modifiers);
                    act = Some((i, m.command, m.shift));
                }
            }
            if let Some(at) = drop_at {
                let y = slots.get(at).map_or(total - 22.0, |(s, _)| s.top - 6.0);
                let a = origin + vec2(16.0, y);
                ui.painter().line_segment([a, a + vec2(list.width() - 32.0, 0.0)], Stroke::new(3.0, t.iris));
            }
        });
    });
    let Some(d) = &mut app.doc else { return };
    if let Some(i) = drag_start {
        d.drag = Some(Drag::Pages { from: i });
    }
    if released && let Some(Drag::Pages { from }) = d.drag.take() {
        let pages = if d.selected.contains(&from) { d.selected.clone() } else { vec![from] };
        if let Some(to) = drop_at
            && !d.locked
        {
            app.move_pages(pages, to);
        }
        return;
    }
    if let Some((i, ctrl, shift)) = act {
        if ctrl {
            if d.selected.is_empty() {
                d.selected.push(d.current);
            }
            if let Some(k) = d.selected.iter().position(|&x| x == i) {
                d.selected.remove(k);
            } else {
                d.selected.push(i);
            }
            d.selected.sort_unstable();
        } else if shift {
            let (a, b) = (d.current.min(i), d.current.max(i));
            d.selected = (a..=b).collect();
        } else {
            d.selected.clear();
        }
        if d.selected.len() == 1 {
            d.selected.clear();
        }
        d.current = i;
        d.scroll_to = Some(i);
    }
}

fn search_bar(ui: &mut Ui, t: &Theme, app: &mut App, pages: Rect) {
    app.run_search();
    let Some(d) = &mut app.doc else { return };
    let ctx = ui.ctx().clone();
    let id = Id::unique("search-field");
    let mut step = 0;
    let mut close = false;
    let count = d.search.hits.len();
    let status = if d.search.query.trim().is_empty() {
        String::new()
    } else if count == 0 {
        "No matches".into()
    } else {
        format!("{} of {count}", d.search.current + 1)
    };
    egui::Area::new(Id::unique("search")).order(egui::Order::Foreground).fixed_pos(pos2((pages.max.x - 420.0).max(pages.min.x + 12.0), pages.min.y + 12.0)).show(&ctx, |ui| {
        parts::float_frame(t).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 0.0);
                let (r, _) = ui.allocate_exact_size(vec2(18.0, 29.0), Sense::hover());
                parts::icon(ui.painter(), r.center(), Icon::Search, 14.0, t.muted);
                let out = ui.add(TextEdit::singleline(&mut d.search.query).id(id).frame(egui::Frame::NONE).font(font(W::Regular, 13.0)).text_color(t.text).hint_text("Search this PDF").desired_width(190.0));
                if out.lost_focus() && ui.input(|x| x.key_pressed(Key::Enter)) {
                    step = if ui.input(|x| x.modifiers.shift) { -1 } else { 1 };
                    out.request_focus();
                }
                if out.has_focus() && ui.input(|x| x.key_pressed(Key::Escape)) {
                    close = true;
                }
                let (r, _) = ui.allocate_exact_size(vec2(76.0, 29.0), Sense::hover());
                parts::text(ui.painter(), r.right_center() - vec2(6.0, 0.0), Align2::RIGHT_CENTER, &status, W::Medium, 12.0, t.muted);
                ui.add_enabled_ui(count > 0, |ui| {
                    if parts::icon_button(ui, t, Icon::Up, false).on_hover_text("Previous").clicked() {
                        step = -1;
                    }
                    if parts::icon_button(ui, t, Icon::Down, false).on_hover_text("Next").clicked() {
                        step = 1;
                    }
                });
                if parts::icon_button(ui, t, Icon::X, false).on_hover_text("Close").clicked() {
                    close = true;
                }
            });
        });
    });
    if d.search.focus {
        ctx.memory_mut(|m| m.request_focus(id));
        d.search.focus = false;
    }
    if close {
        d.search.open = false;
    }
    if step != 0 {
        app.search_step(step);
    }
}
