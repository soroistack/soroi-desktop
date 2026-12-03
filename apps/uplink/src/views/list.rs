use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Id, Painter, Rect, ScrollArea, Sense, Ui, UiBuilder, pos2,
    text::{LayoutJob, TextFormat, TextWrapping},
    vec2,
};

use super::field;
use crate::actions::Action;
use crate::app::{App, Modal, SEARCH_ID};
use crate::format;
use crate::model::{Entry, Kind, Section, Security, State};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font};

const ROW_H: f32 = 50.0;
const HEAD_H: f32 = 34.0;
const STATUS_GAP: f32 = 12.0;

enum Act {
    Select(Entry),
    Toggle(Entry),
    Forget(Entry),
    WifiOn,
    Join,
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    toolbar(ui, t, app);
    ui.add_space(10.0);
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(rect, CornerRadius::same(10), t.surface);
    let body = rect.shrink2(vec2(0.0, 6.0));

    let Some(snap) = &app.snap else {
        parts::text(&p, body.center(), Align2::CENTER_CENTER, "Reading networks", W::Medium, 13.0, t.muted);
        return;
    };
    if let Some(e) = &snap.error {
        let c = body.center();
        parts::text(&p, c - vec2(0.0, 12.0), Align2::CENTER_CENTER, if cfg!(target_os = "macos") { "Cannot read the network settings" } else { "Cannot reach NetworkManager" }, W::SemiBold, 14.0, t.text);
        parts::text(&p, c + vec2(0.0, 12.0), Align2::CENTER_CENTER, e, W::Medium, 12.0, t.muted);
        return;
    }
    let wifi_on = snap.general.wifi;
    let has_wifi = snap.wifi_device().is_some();
    let scanning = snap.scanning;
    let now = format::now_unix();
    let rows: Vec<Entry> = app.visible().into_iter().cloned().collect();
    let filtering = !app.filter.trim().is_empty();
    let selected = app.selected.clone();
    let mut scroll_to = std::mem::take(&mut app.scroll_to_selected);
    let time = ui.input(|i| i.time);
    let mut acts = Vec::new();

    ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical().id_salt("networks").auto_shrink([false, false]).show(ui, |ui| {
            for section in [Section::Wifi, Section::Wired, Section::Vpn, Section::Saved] {
                let items: Vec<&Entry> = rows.iter().filter(|e| e.section == section).collect();
                let wifi_note = section == Section::Wifi && has_wifi && !filtering;
                if items.is_empty() && !wifi_note {
                    continue;
                }
                section_head(ui, t, section, items.len(), section == Section::Wifi && scanning);
                if section == Section::Wifi && !wifi_on && !filtering {
                    if note_row(ui, t, "Wi-Fi is off", Some("Turn on")) {
                        acts.push(Act::WifiOn);
                    }
                    continue;
                }
                if items.is_empty() && wifi_note {
                    let msg = if scanning { "Looking for networks" } else { "No networks in range" };
                    note_row(ui, t, msg, None);
                }
                for e in items {
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                    let on = selected.as_ref() == Some(&e.key);
                    if on && scroll_to {
                        resp.scroll_to_me(None);
                        scroll_to = false;
                    }
                    paint_row(ui.painter(), t, r, e, on, resp.hovered(), app.is_busy(e), now, time);
                    if resp.clicked() {
                        acts.push(Act::Select(e.clone()));
                    }
                    if resp.double_clicked() {
                        acts.push(Act::Toggle(e.clone()));
                    }
                    resp.context_menu(|ui| row_menu(ui, t, e, &mut acts));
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

    for a in acts {
        match a {
            Act::Select(e) => {
                if app.selected.as_ref() != Some(&e.key) {
                    app.secret = None;
                    app.dns_edit = None;
                }
                app.selected = Some(e.key);
            }
            Act::Toggle(e) => {
                app.selected = Some(e.key.clone());
                app.toggle(ui.ctx(), &e);
            }
            Act::Forget(e) => app.ask_forget(&e),
            Act::WifiOn => app.act(ui.ctx(), Action::WifiRadio(true)),
            Act::Join => app.modal = Some(Modal::JoinHidden { ssid: String::new(), password: String::new(), show: false, open: false }),
        }
    }
}

fn toolbar(ui: &mut Ui, t: &Theme, app: &mut App) {
    let w = ui.available_width();
    let (row, _) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
    let join_w = 132.0;
    let search = Rect::from_min_max(row.min, pos2(row.max.x - join_w - 10.0, row.max.y));
    let id = Id::unique(SEARCH_ID);
    let resp = field(ui, t, search, id, &mut app.filter, "Filter networks", Some(Icon::Search), false);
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
    let join = Rect::from_min_max(pos2(row.max.x - join_w, row.min.y), row.max);
    let clicked = ui
        .scope_builder(UiBuilder::new().max_rect(join), |ui| {
            ui.with_layout(eframe::egui::Layout::right_to_left(eframe::egui::Align::Center), |ui| {
                parts::button(ui, t, "Hidden network", Btn::Ghost, Some(Icon::Plus), None)
                    .on_hover_text("Join a network that does not show its name")
                    .clicked()
            })
            .inner
        })
        .inner;
    if clicked {
        app.modal = Some(Modal::JoinHidden { ssid: String::new(), password: String::new(), show: false, open: false });
    }
}

fn section_head(ui: &mut Ui, t: &Theme, s: Section, count: usize, scanning: bool) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEAD_H), Sense::hover());
    let p = ui.painter();
    let x = r.min.x + 18.0;
    let n = parts::text(p, pos2(x, r.center().y + 2.0), Align2::LEFT_CENTER, s.title(), W::SemiBold, 12.0, t.subtle);
    if count > 0 {
        parts::text(p, pos2(n.max.x + 8.0, r.center().y + 2.0), Align2::LEFT_CENTER, &count.to_string(), W::MonoMedium, 11.0, t.muted);
    }
    if scanning {
        parts::spinner(p, pos2(r.max.x - 22.0, r.center().y + 2.0), 5.0, t.iris, ui.input(|i| i.time));
    }
}

/// A row with a message and an optional button. Returns true when the button was clicked.
fn note_row(ui: &mut Ui, t: &Theme, msg: &str, button: Option<&str>) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
    let p = ui.painter().clone();
    parts::text(&p, pos2(r.min.x + 18.0, r.center().y), Align2::LEFT_CENTER, msg, W::Medium, 13.0, t.muted);
    let Some(label) = button else { return false };
    let b = Rect::from_min_max(pos2(r.max.x - 140.0, r.min.y), pos2(r.max.x - 14.0, r.max.y));
    ui.scope_builder(UiBuilder::new().max_rect(b), |ui| {
        ui.with_layout(eframe::egui::Layout::right_to_left(eframe::egui::Align::Center), |ui| {
            parts::button(ui, t, label, Btn::Primary, Some(Icon::Power), None).clicked()
        })
        .inner
    })
    .inner
}

