//! Side panel: what the focused folder holds, largest first, and the selected item with its actions.

use eframe::egui::{Align2, CornerRadius, CursorIcon, Rect, ScrollArea, Sense, Ui, UiBuilder, pos2, vec2};

use super::{card, elided, label};
use crate::app::{App, View};
use crate::format;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W};
use crate::tree::{Id as NodeId, Kind, ROOT};

const ROW_H: f32 = 32.0;
const HEAD_H: f32 = 46.0;
const FOOT_H: f32 = 182.0;

enum Action {
    Reveal,
    Copy,
    Trash,
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    let p = ui.painter().clone();
    card(&p, t, rect);
    let Some(v) = &mut app.view else { return };
    let inner = rect.shrink2(vec2(10.0, 0.0));
    let head = Rect::from_min_size(inner.min, vec2(inner.width(), HEAD_H));
    label(&p, pos2(head.min.x + 8.0, head.center().y), Align2::LEFT_CENTER, "Contents", W::SemiBold, 14.0, t.text);
    let n = v.tree.children(v.focus).len() as u64;
    label(&p, pos2(head.max.x - 8.0, head.center().y), Align2::RIGHT_CENTER, &format::count(n, "item", "items"), W::Medium, 12.0, t.muted);

    let list_r = Rect::from_min_max(pos2(inner.min.x, head.max.y), pos2(inner.max.x, rect.max.y - FOOT_H));
    rows(ui, t, v, list_r);
    let foot = Rect::from_min_max(pos2(rect.min.x, list_r.max.y), rect.max);
    p.hline(foot.x_range().shrink(16.0), foot.min.y, eframe::egui::Stroke::new(1.0, t.hl_low));
    let action = details(ui, t, v, foot.shrink2(vec2(18.0, 14.0)));
    match action {
        Some(Action::Reveal) => app.reveal(),
        Some(Action::Copy) => app.copy_path(ui.ctx()),
        Some(Action::Trash) => app.ask_trash(),
        None => {}
    }
}

/// Color of a child of the focused folder: the hue of its first-ring segment.
fn row_color(t: &Theme, v: &View, id: NodeId) -> eframe::egui::Color32 {
    match v.segs.iter().find(|s| s.ring == 0 && s.node == Some(id)) {
        Some(s) => super::seg_color(t, &v.tree, s),
        None if v.tree.get(id).kind == Kind::Mount => t.hl_med,
        None => t.hl_high,
    }
}

fn rows(ui: &mut Ui, t: &Theme, v: &mut View, r: Rect) {
    let kids = v.tree.children(v.focus).to_vec();
    let total = v.tree.get(v.focus).size.max(1);
    let mut child = ui.new_child(UiBuilder::new().max_rect(r));
    if kids.is_empty() {
        let p = child.painter();
        label(p, pos2(r.center().x, r.min.y + 40.0), Align2::CENTER_CENTER, "Empty folder", W::Medium, 13.0, t.muted);
        return;
    }
    let mut area = ScrollArea::vertical().id_salt(("rows", v.focus)).auto_shrink([false, false]);
    if std::mem::take(&mut v.scroll_to_selected)
        && let Some(i) = v.selected.and_then(|s| kids.iter().position(|&k| k == s))
    {
        let y = i as f32 * ROW_H;
        let view_h = r.height();
        let off = v.list_offset;
        if y < off || y + ROW_H > off + view_h {
            area = area.vertical_scroll_offset((y - view_h / 2.0).max(0.0));
        }
    }
    let out = area.show_rows(&mut child, ROW_H, kids.len(), |ui, range| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for &id in &kids[range] {
            row(ui, t, v, id, total);
        }
    });
    v.list_offset = out.state.clamped_offset().y;
}

