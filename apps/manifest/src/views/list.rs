use eframe::egui::{
    Align2, CornerRadius, CursorIcon, Id, Painter, Rect, ScrollArea, Sense, Ui, UiBuilder, pos2,
    text::{LayoutJob, TextFormat, TextWrapping},
    vec2,
};

use super::{field, kind_icon};
use crate::app::{App, SEARCH_ID};
use crate::hw::{Category, Device, Status};
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, font};

const ROW_H: f32 = 50.0;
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
        parts::text(&p, body.center(), Align2::CENTER_CENTER, "Reading devices", W::Medium, 13.0, t.muted);
        return;
    }
    let rows: Vec<Device> = app.visible().into_iter().cloned().collect();
    let filtering = !app.filter.trim().is_empty();
    let selected = app.selected.clone();
    let mut scroll_to = std::mem::take(&mut app.scroll_to_selected);
    let time = ui.input(|i| i.time);
    let mut pick = None;

    ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical().id_salt("devices").auto_shrink([false, false]).show(ui, |ui| {
            for cat in Category::ALL {
                let items: Vec<&Device> = rows.iter().filter(|d| d.category == cat).collect();
                if items.is_empty() {
                    continue;
                }
                section_head(ui, t, cat, items.len());
                for d in items {
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                    let on = selected.as_deref() == Some(d.key.as_str());
                    if on && scroll_to {
                        resp.scroll_to_me(None);
                        scroll_to = false;
                    }
                    let busy = app.busy_for(d);
                    paint_row(ui.painter(), t, r, d, on, resp.hovered(), app.is_new(&d.key), busy, time);
                    if resp.clicked() {
                        pick = Some(d.key.clone());
                    }
                }
                ui.add_space(6.0);
            }
            if rows.is_empty() && filtering {
                ui.add_space(24.0);
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
                let msg = format!("Nothing matches \u{201c}{}\u{201d}", app.filter.trim());
                parts::text(ui.painter(), r.center(), Align2::CENTER_CENTER, &msg, W::Medium, 13.0, t.muted);
            }
        });
    });
    if let Some(k) = pick {
        app.selected = Some(k);
    }
}

fn toolbar(ui: &mut Ui, t: &Theme, app: &mut App) {
    let w = ui.available_width();
    let (search, _) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
    let id = Id::unique(SEARCH_ID);
    let resp = field(ui, t, search, id, &mut app.filter, "Filter by name, driver, ID or node", Icon::Search);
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

fn section_head(ui: &mut Ui, t: &Theme, c: Category, count: usize) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEAD_H), Sense::hover());
    let p = ui.painter();
    let n = parts::text(p, pos2(r.min.x + 18.0, r.center().y + 2.0), Align2::LEFT_CENTER, c.title(), W::SemiBold, 12.0, t.subtle);
    parts::text(p, pos2(n.max.x + 8.0, r.center().y + 2.0), Align2::LEFT_CENTER, &count.to_string(), W::MonoMedium, 11.0, t.muted);
}

#[allow(clippy::too_many_arguments)]
fn paint_row(p: &Painter, t: &Theme, r: Rect, d: &Device, on: bool, hover: bool, new: bool, busy: Option<&str>, time: f64) {
    let fill = r.shrink2(vec2(6.0, 1.0));
    if on {
        p.rect_filled(fill, CornerRadius::same(7), Theme::tint(t.iris, 0.14));
        p.rect_filled(Rect::from_min_size(pos2(fill.min.x, r.center().y - 9.0), vec2(3.0, 18.0)), CornerRadius::same(2), t.iris);
    } else if hover {
        p.rect_filled(fill, CornerRadius::same(7), t.overlay);
    }
    let off = matches!(d.status, Status::Off(_));
    let icon_c = match d.status {
        Status::Ok => t.foam,
        Status::NoDriver { expected: true } => t.gold,
        _ => t.muted,
    };
    parts::icon(p, pos2(r.min.x + 30.0, r.center().y), kind_icon(d.kind), 18.0, icon_c);

    let mid = r.center().y;
    let rx = r.max.x - 20.0;
    // The right end draws first, so the text gets the room that is left.
    let left_edge = if let Some(label) = busy {
        let l = parts::text(p, pos2(rx, mid), Align2::RIGHT_CENTER, label, W::Medium, 11.0, t.iris);
        parts::spinner(p, pos2(l.min.x - 12.0, mid), 5.0, t.iris, time);
        l.min.x - 20.0
    } else {
        let mut x = rx;
        if !d.value.is_empty() {
            let v = parts::text(p, pos2(x, mid), Align2::RIGHT_CENTER, &d.value, W::Mono, 11.0, if off { t.muted } else { t.subtle });
            x = v.min.x - 10.0;
        }
        let tag = if new {
            Some(("New", t.iris))
        } else {
            match &d.status {
                Status::NoDriver { expected: true } => Some(("No driver", t.gold)),
                Status::Off(s) if s == "Not connected" => Some(("Not connected", t.muted)),
                Status::Off(_) => Some(("Off", t.muted)),
                _ => None,
            }
        };
        if let Some((label, c)) = tag {
            let w = parts::text_size(p, label, W::SemiBold, 11.0).x + 16.0;
            let tr = parts::tag(p, t, pos2(x - w, mid), label, c, false);
            x = tr.min.x - 10.0;
        }
        x
    };
    let x = r.min.x + 54.0;
    let max_w = (left_edge - x - 6.0).max(40.0);
    let title_c = if on {
        t.iris
    } else if off {
        t.subtle
    } else {
        t.text
    };
    let line = |s: String, w: W, size: f32, c| {
        let mut job = LayoutJob::single_section(s, TextFormat { font_id: font(w, size), color: c, ..Default::default() });
        job.wrap = TextWrapping::truncate_at_width(max_w);
        p.layout_job(job)
    };
    let g = line(d.title.clone(), W::SemiBold, 13.0, title_c);
    p.galley(pos2(x, mid - 9.0 - g.size().y / 2.0), g, title_c);
    let g = line(d.subtitle(), W::Medium, 11.0, t.muted);
    p.galley(pos2(x, mid + 9.0 - g.size().y / 2.0), g, t.muted);
}