#[allow(clippy::too_many_arguments)]
fn paint_row(p: &Painter, t: &Theme, r: Rect, e: &Entry, on: bool, hover: bool, busy: Option<&str>, now: u64, time: f64) {
    let fill = r.shrink2(vec2(6.0, 1.0));
    if on {
        p.rect_filled(fill, CornerRadius::same(7), Theme::tint(t.iris, 0.14));
        p.rect_filled(Rect::from_min_size(pos2(fill.min.x, r.center().y - 9.0), vec2(3.0, 18.0)), CornerRadius::same(2), t.iris);
    } else if hover {
        p.rect_filled(fill, CornerRadius::same(7), t.overlay);
    }
    let connected = e.state == State::Connected;
    let dim = e.state == State::Unavailable;
    let icon_c = if connected { t.foam } else if dim { t.muted } else { t.subtle };
    let ic = pos2(r.min.x + 30.0, r.center().y);
    kind_icon(p, t, ic, e, icon_c, 18.0);

    let x = r.min.x + 54.0;
    let text_w = (paint_status(p, t, r, e, busy, time) - STATUS_GAP - x).max(0.0);
    let title_c = if on { t.iris } else if dim { t.subtle } else { t.text };
    let mut job = LayoutJob::single_section(e.title.clone(), TextFormat { font_id: font(W::SemiBold, 13.0), color: title_c, ..Default::default() });
    job.wrap = TextWrapping::truncate_at_width(text_w);
    let g = p.layout_job(job);
    p.galley(pos2(x, r.center().y - 9.0 - g.size().y / 2.0), g, title_c);
    let sub = subtitle(e, now);
    let mut job = LayoutJob::single_section(sub, TextFormat { font_id: font(W::Medium, 11.0), color: t.muted, ..Default::default() });
    job.wrap = TextWrapping::truncate_at_width(text_w);
    let g = p.layout_job(job);
    p.galley(pos2(x, r.center().y + 9.0 - g.size().y / 2.0), g, t.muted);
}

