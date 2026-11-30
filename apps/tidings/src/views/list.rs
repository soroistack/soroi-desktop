use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Id, Painter, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder,
    pos2,
    text::{LayoutJob, TextFormat, TextWrapping},
    vec2,
};

use super::field;
use crate::app::{App, SEARCH_ID};
use crate::format;
use crate::model::{Note, Rule, Urgency};
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, font};

const ROW_H: f32 = 58.0;
const HEAD_H: f32 = 34.0;
const CHIP_H: f32 = 26.0;
const CHIP_GAP: f32 = 6.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    toolbar(ui, t, app);
    ui.add_space(10.0);
    chips(ui, t, app);
    ui.add_space(10.0);
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(rect, CornerRadius::same(10), t.surface);
    let body = rect.shrink2(vec2(0.0, 6.0));
    let Some(snap) = &app.snap else {
        parts::text(&p, body.center(), Align2::CENTER_CENTER, "Reading notifications", W::Medium, 13.0, t.muted);
        return;
    };
    let rows: Vec<Note> = app.visible().into_iter().cloned().collect();
    if rows.is_empty() {
        let (head, sub) = empty_text(app, snap);
        let c = body.center();
        parts::icon(&p, c - vec2(0.0, 34.0), Icon::Bell, 28.0, t.muted);
        parts::text(&p, c, Align2::CENTER_CENTER, &head, W::SemiBold, 14.0, t.subtle);
        parts::text(&p, c + vec2(0.0, 22.0), Align2::CENTER_CENTER, &sub, W::Medium, 12.0, t.muted);
        return;
    }
    let selected = app.selected.clone();
    let mut scroll_to = std::mem::take(&mut app.scroll_to_selected);
    let now = format::now();
    let mut pick = None;

    ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical().id_salt("notes").auto_shrink([false, false]).show(ui, |ui| {
            let mut day = String::new();
            for n in &rows {
                let d = format::day_heading(n.at, now);
                if d != day {
                    if !day.is_empty() {
                        ui.add_space(6.0);
                    }
                    let count = rows.iter().filter(|m| format::day_heading(m.at, now) == d).count();
                    section_head(ui, t, &d, count);
                    day = d;
                }
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                let on = selected.as_deref() == Some(n.key.as_str());
                if on && scroll_to {
                    resp.scroll_to_me(None);
                    scroll_to = false;
                }
                paint_row(ui.painter(), t, r, n, on, resp.hovered(), now);
                if resp.clicked() {
                    pick = Some(n.key.clone());
                }
            }
            ui.add_space(6.0);
        });
    });
    if let Some(k) = pick {
        app.selected = Some(k);
    }
}

fn empty_text(app: &App, snap: &crate::model::Snapshot) -> (String, String) {
    if !app.filter.trim().is_empty() {
        return (
            format!("Nothing matches \u{201c}{}\u{201d}", app.filter.trim()),
            "Press Esc to clear the filter".into(),
        );
    }
    if let Some(a) = &app.app_filter {
        return (format!("No notifications from {a}"), "Press Esc to see every app".into());
    }
    if snap.server.name.is_empty() {
        return ("No notification daemon runs".into(), "Start dunst, then Tidings reads its history".into());
    }
    if !snap.server.is_dunst() {
        return (
            format!("{} shows the notifications", snap.server.name),
            "Tidings reads the history of dunst only".into(),
        );
    }
    if let Some(e) = &snap.error {
        return ("Cannot read the dunst history".into(), e.clone());
    }
    ("No notifications".into(), "New ones show here, and stay after dunst forgets them".into())
}

