use eframe::egui::{Align, Align2, CornerRadius, Id, Key, Layout, Rect, ScrollArea, Sense, Ui, pos2, vec2};

use super::{field, title};
use crate::app::{App, Page, QUERY_ID};
use crate::fmt;
use crate::search::Hit;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, layout, motion};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let names: Vec<&str> = app.settings.engines().iter().map(|e| e.label()).collect();
    let n = names.len() + app.settings.sources.len();
    let sub = match n {
        0 => "No sources. Turn one on in Settings".to_string(),
        1 => names.first().map_or("1 source".into(), |s| s.to_string()),
        _ => format!("{n} sources"),
    };
    title(ui, t, "Search", &sub);
    ui.add_space(14.0);
    let id = Id::unique(QUERY_ID);
    if std::mem::take(&mut app.focus_query) {
        ui.memory_mut(|m| m.request_focus(id));
    }
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
    let mut q = std::mem::take(&mut app.search.query);
    let resp =
        field(ui, t, r, id, &mut q, "Search for a film, an album, a distro\u{2026}", Some(Icon::Search), t.surface);
    app.search.query = q;
    if resp.changed() {
        app.query_changed();
    }
    if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
        app.run_search(ui.ctx());
    }
    ui.add_space(10.0);
    status(ui, t, app);
    ui.add_space(6.0);
    if app.search.hits.is_empty() {
        if app.search.ran.is_empty() {
            hint(ui, t, app);
        }
        return;
    }
    let hits = app.search.hits.clone();
    ScrollArea::vertical().id_salt("hits").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        for (i, h) in hits.iter().enumerate() {
            row(ui, t, app, i, h);
        }
    });
}

fn status(ui: &mut Ui, t: &Theme, app: &App) {
    let s = &app.search;
    let mut lines: Vec<(String, eframe::egui::Color32)> = Vec::new();
    if !s.waiting.is_empty() {
        let names: Vec<&str> = s.waiting.iter().map(String::as_str).collect();
        lines.push((format!("Searching {}\u{2026}", names.join(", ")), t.subtle));
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
    } else if !s.ran.is_empty() {
        let n = s.hits.len();
        lines.push((format!("{n} result{} for \u{201c}{}\u{201d}", if n == 1 { "" } else { "s" }, s.ran), t.subtle));
    }
    for (src, e) in &s.errors {
        lines.push((format!("{src}: {e}"), t.love));
    }
    let p = ui.painter().clone();
    for (l, c) in lines {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
        let l = parts::fit(&p, &l, W::Medium, 12.0, r.width());
        parts::text(&p, r.left_center(), Align2::LEFT_CENTER, &l, W::Medium, 12.0, c);
    }
}

fn hint(ui: &mut Ui, t: &Theme, app: &mut App) {
    ui.add_space(30.0);
    let p = ui.painter().clone();
    let w = ui.available_width();
    let lines = [
        ("Results come in as you type, from every source that is on.", t.subtle),
        ("Turn sources on or off, or add Jackett or Prowlarr, in Settings.", t.muted),
        ("\u{2193} picks a result, Enter downloads it, P plays it. ? shows all shortcuts.", t.muted),
        ("A magnet link pasted here adds the torrent.", t.muted),
    ];
    for (l, c) in lines {
        let top = ui.available_rect_before_wrap().center_top();
        let bottom = layout::centered(&p, top + vec2(0.0, 11.0), l, W::Medium, 13.0, c, w);
        ui.allocate_exact_size(vec2(w, (bottom - top.y).max(22.0)), Sense::hover());
    }
    ui.add_space(12.0);
    let (r, _) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
    let br = Rect::from_center_size(r.center(), vec2(150.0, 34.0));
    let layout = Layout::left_to_right(Align::Center).with_main_align(Align::Center).with_main_justify(false);
    super::at(ui, br, "hint", layout, |ui| {
        if parts::button(ui, t, "Search sources", Btn::Secondary, Some(Icon::Gear), None).clicked() {
            app.page = Page::Settings;
        }
    });
}

fn row(ui: &mut Ui, t: &Theme, app: &mut App, i: usize, h: &Hit) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::click());
    let picked = app.search.pick.as_ref() == Some(&h.key());
    if picked && std::mem::take(&mut app.reveal) {
        ui.scroll_to_rect(rect, None);
    }
    if resp.clicked() {
        app.search.pick = Some(h.key());
    }
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered() || resp.contains_pointer() || picked);
    let sel = motion::toggle(ui.ctx(), resp.id.with("sel"), picked);
    let p = ui.painter().clone();
    let fill = t.base.lerp_to_gamma(t.surface, 0.55 + 0.45 * hover).lerp_to_gamma(t.overlay, sel);
    p.rect_filled(rect, CornerRadius::same(10), fill);
    let narrow = rect.width() < 560.0;
    let (btn_w, stats_w) = if narrow { (84.0, 100.0) } else { (196.0, 170.0) };
    let x0 = rect.min.x + 16.0;
    let tw = rect.max.x - btn_w - stats_w - x0;
    let title = parts::fit(&p, &h.title, W::SemiBold, 13.5, tw);
    parts::text(&p, pos2(x0, rect.min.y + 20.0), Align2::LEFT_CENTER, &title, W::SemiBold, 13.5, t.text);
    let meta = if h.note.is_empty() { h.source.clone() } else { format!("{} \u{b7} {}", h.source, h.note) };
    let meta = parts::fit(&p, &meta, W::Medium, 12.0, tw);
    parts::text(&p, pos2(x0, rect.min.y + 39.0), Align2::LEFT_CENTER, &meta, W::Medium, 12.0, t.muted);

    let sx = rect.max.x - 16.0 - btn_w * hover;
    let size = h.size.map(fmt::size).unwrap_or_default();
    parts::text(&p, pos2(sx, rect.min.y + 20.0), Align2::RIGHT_CENTER, &size, W::MonoMedium, 12.0, t.subtle);
    let (seeds, c) = match h.seeds {
        Some(s) if s >= 10 => (format!("{} seeds", fmt::count(s as u64)), t.foam),
        Some(0) => ("no seeds".into(), t.love),
        Some(s) => (format!("{s} seeds"), t.gold),
        None => (String::new(), t.muted),
    };
    parts::text(&p, pos2(sx, rect.min.y + 39.0), Align2::RIGHT_CENTER, &seeds, W::Medium, 11.5, c);

    if hover < 0.01 {
        if resp.double_clicked() {
            app.add(&h.link, false);
        }
        return;
    }
    let br = Rect::from_min_max(pos2(rect.max.x - btn_w, rect.min.y), pos2(rect.max.x - 12.0, rect.max.y));
    let layout = Layout::right_to_left(Align::Center);
    super::at(ui, br, ("hit", i), layout, |ui| {
        ui.set_opacity(hover);
        ui.spacing_mut().item_spacing.x = 6.0;
        let (get, play) = if narrow {
            (parts::icon_button(ui, t, Icon::Down, Some(t.iris)), parts::icon_button(ui, t, Icon::Play, None))
        } else {
            (
                parts::button(ui, t, "Download", Btn::Primary, Some(Icon::Down), None),
                parts::button(ui, t, "Play", Btn::Secondary, Some(Icon::Play), None),
            )
        };
        if get.on_hover_text(if narrow { "Download (Enter)" } else { "Enter" }).clicked() {
            app.add(&h.link, false);
        }
        if play.on_hover_text("Adds it and streams the video while it downloads (P)").clicked() {
            app.add(&h.link, true);
        }
    });
    if resp.double_clicked() {
        app.add(&h.link, false);
    }
}