/// Paints the right side of a row. Returns its left edge, so the text can stop before it.
fn paint_status(p: &Painter, t: &Theme, r: Rect, e: &Entry, busy: Option<&str>, time: f64) -> f32 {
    let rx = r.max.x - 20.0;
    let mid = r.center().y;
    if let Some(label) = busy {
        let l = parts::text(p, pos2(rx, mid), Align2::RIGHT_CENTER, label, W::Medium, 11.0, t.iris);
        parts::spinner(p, pos2(l.min.x - 12.0, mid), 5.0, t.iris, time);
        return l.min.x - 17.0;
    }
    let mut cursor = rx;
    if let Some(n) = &e.network {
        let s = parts::text(p, pos2(cursor, mid), Align2::RIGHT_CENTER, &format!("{}%", n.signal), W::Mono, 11.0, t.muted);
        cursor = s.min.x - 10.0;
        if !matches!(n.security, Security::Open | Security::Enhanced) {
            parts::icon(p, pos2(cursor - 6.0, mid), Icon::Lock, 12.0, t.muted);
            cursor -= 22.0;
        }
    }
    match e.state {
        State::Connected => {
            let w = parts::text_size(p, "Connected", W::SemiBold, 11.0).x + 16.0;
            parts::tag(p, t, pos2(cursor - w, mid), "Connected", t.foam, false);
            cursor - w
        }
        State::Connecting | State::Disconnecting => {
            let label = if e.state == State::Connecting { "Connecting" } else { "Disconnecting" };
            let l = parts::text(p, pos2(cursor, mid), Align2::RIGHT_CENTER, label, W::Medium, 11.0, t.iris);
            parts::spinner(p, pos2(l.min.x - 12.0, mid), 5.0, t.iris, time);
            l.min.x - 17.0
        }
        _ => cursor
    }
}

pub fn kind_icon(p: &Painter, t: &Theme, center: eframe::egui::Pos2, e: &Entry, c: Color32, size: f32) {
    match e.kind {
        Kind::Wifi => {
            let bars = e.network.as_ref().map_or(0, |n| parts::bars(n.signal));
            parts::wifi(p, center, size, bars, c, t.hl_high);
        }
        Kind::Wired => parts::icon(p, center, Icon::Ethernet, size, c),
        Kind::Vpn | Kind::WireGuard => parts::icon(p, center, Icon::Shield, size, c),
    }
}

fn subtitle(e: &Entry, now: u64) -> String {
    let mut parts: Vec<String> = Vec::new();
    if e.state == State::Available && e.uuid.is_some() && e.section == Section::Wifi {
        parts.push("Saved".into());
    }
    match (e.section, &e.network) {
        (_, Some(n)) => {
            parts.push(match n.security {
                Security::Open => "Open".into(),
                Security::Enhanced => "Open, encrypted".into(),
                Security::Enterprise => "Enterprise sign-in".into(),
                _ => n.security_text.clone(),
            });
            parts.push(n.bands.iter().map(|b| b.label().trim_end_matches(" GHz")).collect::<Vec<_>>().join(" / ") + " GHz");
        }
        (Section::Wired, None) => {
            if e.state == State::Unavailable {
                parts.push("No cable".into());
            } else if e.state == State::Available {
                parts.push("Ready".into());
            }
            if let Some(d) = &e.device {
                parts.push(d.clone());
            }
        }
        (Section::Vpn, None) => parts.push(e.kind.label().into()),
        (Section::Saved, None) => {
            if e.kind == Kind::Wired {
                parts.push("Wired, port not found".into());
            }
            parts.push(format!("Last used {}", format::ago(e.last_used, now)));
        }
        _ => {}
    }
    parts.retain(|s| !s.is_empty());
    if parts.is_empty() && e.state == State::Connected {
        parts.push("Connected".into());
    }
    parts.join(" · ")
}

fn row_menu(ui: &mut Ui, t: &Theme, e: &Entry, acts: &mut Vec<Act>) {
    ui.spacing_mut().item_spacing.y = 2.0;
    let w = 220.0;
    let (label, ic) = match e.state {
        State::Connected | State::Connecting => ("Disconnect", Icon::X),
        _ => ("Connect", Icon::Power),
    };
    if e.state != State::Unavailable && parts::menu_item(ui, t, ic, label, Some("Enter"), false, w).clicked() {
        acts.push(Act::Toggle(e.clone()));
        ui.close();
    }
    if e.uuid.is_some() && parts::menu_item(ui, t, Icon::Trash, "Forget", Some(&parts::key_hint("Del")), true, w).clicked() {
        acts.push(Act::Forget(e.clone()));
        ui.close();
    }
    if e.kind == Kind::Wifi && parts::menu_item(ui, t, Icon::Plus, "Join hidden network", None, false, w).clicked() {
        acts.push(Act::Join);
        ui.close();
    }
}
