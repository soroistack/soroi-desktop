pub mod browse;
pub mod card;
pub mod joblog;
pub mod password;
pub mod packages;
pub mod side;
pub mod steps;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, Frame, Id, Label, Margin, Rect, RichText, Sense, Stroke,
    StrokeKind, TextEdit, Ui, pos2,
    text::{LayoutJob, TextFormat},
    vec2,
};

use crate::check::{Level, Note, Pkg};
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, font, layout};
use crate::version::{self, Change};

/// The table and the side panel. In a narrow window the panel goes under the table. When both would get too short,
/// only one shows: the panel while a package is selected, else the table.
pub fn table_and_side(rect: Rect, selected: bool) -> (Option<Rect>, Option<Rect>) {
    let side_w = (rect.width() * 0.3).clamp(320.0, 420.0);
    let (table, side) = layout::split(rect, (rect.width() - side_w - 12.0).max(560.0), 12.0, 300.0);
    if side.min.x > rect.min.x || rect.height() >= 440.0 {
        return (Some(table), Some(side));
    }
    if selected { (None, Some(rect)) } else { (Some(rect), None) }
}

pub fn level_color(t: &Theme, l: Level) -> Color32 {
    match l {
        Level::Attention => t.love,
        Level::Caution => t.gold,
        Level::Routine => t.foam,
    }
}

pub fn level_label(l: Level) -> &'static str {
    match l {
        Level::Attention => "Needs attention",
        Level::Caution => "Check after",
        Level::Routine => "Routine",
    }
}

/// Tag color for a note: routine notes stay quiet so the others stand out.
pub fn tag_color(t: &Theme, l: Level) -> Color32 {
    match l {
        Level::Routine => t.subtle,
        l => level_color(t, l),
    }
}

pub fn change_color(t: &Theme, c: Change) -> Color32 {
    match c {
        Change::Major | Change::Epoch => t.gold,
        Change::New => t.foam,
        Change::Minor => t.text,
        Change::Patch => t.subtle,
        Change::Rebuild => t.muted,
    }
}

pub fn repo_color(t: &Theme, repo: &str) -> Color32 {
    match repo {
        "core" => t.iris,
        "extra" => t.foam,
        "multilib" => t.gold,
        "aur" => t.rose,
        "local" => t.subtle,
        r if crate::pm::apt() && r.ends_with("-security") => t.gold,
        r if crate::pm::apt() && r.ends_with("-updates") => t.foam,
        r if crate::pm::apt() && r.ends_with("-backports") => t.rose,
        "cask" if crate::pm::brew() => t.foam,
        _ if !crate::pm::aur() => t.iris,
        _ => t.subtle,
    }
}

/// Width of the repo column. apt suites like `backports` are longer than Arch repos.
pub fn repo_width() -> f32 {
    if crate::pm::aur() { 64.0 } else { 84.0 }
}

fn fmt(w: W, size: f32, c: Color32) -> TextFormat {
    TextFormat { font_id: font(w, size), color: c, valign: Align::Center, ..Default::default() }
}

/// `3.6.5-1 → 4.1.0-1`, with the changed part of the new version in the change color.
pub fn version_job(t: &Theme, p: &Pkg, size: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let Some(old) = &p.old else {
        job.append(&p.new, 0.0, fmt(W::MonoMedium, size, t.foam));
        return job;
    };
    job.append(old, 0.0, fmt(W::Mono, size, t.muted));
    job.append("→", 6.0, fmt(W::Mono, size, t.muted));
    let cut = version::diff_start(old, &p.new);
    job.append(&p.new[..cut], 6.0, fmt(W::Mono, size, t.subtle));
    job.append(&p.new[cut..], 0.0, fmt(W::MonoMedium, size, t.readable(change_color(t, p.kind), t.surface)));
    job
}

/// A command in mono on a sunken strip.
pub fn code_line(ui: &mut Ui, t: &Theme, cmd: &str) {
    Frame::NONE.fill(t.base).stroke(Stroke::new(1.0, t.hl_med)).corner_radius(6).inner_margin(Margin::symmetric(10, 7)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(cmd).font(font(W::MonoMedium, 13.0)).color(t.text));
    });
}

/// A tinted box with a heading and the first `max` notes as bullets.
pub fn note_box(ui: &mut Ui, t: &Theme, level: Level, head: &str, notes: &[Note], max: usize) {
    let c = level_color(t, level);
    Frame::NONE.fill(Theme::tint(c, 0.10)).corner_radius(8).inner_margin(Margin::same(12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 5.0;
        ui.label(RichText::new(head).font(font(W::SemiBold, 13.0)).color(t.readable(c, t.surface)));
        for n in notes.iter().take(max) {
            ui.add(Label::new(RichText::new(format!("•  {}", n.text)).font(font(W::Regular, 12.5)).color(t.text)).wrap());
        }
        if notes.len() > max {
            ui.label(RichText::new(format!("and {} more", notes.len() - max)).font(font(W::Medium, 12.0)).color(t.muted));
        }
    });
}