fn row(ui: &mut Ui, t: &Theme, v: &mut View, id: NodeId, total: u64) {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, ROW_H), Sense::click());
    let node = v.tree.get(id);
    let is_dir = node.is_dir();
    let resp = if is_dir { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp };
    let p = ui.painter();
    let color = row_color(t, v, id);
    let share = node.size as f32 / total as f32;
    let on = v.selected == Some(id);
    let lit = resp.hovered() || v.hover_prev == Some(id);
    let bg = rect.shrink2(vec2(0.0, 1.0));
    if on {
        p.rect_filled(bg, CornerRadius::same(6), Theme::tint(t.iris, 0.16));
    } else if lit {
        p.rect_filled(bg, CornerRadius::same(6), t.hl_low);
    }
    let bar = Rect::from_min_size(pos2(bg.min.x, bg.max.y - 3.0), vec2(bg.width() * share, 2.0));
    p.rect_filled(bar, CornerRadius::same(1), color.gamma_multiply(0.7));

    let y = rect.center().y;
    p.circle_filled(pos2(rect.min.x + 12.0, y), 4.0, color);
    let ic = if is_dir || node.kind == Kind::Mount { Icon::Folder } else { Icon::File };
    parts::icon(p, pos2(rect.min.x + 30.0, y), ic, 14.0, if is_dir { t.subtle } else { t.muted });
    let size = format::size(node.size);
    let pct = format::percent(node.size, total);
    let name_c = if matches!(node.kind, Kind::Mount | Kind::Denied | Kind::Rest) { t.muted } else { t.text };
    let g = elided(p, v.tree.name(id), if is_dir { W::SemiBold } else { W::Medium }, 13.0, name_c, w - 46.0 - 140.0);
    p.galley(pos2(rect.min.x + 44.0, y - g.size().y / 2.0), g, name_c);
    label(p, pos2(rect.max.x - 52.0, y), Align2::RIGHT_CENTER, &size, W::MonoMedium, 12.0, t.text);
    label(p, pos2(rect.max.x - 8.0, y), Align2::RIGHT_CENTER, &pct, W::Medium, 11.0, t.muted);

    if resp.hovered() {
        v.hover = Some(id);
    }
    if resp.double_clicked() && is_dir {
        v.set_focus(id);
    } else if resp.clicked() {
        v.selected = Some(id);
    }
    if resp.secondary_clicked() {
        v.selected = Some(id);
    }
}

fn details(ui: &mut Ui, t: &Theme, v: &View, r: Rect) -> Option<Action> {
    let p = ui.painter().clone();
    let id = v.subject();
    let n = v.tree.get(id);
    let (kind, kc) = match n.kind {
        Kind::Dir if id == v.focus => ("Open folder", t.iris),
        Kind::Dir => ("Folder", t.iris),
        Kind::File => ("File", t.foam),
        Kind::Mount => ("Other filesystem", t.subtle),
        Kind::Denied => ("Cannot read", t.love),
        Kind::Rest => ("Saved scan", t.subtle),
    };
    let tag_w = parts::text_size(&p, kind, W::SemiBold, 11.0).x + 16.0;
    let name = if id == ROOT { format::tilde(&v.tree.root_path) } else { v.tree.name(id).to_string() };
    let g = elided(&p, &name, W::SemiBold, 15.0, t.text, r.width() - tag_w - 12.0);
    let gw = g.size().x;
    p.galley(pos2(r.min.x, r.min.y + 10.0 - g.size().y / 2.0), g, t.text);
    parts::tag(&p, t, pos2(r.min.x + gw + 10.0, r.min.y + 10.0), kind, kc, false);
    let path = format::tilde(&v.tree.path(id));
    let g = elided(&p, &path, W::Mono, 11.0, t.subtle, r.width());
    p.galley(pos2(r.min.x, r.min.y + 26.0), g, t.subtle);

    let parent = v.tree.get(n.parent);
    let facts = [
        ("Size", format::size(n.size)),
        ("Files", format::short_number(n.files.into())),
        ("Share of parent", if id == ROOT { "100 %".into() } else { format::percent(n.size, parent.size) }),
        ("Modified", if n.mtime == 0 { "unknown".into() } else { format::day(n.mtime.into()) }),
    ];
    let cw = r.width() / 2.0;
    for (i, (k, val)) in facts.iter().enumerate() {
        let x = r.min.x + (i % 2) as f32 * cw;
        let y = r.min.y + 56.0 + (i / 2) as f32 * 38.0;
        label(&p, pos2(x, y), Align2::LEFT_TOP, k, W::Medium, 11.0, t.muted);
        label(&p, pos2(x, y + 15.0), Align2::LEFT_TOP, val, W::MonoMedium, 13.0, t.text);
    }

    let btn_r = Rect::from_min_max(pos2(r.min.x, r.max.y - 30.0), r.max);
    let mut child = ui.new_child(UiBuilder::new().max_rect(btn_r).layout(eframe::egui::Layout::left_to_right(eframe::egui::Align::Center)));
    child.spacing_mut().item_spacing.x = 8.0;
    let mut action = None;
    if parts::button(&mut child, t, "Open", Btn::Secondary, Some(Icon::Folder), Some(&parts::key_hint("Ctrl O"))).on_hover_text("Show in the file manager").clicked() {
        action = Some(Action::Reveal);
    }
    let real = n.kind != Kind::Rest;
    if real && parts::button(&mut child, t, "Copy path", Btn::Ghost, Some(Icon::Copy), None).clicked() {
        action = Some(Action::Copy);
    }
    if id != ROOT && real && n.kind != Kind::Mount {
        child.with_layout(eframe::egui::Layout::right_to_left(eframe::egui::Align::Center), |ui| {
            if parts::button(ui, t, "Trash", Btn::Ghost, Some(Icon::Trash), Some("Del")).on_hover_text("Move to the trash").clicked() {
                action = Some(Action::Trash);
            }
        });
    }
    action
}