fn toolbar(ui: &mut Ui, t: &Theme, app: &mut App) {
    let w = ui.available_width();
    let (search, _) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
    let id = Id::unique(SEARCH_ID);
    let resp = field(ui, t, search, id, &mut app.filter, "Filter by app, title or text", Icon::Search);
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

/// One chip per app, with its count and a mark for Silent and Blocked apps. Two rows, then "+N more".
fn chips(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(snap) = &app.snap else { return };
    let apps = snap.apps();
    if apps.is_empty() {
        return;
    }
    let total = app.snap.as_ref().map_or(0, |s| s.notes.len());
    let open_id = Id::unique("tidings-chips-open");
    let open = ui.ctx().data(|d| d.get_temp::<bool>(open_id).unwrap_or(false));
    let p = ui.painter().clone();
    let w = ui.available_width();
    let chip_w = |label: &str, n: usize, mark: bool| {
        parts::text_size(&p, label, W::SemiBold, 12.0).x
            + parts::text_size(&p, &n.to_string(), W::MonoMedium, 11.0).x
            + 26.0
            + if mark { 18.0 } else { 0.0 }
    };

    // Lays the chips out in rows first, so the "+N more" chip knows how many stay hidden.
    let mut items: Vec<(Option<String>, String, usize, Rule)> = vec![(None, "All".into(), total, Rule::Show)];
    items.extend(apps.iter().map(|a| (Some(a.name.clone()), a.name.clone(), a.count, a.rule)));
    let more_w = 84.0;
    let max_rows = if open { usize::MAX } else { 2 };
    let mut placed: Vec<(Rect, usize)> = Vec::new();
    let (mut x, mut row) = (0.0, 0usize);
    for (i, (_, label, n, rule)) in items.iter().enumerate() {
        let cw = chip_w(label, *n, *rule != Rule::Show).min(w);
        if x > 0.0 && x + cw > w {
            row += 1;
            x = 0.0;
        }
        let last_row = row + 1 == max_rows;
        let rest = items.len() - i - 1;
        if row >= max_rows || (last_row && rest > 0 && x + cw + CHIP_GAP + more_w > w && !open) {
            break;
        }
        placed.push((Rect::from_min_size(pos2(x, row as f32 * (CHIP_H + CHIP_GAP)), vec2(cw, CHIP_H)), i));
        x += cw + CHIP_GAP;
    }
    let hidden = items.len() - placed.len();
    let toggle = if hidden > 0 {
        Some((format!("+{hidden} more"), pos2(x, row.min(max_rows - 1) as f32 * (CHIP_H + CHIP_GAP))))
    } else if open && items.len() > 1 {
        Some(("Fewer".into(), pos2(x, row as f32 * (CHIP_H + CHIP_GAP))))
    } else {
        None
    };
    let rows_used = placed.iter().map(|(r, _)| r.max.y).fold(CHIP_H, f32::max);
    let (area, _) = ui.allocate_exact_size(vec2(w, rows_used), Sense::hover());
    let mut pick: Option<Option<String>> = None;
    for (r, i) in placed {
        let (key, label, n, rule) = &items[i];
        let r = r.translate(area.min.to_vec2());
        let resp = ui
            .interact(r, Id::unique(("tidings-chip", label, key.is_none())), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let on = &app.app_filter == key;
        let resp = match rule {
            Rule::Silent => resp.on_hover_text(format!("{label} is silent: no popups")),
            Rule::Block => resp.on_hover_text(format!("{label} is blocked: dunst drops its notifications")),
            Rule::Show => resp,
        };
        paint_chip(&p, t, r, label, *n, *rule, on, resp.hovered());
        if resp.clicked() {
            pick = Some(if on { None } else { key.clone() });
        }
    }
    if let Some((label, at)) = toggle {
        let tw = parts::text_size(&p, &label, W::SemiBold, 12.0).x + 20.0;
        let r = Rect::from_min_size(area.min + at.to_vec2(), vec2(tw, CHIP_H));
        let resp = ui.interact(r, open_id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if resp.hovered() {
            p.rect_filled(r, CornerRadius::same(13), t.overlay);
        }
        parts::text(&p, r.center(), Align2::CENTER_CENTER, &label, W::SemiBold, 12.0, t.subtle);
        if resp.clicked() {
            ui.ctx().data_mut(|d| d.insert_temp(open_id, !open));
        }
    }
    if let Some(k) = pick {
        app.app_filter = k;
        app.scroll_to_selected = true;
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_chip(p: &Painter, t: &Theme, r: Rect, label: &str, n: usize, rule: Rule, on: bool, hover: bool) {
    let cr = CornerRadius::same(13);
    if on {
        p.rect_filled(r, cr, Theme::tint(t.iris, 0.18));
    } else {
        let fill = if hover { t.overlay } else { t.surface };
        p.rect(r, cr, fill, Stroke::new(1.0, t.hl_low.lerp_to_gamma(t.hl_med, 0.6)), StrokeKind::Inside);
    }
    let mut x = r.min.x + 12.0;
    let mark = match rule {
        Rule::Silent => Some(Icon::BellOff),
        Rule::Block => Some(Icon::Ban),
        Rule::Show => None,
    };
    if let Some(ic) = mark {
        parts::icon(p, pos2(x + 6.0, r.center().y), ic, 12.0, if rule == Rule::Block { t.love } else { t.muted });
        x += 18.0;
    }
    let tc = if on { t.iris } else { t.text };
    let l = parts::text(p, pos2(x, r.center().y), Align2::LEFT_CENTER, label, W::SemiBold, 12.0, tc);
    let nc: Color32 = if on { t.iris } else { t.muted };
    parts::text(
        p,
        pos2(l.max.x + 6.0, r.center().y + 0.5),
        Align2::LEFT_CENTER,
        &n.to_string(),
        W::MonoMedium,
        11.0,
        nc,
    );
}

fn section_head(ui: &mut Ui, t: &Theme, title: &str, count: usize) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEAD_H), Sense::hover());
    let p = ui.painter();
    let n = parts::text(
        p,
        pos2(r.min.x + 18.0, r.center().y + 2.0),
        Align2::LEFT_CENTER,
        title,
        W::SemiBold,
        12.0,
        t.subtle,
    );
    parts::text(
        p,
        pos2(n.max.x + 8.0, r.center().y + 2.0),
        Align2::LEFT_CENTER,
        &count.to_string(),
        W::MonoMedium,
        11.0,
        t.muted,
    );
}

fn paint_row(p: &Painter, t: &Theme, r: Rect, n: &Note, on: bool, hover: bool, now: i64) {
    let fill = r.shrink2(vec2(6.0, 1.0));
    if on {
        p.rect_filled(fill, CornerRadius::same(7), Theme::tint(t.iris, 0.14));
        p.rect_filled(
            Rect::from_min_size(pos2(fill.min.x, r.center().y - 10.0), vec2(3.0, 20.0)),
            CornerRadius::same(2),
            t.iris,
        );
    } else if hover {
        p.rect_filled(fill, CornerRadius::same(7), t.overlay);
    }
    let tile = Rect::from_center_size(pos2(r.min.x + 32.0, r.center().y), vec2(32.0, 32.0));
    parts::app_tile(p, t, tile, &n.app, false);

    let mid = r.center().y;
    let rx = r.max.x - 20.0;
    // The right end draws first, so the text gets the room that is left.
    let age = parts::text(
        p,
        pos2(rx, mid - 9.0),
        Align2::RIGHT_CENTER,
        &format::short_age(n.at, now),
        W::Mono,
        11.0,
        t.muted,
    );
    let mut right = age.min.x;
    if n.urgency == Urgency::Critical {
        let label = "Critical";
        let w = parts::text_size(p, label, W::SemiBold, 11.0).x + 16.0;
        let tr = parts::tag(p, t, pos2(rx - w, mid + 10.0), label, t.love, false);
        right = right.min(tr.min.x);
    }
    let x = tile.max.x + 14.0;
    let max_w = (right - x - 12.0).max(40.0);
    let line = |s: String, w: W, size: f32, c| {
        let mut job =
            LayoutJob::single_section(s, TextFormat { font_id: font(w, size), color: c, ..Default::default() });
        job.wrap = TextWrapping::truncate_at_width(max_w);
        p.layout_job(job)
    };
    let title_c = if on { t.iris } else { t.text };
    let head = if n.summary.is_empty() { n.app.clone() } else { n.summary.clone() };
    let g = line(head, W::SemiBold, 13.0, title_c);
    p.galley(pos2(x, mid - 9.0 - g.size().y / 2.0), g, title_c);
    let body = n.body.split_whitespace().collect::<Vec<_>>().join(" ");
    let second = if body.is_empty() { n.app.clone() } else { format!("{} \u{00b7} {body}", n.app) };
    let g = line(second, W::Medium, 11.5, t.muted);
    p.galley(pos2(x, mid + 10.0 - g.size().y / 2.0), g, t.muted);
}