/// One note as a card: tag, text, the items it names and a link. Returns the link when clicked.
pub fn note_card(ui: &mut Ui, t: &Theme, n: &Note) -> Option<String> {
    let c = level_color(t, n.level);
    let mut open = None;
    let resp = Frame::NONE
        .fill(if n.level == Level::Routine { t.hl_low.lerp_to_gamma(t.overlay, 0.4) } else { Theme::tint(c, 0.09) })
        .corner_radius(8)
        .inner_margin(Margin { left: 14, right: 12, top: 10, bottom: 10 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 5.0;
            ui.horizontal(|ui| {
                let p = ui.painter().clone();
                let label = n.tag.as_str();
                let w = parts::text_size(&p, label, W::SemiBold, 11.0).x + 16.0;
                let (r, _) = ui.allocate_exact_size(vec2(w, 20.0), Sense::hover());
                parts::tag(&p, t, r.left_center(), label, tag_color(t, n.level), false);
            });
            ui.add(Label::new(RichText::new(&n.text).font(font(W::Regular, 12.5)).color(t.text)).wrap());
            if !n.items.is_empty() {
                let shown: Vec<&str> = n.items.iter().take(6).map(String::as_str).collect();
                let mut s = shown.join("  ");
                if n.items.len() > 6 {
                    s.push_str(&format!("  +{}", n.items.len() - 6));
                }
                ui.add(Label::new(RichText::new(s).font(font(W::Mono, 11.0)).color(t.subtle)).wrap());
            }
            if let Some(url) = &n.link
                && link(ui, t, "Read the post").clicked()
            {
                open = Some(url.clone());
            }
        });
    if n.level != Level::Routine {
        let r = resp.response.rect;
        let bar = egui::Rect::from_min_size(pos2(r.min.x, r.min.y + 8.0), vec2(3.0, r.height() - 16.0));
        ui.painter().rect_filled(bar, CornerRadius::same(2), c);
    }
    open
}

/// A small text link with an arrow icon.
pub fn link(ui: &mut Ui, t: &Theme, label: &str) -> egui::Response {
    let p = ui.painter().clone();
    let ts = parts::text_size(&p, label, W::SemiBold, 12.0);
    let (r, resp) = ui.allocate_exact_size(vec2(ts.x + 18.0, ts.y + 4.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let c = if resp.hovered() { t.text } else { t.iris };
    let tr = parts::text(&p, r.left_center(), Align2::LEFT_CENTER, label, W::SemiBold, 12.0, c);
    parts::icon(&p, pos2(tr.max.x + 9.0, r.center().y), Icon::Link, 11.0, c);
    resp
}

/// A search box with an icon, a clear button and a `/` hint. Returns true when the text changed.
/// `focus` asks for the keyboard focus once. `busy` turns the icon into a spinner.
#[allow(clippy::too_many_arguments)]
pub fn search_field(ui: &mut Ui, t: &Theme, rect: Rect, id: Id, text: &mut String, hint: &str, focus: &mut bool, busy: bool) -> bool {
    if rect == Rect::NOTHING {
        return false;
    }
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    let p = ui.painter().clone();
    let stroke = if focused { Stroke::new(1.5, t.iris) } else { Stroke::new(1.0, t.hl_med) };
    p.rect(rect, CornerRadius::same(8), t.surface, stroke, StrokeKind::Inside);
    let icon_at = pos2(rect.min.x + 18.0, rect.center().y);
    if busy {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
        packages::spinner(&p, ui.input(|i| i.time), icon_at, 6.0, t.iris);
    } else {
        parts::icon(&p, icon_at, Icon::Search, 14.0, if focused { t.iris } else { t.muted });
    }
    let right_slot = 34.0;
    let inner = Rect::from_min_max(pos2(rect.min.x + 34.0, rect.min.y + 1.0), pos2(rect.max.x - right_slot, rect.max.y - 1.0));
    let edit = TextEdit::singleline(text)
        .id(id)
        .frame(Frame::NONE)
        .hint_text(RichText::new(hint).font(font(W::Medium, 13.0)).color(t.muted))
        .font(font(W::Medium, 13.0))
        .text_color(t.text)
        .align(Align2::LEFT_CENTER)
        .desired_width(inner.width());
    let resp = ui.put(inner, edit);
    let mut changed = resp.changed();
    if std::mem::take(focus) {
        resp.request_focus();
    }
    let slot = Rect::from_center_size(pos2(rect.max.x - right_slot / 2.0 - 2.0, rect.center().y), vec2(22.0, 22.0));
    if !text.is_empty() {
        let clear = ui.interact(slot, id.with("clear"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if clear.hovered() {
            p.rect_filled(slot, CornerRadius::same(5), t.overlay);
        }
        parts::icon(&p, slot.center(), Icon::X, 11.0, if clear.hovered() { t.text } else { t.subtle });
        if clear.clicked() {
            text.clear();
            changed = true;
        }
    } else if !focused {
        let ks = parts::kbd_size(&p, "/");
        parts::kbd(&p, t, pos2(slot.center().x - ks.x / 2.0, slot.center().y), "/");
    }
    changed
}
