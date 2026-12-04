use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Id, Painter, Pos2, Rect, ScrollArea, Sense, Ui, UiBuilder, pos2,
    text::{LayoutJob, TextFormat, TextWrapping},
    vec2,
};

use super::field;
use crate::app::{App, SEARCH_ID};
use crate::format;
use crate::model::{Host, Reach};
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, font};

const ROW_H: f32 = 58.0;
const HEAD_H: f32 = 34.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    toolbar(ui, t, app);
    ui.add_space(10.0);
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(rect, CornerRadius::same(10), t.surface);
    let body = rect.shrink2(vec2(0.0, 6.0));
    if app.snap.is_none() {
        parts::text(&p, body.center(), Align2::CENTER_CENTER, "Reading ~/.ssh/config", W::Medium, 13.0, t.muted);
        return;
    }
    let rows: Vec<Host> = app.visible().into_iter().cloned().collect();
    if rows.is_empty() {
        empty(&p, t, body, app);
        return;
    }
    let selected = app.selected.clone();
    let mut scroll_to = std::mem::take(&mut app.scroll_to_selected);
    let now = format::now();
    let checking = app.settings.check;
    let (mut pick, mut open) = (None, false);

    ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical().id_salt("hosts").auto_shrink([false, false]).show(ui, |ui| {
            let mut group = "";
            for h in &rows {
                let pinned = app.pinned(&h.key);
                let g = if pinned { "Pinned" } else { h.source.label() };
                if g != group {
                    if !group.is_empty() {
                        ui.add_space(6.0);
                    }
                    section_head(ui, t, g);
                    group = g;
                }
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                let on = selected.as_deref() == Some(h.key.as_str());
                if on && scroll_to {
                    resp.scroll_to_me(None);
                    scroll_to = false;
                }
                if ui.is_rect_visible(r) {
                    let used = app.history.get(&h.key).map(|at| format::ago(*at, now));
                    paint_row(ui, t, r, h, Look { on, hover: resp.hovered(), pinned, checking }, used);
                }
                if resp.clicked() {
                    pick = Some(h.key.clone());
                }
                open |= resp.double_clicked();
            }
            ui.add_space(6.0);
        });
    });
    if let Some(k) = pick {
        app.selected = Some(k);
    }
    if open {
        app.connect_selected(ui.ctx());
    }
}

struct Look {
    on: bool,
    hover: bool,
    pinned: bool,
    checking: bool,
}

fn empty(p: &Painter, t: &Theme, body: Rect, app: &App) {
    let (head, sub) = if !app.filter.trim().is_empty() {
        (format!("Nothing matches \u{201c}{}\u{201d}", app.filter.trim()), "Press Esc to clear the filter".to_string())
    } else {
        ("No SSH hosts yet".into(), "Add one with N, or write Host blocks in ~/.ssh/config".to_string())
    };
    let c = body.center();
    parts::icon(p, c - vec2(0.0, 34.0), Icon::Server, 28.0, t.muted);
    parts::text(p, c, Align2::CENTER_CENTER, &head, W::SemiBold, 14.0, t.subtle);
    parts::text(p, c + vec2(0.0, 22.0), Align2::CENTER_CENTER, &sub, W::Medium, 12.0, t.muted);
}

fn toolbar(ui: &mut Ui, t: &Theme, app: &mut App) {
    let w = ui.available_width();
    let (search, _) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
    let id = Id::unique(SEARCH_ID);
    let resp = field(ui, t, search, id, &mut app.filter, "Filter by name, address or note", Icon::Search);
    if app.focus_search {
        resp.request_focus();
        app.focus_search = false;
    }
    let p = ui.painter().clone();
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    let slot = Rect::from_center_size(pos2(search.max.x - 19.0, search.center().y), vec2(22.0, 22.0));
    if !app.filter.is_empty() {
        let clear = ui.interact(slot, id.with("clear"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if clear.hovered() {
            p.rect_filled(slot, CornerRadius::same(5), t.overlay);
        }
        parts::icon(&p, slot.center(), Icon::X, 11.0, if clear.hovered() { t.text } else { t.subtle });
        if clear.clicked() {
            app.filter.clear();
        }
    } else if !focused {
        let ks = parts::kbd_size(&p, "/");
        parts::kbd(&p, t, pos2(slot.center().x - ks.x / 2.0, slot.center().y), "/");
    }
}

fn section_head(ui: &mut Ui, t: &Theme, title: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEAD_H), Sense::hover());
    let p = ui.painter();
    parts::text(p, pos2(r.min.x + 18.0, r.center().y + 2.0), Align2::LEFT_CENTER, title, W::SemiBold, 12.0, t.subtle);
}

