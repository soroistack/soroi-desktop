//! A finished scan: breadcrumbs, the sunburst and the side list.

use eframe::egui::{Align2, CursorIcon, Rect, ScrollArea, Sense, Ui, UiBuilder, pos2, vec2};

use super::{chart, elided, label, list, topbar};
use crate::app::App;
use crate::format;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W};
use crate::tree::ROOT;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(v) = &app.view else { return };
    let root = v.tree.root();
    let mut sub = vec![
        format::size(root.size),
        format::count(root.files.into(), "file", "files"),
        match v.saved_at {
            Some(at) => format!("saved {}", format::ago(crate::cache::now().saturating_sub(at))),
            None => format!("scanned in {}", format::duration(v.scanned_in)),
        },
    ];
    if v.tree.denied > 0 {
        sub.push(format::count(v.tree.denied, "folder unreadable", "folders unreadable"));
    }
    let name = format::tilde(&v.tree.root_path);
    topbar(ui, t, app, &name, &sub.join(" · "));
    ui.add_space(14.0);
    crumbs(ui, t, app);
    ui.add_space(10.0);

    let rect = ui.available_rect_before_wrap();
    let side_w = (rect.width() * 0.32).clamp(360.0, 460.0);
    let chart_w = rect.width() - side_w - GAP;
    if chart_w >= chart::MIN_SIZE.x && rect.height() >= chart::MIN_SIZE.y {
        ui.allocate_rect(rect, Sense::hover());
        let side_r = Rect::from_min_max(pos2(rect.max.x - side_w, rect.min.y), rect.max);
        let chart_r = Rect::from_min_max(rect.min, pos2(side_r.min.x - GAP, rect.max.y));
        chart::show(ui, t, app, chart_r);
        list::show(ui, t, app, side_r);
    } else {
        stacked(ui, t, app, rect);
    }
}

const GAP: f32 = 12.0;
/// Height of the contents panel when it sits below the chart.
const STACKED_LIST_H: f32 = 480.0;

/// Small windows: the chart keeps its minimum size, the contents go below it and the page scrolls.
fn stacked(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    let chart_h = (rect.height() * 0.62).max(chart::MIN_SIZE.y);
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
    ScrollArea::vertical().id_salt("stacked").auto_shrink([false, false]).show(&mut child, |ui| {
        let w = ui.available_width();
        let (chart_r, _) = ui.allocate_exact_size(vec2(w, chart_h), Sense::hover());
        chart::show(ui, t, app, chart_r);
        ui.add_space(GAP);
        let (list_r, _) = ui.allocate_exact_size(vec2(w, STACKED_LIST_H), Sense::hover());
        list::show(ui, t, app, list_r);
    });
    ui.allocate_rect(rect, Sense::hover());
}

/// Up button, then the folder chain. Each part opens its folder.
fn crumbs(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(v) = &mut app.view else { return };
    let w = ui.available_width();
    let (row, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
    let p = ui.painter().clone();
    let up = Rect::from_min_size(row.min, vec2(29.0, 29.0));
    let mut child = ui.new_child(eframe::egui::UiBuilder::new().max_rect(up));
    let resp = parts::icon_button(&mut child, t, Icon::Back, false).on_hover_text("Up (Backspace)");
    if resp.clicked() {
        v.up();
    }

    let chain = v.tree.chain(v.focus);
    let names: Vec<String> = chain
        .iter()
        .map(|&id| if id == ROOT { format::tilde(&v.tree.root_path) } else { v.tree.name(id).to_string() })
        .collect();
    let sep = "/";
    let sep_w = parts::text_size(&p, sep, W::Medium, 13.0).x + 12.0;
    let mut widths: Vec<f32> = names.iter().map(|n| parts::text_size(&p, n, W::SemiBold, 13.0).x + 4.0).collect();
    let right = focus_summary(&p, t, v, row);
    let room = right - (up.max.x + 12.0) - 20.0;
    let last = names.len() - 1;
    if last == 0 {
        widths[0] = widths[0].min(room);
    } else {
        widths[0] = widths[0].min(room * 0.5);
        widths[last] = widths[last].min((room - widths[0] - 2.0 * sep_w - 14.0).max(40.0));
    }
    // Keep the root and as many of the last parts as fit. Hidden parts turn into one "…".
    let mut keep_from = 1;
    while keep_from < names.len() {
        let total: f32 = widths[0] + widths[keep_from..].iter().sum::<f32>() + sep_w * (names.len() - keep_from + 1) as f32;
        if total <= room {
            break;
        }
        keep_from += 1;
    }
    let mut x = up.max.x + 12.0;
    let y = row.center().y;
    let mut shown: Vec<usize> = vec![0];
    if keep_from > 1 {
        shown.push(usize::MAX);
    }
    shown.extend(keep_from.max(1)..names.len());
    for (n, &i) in shown.iter().enumerate() {
        if n > 0 {
            let r = label(&p, pos2(x + 6.0, y), Align2::LEFT_CENTER, sep, W::Medium, 13.0, t.muted);
            x = r.max.x + 6.0;
        }
        if i == usize::MAX {
            let r = label(&p, pos2(x, y), Align2::LEFT_CENTER, "…", W::Medium, 13.0, t.muted);
            x = r.max.x;
            continue;
        }
        let last = i == last;
        let r = Rect::from_min_size(pos2(x, row.min.y), vec2(widths[i], row.height()));
        let resp = ui.interact(r, ui.scope_id().with(("crumb", chain[i])), Sense::click());
        let c = if last {
            t.text
        } else if resp.hovered() {
            t.iris
        } else {
            t.subtle
        };
        let w = if last { W::SemiBold } else { W::Medium };
        let g = elided(&p, &names[i], w, 13.0, c, widths[i]);
        p.galley(Align2::LEFT_CENTER.anchor_size(pos2(x, y), g.size()).min, g, c);
        if !last && resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            v.set_focus(chain[i]);
        }
        x += widths[i];
    }
}

/// Size of the focused folder and its share of the scan, at the right end of the row. Returns its left x.
fn focus_summary(p: &eframe::egui::Painter, t: &Theme, v: &crate::app::View, row: Rect) -> f32 {
    let f = v.tree.get(v.focus);
    let root = v.tree.root().size;
    let y = row.center().y;
    if row.width() < 640.0 {
        return label(p, pos2(row.max.x, y), Align2::RIGHT_CENTER, &format::size(f.size), W::MonoMedium, 13.0, t.text).min.x;
    }
    let share = format!("{} of the scan", format::percent(f.size, root));
    let a = label(p, pos2(row.max.x, y), Align2::RIGHT_CENTER, &share, W::Medium, 12.0, t.muted);
    let b = label(p, pos2(a.min.x - 10.0, y), Align2::RIGHT_CENTER, &format::count(f.files.into(), "file", "files"), W::Medium, 12.0, t.muted);
    let c = label(p, pos2(b.min.x - 10.0, y), Align2::RIGHT_CENTER, &format::size(f.size), W::MonoMedium, 13.0, t.text);
    c.min.x
}