/// The color and short word for whether a host answers.
pub fn state(t: &Theme, h: &Host, checking: bool) -> (Color32, String) {
    match &h.probe {
        Some(p) => match &p.reach {
            Reach::Up => (t.foam, format!("{} ms", p.ms)),
            Reach::NotSsh => (t.gold, "Not SSH".into()),
            Reach::Down(why) => (t.love, why.clone()),
        },
        None if !h.jump.is_empty() => (t.iris, format!("Via {}", h.jump.split(',').next().unwrap_or_default())),
        None if h.proxy_command => (t.iris, "Proxy".into()),
        None if checking => (t.muted, "Checking".into()),
        None => (t.muted, String::new()),
    }
}

pub fn tile(p: &Painter, t: &Theme, rect: Rect, h: &Host) {
    parts::app_tile(p, t, rect, &h.alias, h.online == Some(false));
}

fn paint_row(ui: &Ui, t: &Theme, r: Rect, h: &Host, look: Look, used: Option<String>) {
    let p = ui.painter();
    let fill = r.shrink2(vec2(6.0, 1.0));
    if look.on {
        p.rect_filled(fill, CornerRadius::same(7), Theme::tint(t.iris, 0.14));
        let bar = Rect::from_min_size(pos2(fill.min.x, r.center().y - 10.0), vec2(3.0, 20.0));
        p.rect_filled(bar, CornerRadius::same(2), t.iris);
    } else if look.hover {
        p.rect_filled(fill, CornerRadius::same(7), t.overlay);
    }
    let rect = Rect::from_center_size(pos2(r.min.x + 32.0, r.center().y), vec2(32.0, 32.0));
    tile(p, t, rect, h);
    let (c, word) = state(t, h, look.checking);
    if !word.is_empty() {
        let at = rect.right_bottom() - vec2(3.0, 3.0);
        p.circle_filled(at, 6.5, t.surface);
        p.circle_filled(at, 4.0, c);
    }

    let mid = r.center().y;
    let rx = r.max.x - 20.0;
    // The right end draws first, so the text gets the room that is left.
    let wc = if c == t.muted { t.muted } else { t.readable(c, t.surface) };
    let wr = parts::text(p, pos2(rx, mid - 9.0), Align2::RIGHT_CENTER, &word, W::MonoMedium, 12.0, wc);
    let ur = parts::text(
        p,
        pos2(rx, mid + 10.0),
        Align2::RIGHT_CENTER,
        used.as_deref().unwrap_or(""),
        W::Medium,
        11.0,
        t.muted,
    );

    let x = rect.max.x + 14.0;
    let room1 = wr.min.x - x - 14.0;
    let mut nx = x;
    let name_c = if look.on { t.iris } else { t.text };
    let g = galley(p, &h.alias, W::SemiBold, 13.0, name_c, room1 - if look.pinned { 20.0 } else { 0.0 });
    let gw = g.size().x;
    p.galley(pos2(nx, mid - 9.0 - g.size().y / 2.0), g, name_c);
    nx += gw;
    if look.pinned {
        pin(p, pos2(nx + 10.0, mid - 9.0), t.gold);
    }
    let second = if h.note.is_empty() { h.address() } else { format!("{} \u{00b7} {}", h.note, h.address()) };
    let g = galley(p, &second, W::Medium, 11.5, t.muted, ur.min.x - x - 14.0);
    p.galley(pos2(x, mid + 10.0 - g.size().y / 2.0), g, t.muted);
}

fn pin(p: &Painter, at: Pos2, c: Color32) {
    parts::icon(p, at, Icon::Pin, 11.0, c);
}

fn galley(p: &Painter, s: &str, w: W, size: f32, c: Color32, room: f32) -> std::sync::Arc<eframe::egui::Galley> {
    let mut job =
        LayoutJob::single_section(s.to_string(), TextFormat { font_id: font(w, size), color: c, ..Default::default() });
    job.wrap = TextWrapping::truncate_at_width(room.max(30.0));
    p.layout_job(job)
}
