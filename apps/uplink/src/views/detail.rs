use eframe::egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, Id, Layout, Margin, Rect, ScrollArea, Sense, Ui, UiBuilder, pos2,
    text::{LayoutJob, TextFormat, TextWrapping},
    vec2,
};

use super::field;
use super::list::kind_icon;
use crate::actions::{self, Action};
use crate::app::App;
use crate::format;
use crate::model::{Device, Entry, Kind, Security, Snapshot, State};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font, layout};

const LABEL_W: f32 = 120.0;
const ROW_H: f32 = 32.0;

/// What a click in the pane asks for. The pane collects these and runs them after drawing.
enum Act {
    Toggle,
    Forget,
    Share,
    Copy(String),
    Run(Action),
    Reveal(bool),
    EditDns(Option<String>),
    SaveDns,
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(10), t.surface);
    let (Some(snap), Some(e)) = (&app.snap, app.selected_entry().cloned()) else {
        let msg = if app.snap.is_some() { "Select a network" } else { "" };
        parts::text(ui.painter(), rect.center(), Align2::CENTER_CENTER, msg, W::Medium, 13.0, t.muted);
        return;
    };
    let mut acts = Vec::new();
    let busy = app.is_busy(&e);
    let device = e.device.as_deref().and_then(|d| snap.device(d)).filter(|d| d.connected() && e.state == State::Connected);
    let settings = e.uuid.as_deref().and_then(|u| snap.settings.get(u)).cloned().unwrap_or_default();
    let last_used = e.uuid.as_deref().and_then(|u| snap.profile(u)).map_or(0, |p| p.last_used);
    let autoconnect = e.uuid.as_deref().and_then(|u| snap.profile(u)).is_some_and(|p| p.autoconnect);
    let secret = app.secret.as_ref().filter(|(u, _)| Some(u) == e.uuid.as_ref()).map(|(_, s)| s.clone());

    let inner = rect.shrink2(vec2(22.0, 18.0));
    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
        let share = crate::app::share_auth(&e, &settings).is_some();
        header(ui, t, &e, device, busy, last_used, share, &mut acts);
        ui.add_space(14.0);
        ScrollArea::vertical().id_salt("detail").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let w = ui.available_width();
            let two = w >= 620.0 && device.is_some();
            let col_w = if two { (w - 28.0) / 2.0 } else { w };
            let start = ui.cursor().min;
            let left = ui.scope_builder(UiBuilder::new().max_rect(Rect::from_min_size(start, vec2(col_w, 2000.0))), |ui| {
                connection_rows(ui, t, &e, snap, &mut acts);
            });
            let mut bottom = left.response.rect.max.y;
            if let Some(d) = device {
                let at = if two { pos2(start.x + col_w + 28.0, start.y) } else { pos2(start.x, bottom + 18.0) };
                let right = ui.scope_builder(UiBuilder::new().max_rect(Rect::from_min_size(at, vec2(col_w, 2000.0))), |ui| {
                    address_rows(ui, t, d, &mut acts);
                });
                bottom = bottom.max(right.response.rect.max.y);
            }
            let now = ui.cursor().min.y;
            if bottom > now {
                ui.add_space(bottom - now);
            }
            ui.add_space(20.0);
            if e.uuid.is_some() {
                section(ui, t, "Settings");
                switch_row(ui, t, "Connect automatically", "Joins when in range or plugged in", autoconnect, &mut || {
                    acts.push(Act::Run(Action::SetAutoconnect { uuid: e.uuid.clone().unwrap_or_default(), on: !autoconnect }))
                });
                if matches!(e.kind, Kind::Wifi | Kind::Wired) {
                    let on = settings.metered;
                    switch_row(ui, t, "Metered", "Apps hold back updates and big downloads", on, &mut || {
                        acts.push(Act::Run(Action::SetMetered { uuid: e.uuid.clone().unwrap_or_default(), on: !on, device: e.device.clone() }))
                    });
                    dns_row(ui, t, app.dns_edit.as_mut().filter(|(u, _)| Some(u) == e.uuid.as_ref()).map(|(_, s)| s), &settings, &mut acts);
                }
                if e.kind == Kind::Wifi && settings.key_mgmt.is_some() {
                    password_row(ui, t, secret.as_deref(), &mut acts);
                }
                info_row(ui, t, "Last connected", &format::ago(last_used, format::now_unix()), false, &mut acts);
            } else if let Some(n) = &e.network {
                section(ui, t, "Not saved");
                let msg = if n.security == Security::Enterprise {
                    if cfg!(target_os = "macos") {
                        "This network needs an enterprise sign-in (802.1X). Join it in System Settings > Wi-Fi."
                    } else {
                        "This network needs an enterprise sign-in (802.1X). Uplink cannot set that up yet. Use nmtui or nm-connection-editor for it."
                    }
                } else {
                    if cfg!(target_os = "macos") {
                        "Connect once and macOS saves it. It then joins on its own when in range."
                    } else {
                        "Connect once and NetworkManager saves it. It then joins on its own when in range."
                    }
                };
                wrapped(ui, t, msg);
            }
        });
    });

    for a in acts {
        match a {
            Act::Toggle => app.toggle(ui.ctx(), &e),
            Act::Forget => app.ask_forget(&e),
            Act::Share => app.share(ui.ctx(), &e),
            Act::Copy(s) => app.copied(ui.ctx(), &s),
            Act::Run(action) => app.act(ui.ctx(), action),
            Act::Reveal(show) => {
                if !show {
                    app.secret = None;
                } else if let Some(uuid) = &e.uuid {
                    app.act(ui.ctx(), Action::RevealPassword { uuid: uuid.clone() });
                }
            }
            Act::EditDns(text) => app.dns_edit = text.and_then(|s| e.uuid.clone().map(|u| (u, s))),
            Act::SaveDns => {
                let Some((uuid, text)) = app.dns_edit.clone() else { continue };
                match actions::parse_dns(&text) {
                    Ok(servers) => {
                        app.dns_edit = None;
                        app.act(ui.ctx(), Action::SetDns { uuid, servers, device: e.device.clone() });
                    }
                    Err(msg) => app.fail("Cannot save DNS", &msg),
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn header(ui: &mut Ui, t: &Theme, e: &Entry, device: Option<&Device>, busy: Option<&str>, last_used: u64, share: bool, acts: &mut Vec<Act>) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
    let p = ui.painter().clone();
    let (dot, status) = status(e, device, busy, last_used);
    let tile = Rect::from_min_size(pos2(row.min.x, row.center().y - 24.0), vec2(48.0, 48.0));
    let accent = if e.state == State::Connected { t.foam } else { t.subtle };
    p.rect_filled(tile, CornerRadius::same(12), Theme::tint(accent, 0.14));
    kind_icon(&p, t, tile.center(), e, accent, 24.0);

    // The buttons draw first, so the name and status get the room that is left.
    let x = tile.max.x + 14.0;
    let narrow = row.width() < 560.0;
    let area = Rect::from_min_max(pos2(x, row.min.y), row.max);
    let buttons_left = ui
        .scope_builder(UiBuilder::new().max_rect(area), |ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let enabled = busy.is_none() && e.state != State::Unavailable;
                let (label, kind, ic) = match e.state {
                    State::Connected | State::Connecting => ("Disconnect", Btn::Secondary, Icon::X),
                    _ => ("Connect", Btn::Primary, Icon::Power),
                };
                let enterprise = e.network.as_ref().is_some_and(|n| n.security == Security::Enterprise) && e.uuid.is_none();
                ui.add_enabled_ui(enabled && !enterprise, |ui| {
                    if parts::button(ui, t, label, kind, Some(ic), Some("Enter")).clicked() {
                        acts.push(Act::Toggle);
                    }
                });
                if e.uuid.is_some() {
                    let forget = if narrow {
                        parts::icon_button(ui, t, Icon::Trash, false)
                    } else {
                        parts::button(ui, t, "Forget", Btn::Ghost, Some(Icon::Trash), None)
                    };
                    if forget.on_hover_text("Forget: delete the saved profile (Del)").clicked() {
                        acts.push(Act::Forget);
                    }
                }
                if share {
                    let b = if narrow {
                        parts::icon_button(ui, t, Icon::Qr, false)
                    } else {
                        parts::button(ui, t, "Share", Btn::Ghost, Some(Icon::Qr), None)
                    };
                    if b.on_hover_text("Share: a QR code that a phone camera reads to join (S)").clicked() {
                        acts.push(Act::Share);
                    }
                }
                ui.min_rect().min.x
            })
            .inner
        })
        .inner;
    let text_w = (buttons_left - 16.0 - x).max(40.0);
    let line = |s: &str, w: W, size: f32, c: eframe::egui::Color32| {
        let mut job = LayoutJob::single_section(s.to_string(), TextFormat { font_id: font(w, size), color: c, ..Default::default() });
        job.wrap = TextWrapping::truncate_at_width(text_w);
        p.layout_job(job)
    };
    let g = line(&e.title, W::Bold, 18.0, t.text);
    p.galley(pos2(x, row.center().y - 11.0 - g.size().y / 2.0), g, t.text);
    let dot_c = match dot {
        Dot::On => t.foam,
        Dot::Busy => t.iris,
        Dot::Off => t.muted,
        Dot::Warn => t.gold,
    };
    let sy = row.center().y + 13.0;
    if dot == Dot::Busy {
        parts::spinner(&p, pos2(x + 4.0, sy), 4.5, dot_c, ui.input(|i| i.time));
    } else {
        p.circle_filled(pos2(x + 4.0, sy), 3.5, dot_c);
    }
    let mut job = LayoutJob::single_section(status, TextFormat { font_id: font(W::Medium, 12.0), color: t.subtle, ..Default::default() });
    job.wrap = TextWrapping::truncate_at_width((text_w - 14.0).max(30.0));
    let g = p.layout_job(job);
    p.galley(pos2(x + 14.0, sy - g.size().y / 2.0), g, t.subtle);
}

#[derive(Clone, Copy, PartialEq)]
enum Dot {
    On,
    Busy,
    Off,
    Warn,
}

fn status(e: &Entry, device: Option<&Device>, busy: Option<&str>, last_used: u64) -> (Dot, String) {
    if let Some(b) = busy {
        return (Dot::Busy, b.to_string());
    }
    match e.state {
        State::Connected => (Dot::On, device.map_or("Connected".into(), |d| format!("Connected on {}", d.name))),
        State::Connecting => (Dot::Busy, "Connecting".into()),
        State::Disconnecting => (Dot::Busy, "Disconnecting".into()),
        State::Unavailable if e.kind == Kind::Wired => (Dot::Warn, "No cable plugged in".into()),
        State::Unavailable => (Dot::Off, format!("Not in range · last used {}", format::ago(last_used, format::now_unix()))),
        State::Available if e.uuid.is_some() => (Dot::Off, "Saved, not connected".into()),
        State::Available => (Dot::Off, "Not saved".into()),
    }
}

fn connection_rows(ui: &mut Ui, t: &Theme, e: &Entry, snap: &Snapshot, acts: &mut Vec<Act>) {
    section(ui, t, "Connection");
    info_row(ui, t, "Type", e.kind.label(), false, acts);
    if let Some(n) = &e.network {
        signal_row(ui, t, n.signal);
        let sec = match n.security {
            Security::Open => "None, traffic is not encrypted".to_string(),
            Security::Enhanced => "Enhanced Open (OWE)".to_string(),
            _ => n.security_text.clone(),
        };
        info_row(ui, t, "Security", &sec, false, acts);
        let band = format!("{}, channel {}", crate::model::Band::of(n.freq).label(), n.chan);
        info_row(ui, t, "Band", &band, false, acts);
        if !n.rate.is_empty() {
            info_row(ui, t, "Link speed", &n.rate, false, acts);
        }
        let aps = if n.aps == 1 { "1 access point".to_string() } else { format!("{} access points", n.aps) };
        info_row(ui, t, "Coverage", &aps, false, acts);
        info_row(ui, t, "BSSID", &n.bssid, true, acts);
    }
    if let Some(d) = e.device.as_deref().and_then(|d| snap.device(d)) {
        info_row(ui, t, "Device", &d.name, true, acts);
        if e.kind == Kind::Wired
            && let Some(mac) = &d.mac
        {
            info_row(ui, t, "MAC", mac, true, acts);
        }
    }
}

fn address_rows(ui: &mut Ui, t: &Theme, d: &Device, acts: &mut Vec<Act>) {
    section(ui, t, "Address");
    let strip = |s: &String| s.split('/').next().unwrap_or(s).to_string();
    if let Some(ip) = d.ip4.first() {
        info_row(ui, t, "IPv4", &strip(ip), true, acts);
    }
    if let Some(g) = &d.gateway4 {
        info_row(ui, t, "Gateway", g, true, acts);
    }
    let dns: Vec<String> = d.dns4.iter().chain(&d.dns6).cloned().collect();
    if !dns.is_empty() {
        info_row(ui, t, "DNS", &dns.join(", "), true, acts);
    }
    // A global IPv6 address says more than the link-local one that every device has.
    let v6 = d.ip6.iter().find(|a| !a.starts_with("fe80")).or(d.ip6.first());
    if let Some(ip) = v6 {
        info_row(ui, t, "IPv6", &strip(ip), true, acts);
    }
    if let Some(mac) = &d.mac {
        info_row(ui, t, "MAC", mac, true, acts);
    }
}

fn section(ui: &mut Ui, t: &Theme, name: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    parts::text(ui.painter(), pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, name, W::SemiBold, 12.0, t.subtle);
    ui.painter().hline(r.x_range(), r.max.y - 2.0, eframe::egui::Stroke::new(1.0, t.hl_low.lerp_to_gamma(t.hl_med, 0.5)));
    ui.add_space(4.0);
}

/// Label and value. A copyable row copies its value on click.
fn info_row(ui: &mut Ui, t: &Theme, label: &str, value: &str, copy: bool, acts: &mut Vec<Act>) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), if copy { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    let hover = copy && resp.hovered();
    if hover {
        p.rect_filled(r.expand2(vec2(6.0, 0.0)), CornerRadius::same(6), t.overlay);
    }
    let mid = r.center().y;
    parts::text(p, pos2(r.min.x, mid), Align2::LEFT_CENTER, label, W::Medium, 12.0, t.muted);
    let w = if copy { W::Mono } else { W::Medium };
    let mut job = LayoutJob::single_section(value.to_string(), TextFormat { font_id: font(w, 12.5), color: t.text, ..Default::default() });
    job.wrap = TextWrapping::truncate_at_width(r.width() - LABEL_W - 24.0);
    let g = p.layout_job(job);
    p.galley(pos2(r.min.x + LABEL_W, mid - g.size().y / 2.0), g, t.text);
    if hover {
        parts::icon(p, pos2(r.max.x - 8.0, mid), Icon::Copy, 13.0, t.subtle);
    }
    let resp = if copy { resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(value) } else { resp };
    if resp.clicked() {
        acts.push(Act::Copy(value.to_string()));
    }
}

fn signal_row(ui: &mut Ui, t: &Theme, signal: u8) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
    let p = ui.painter();
    let mid = r.center().y;
    parts::text(p, pos2(r.min.x, mid), Align2::LEFT_CENTER, "Signal", W::Medium, 12.0, t.muted);
    let (word, c) = match parts::bars(signal) {
        4 => ("Excellent", t.foam),
        3 => ("Good", t.foam),
        2 => ("Fair", t.gold),
        _ => ("Weak", t.love),
    };
    let m = Rect::from_min_size(pos2(r.min.x + LABEL_W, mid - 3.0), vec2(72.0, 6.0));
    parts::meter(p, t, m, signal as f32 / 100.0, c);
    let n = parts::text(p, pos2(m.max.x + 12.0, mid), Align2::LEFT_CENTER, &format!("{signal}%"), W::Mono, 12.5, t.text);
    parts::text(p, pos2(n.max.x + 8.0, mid), Align2::LEFT_CENTER, word, W::Medium, 12.0, c);
}

fn label_cell(ui: &mut Ui, t: &Theme, label: &str, sub: Option<&str>) {
    let h = if sub.is_some() { 44.0 } else { ROW_H };
    let width = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(LABEL_W.max(260.0), h), Sense::hover());
    let p = ui.painter();
    match sub {
        Some(s) => {
            parts::text(p, pos2(r.min.x, r.center().y - 8.0), Align2::LEFT_CENTER, label, W::Medium, 13.0, t.text);
            let g = layout::cut(p, s, W::Medium, 11.0, t.muted, width - 100.0);
            p.galley(pos2(r.min.x, r.center().y + 9.0 - g.size().y / 2.0), g, t.muted);
        }
        None => {
            parts::text(p, pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, label, W::Medium, 12.0, t.muted);
        }
    }
}

fn switch_row(ui: &mut Ui, t: &Theme, label: &str, sub: &str, on: bool, click: &mut dyn FnMut()) {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 46.0), Layout::left_to_right(Align::Center), |ui| {
        label_cell(ui, t, label, Some(sub));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if parts::switch(ui, t, on, true).clicked() {
                click();
            }
        });
    });
}

const PRESETS: [(&str, &str); 3] = [("Cloudflare", "1.1.1.1, 1.0.0.1"), ("Quad9", "9.9.9.9, 149.112.112.112"), ("Google", "8.8.8.8, 8.8.4.4")];

fn dns_row(ui: &mut Ui, t: &Theme, edit: Option<&mut String>, s: &crate::model::ProfileSettings, acts: &mut Vec<Act>) {
    let current = if s.custom_dns && !s.dns.is_empty() { s.dns.join(", ") } else { String::new() };
    let Some(text) = edit else {
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 46.0), Layout::left_to_right(Align::Center), |ui| {
            let value = if current.is_empty() { "From the network".to_string() } else { current.clone() };
            label_cell(ui, t, "DNS servers", Some(&value));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if parts::button(ui, t, "Change", Btn::Secondary, None, None).clicked() {
                    acts.push(Act::EditDns(Some(current.clone())));
                }
            });
        });
        return;
    };
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 46.0), Layout::left_to_right(Align::Center), |ui| {
        label_cell(ui, t, "DNS servers", Some("Empty uses the network's DNS"));
    });
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let id = Id::unique("dns-edit");
    let resp = field(ui, t, r, id, text, "1.1.1.1, 9.9.9.9", Some(Icon::Globe), false);
    if resp.lost_focus() && ui.input(|i| i.key_pressed(eframe::egui::Key::Enter)) {
        acts.push(Act::SaveDns);
    }
    ui.add_space(8.0);
    let row = vec2(ui.available_width(), 30.0);
    let one_row = row.x >= 430.0;
    ui.allocate_ui_with_layout(row, Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for (name, servers) in PRESETS {
            if chip(ui, t, name, text.as_str() == servers).on_hover_text(servers).clicked() {
                *text = servers.to_string();
            }
        }
        if chip(ui, t, "Network", text.trim().is_empty()).on_hover_text("Use the DNS servers that DHCP gives").clicked() {
            text.clear();
        }
        if one_row {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| dns_buttons(ui, t, acts));
        }
    });
    if !one_row {
        ui.add_space(4.0);
        ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            dns_buttons(ui, t, acts);
        });
    }
    ui.add_space(6.0);
}

fn dns_buttons(ui: &mut Ui, t: &Theme, acts: &mut Vec<Act>) {
    if parts::button(ui, t, "Save", Btn::Primary, None, None).clicked() {
        acts.push(Act::SaveDns);
    }
    if parts::button(ui, t, "Cancel", Btn::Ghost, None, None).clicked() {
        acts.push(Act::EditDns(None));
    }
}

fn chip(ui: &mut Ui, t: &Theme, label: &str, on: bool) -> eframe::egui::Response {
    let p = ui.painter().clone();
    let ts = parts::text_size(&p, label, W::SemiBold, 11.0);
    let (r, resp) = ui.allocate_exact_size(vec2(ts.x + 18.0, 24.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let fill = if on { Theme::tint(t.iris, 0.16) } else if resp.hovered() { t.overlay } else { t.hl_low };
    p.rect_filled(r, CornerRadius::same(6), fill);
    let c: Color32 = if on { t.iris } else { t.subtle };
    parts::text(&p, r.center(), Align2::CENTER_CENTER, label, W::SemiBold, 11.0, c);
    resp
}

fn password_row(ui: &mut Ui, t: &Theme, secret: Option<&str>, acts: &mut Vec<Act>) {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 46.0), Layout::left_to_right(Align::Center), |ui| {
        let shown = secret.map(|s| if s.is_empty() { "No password saved".to_string() } else { s.to_string() });
        let (r, _) = ui.allocate_exact_size(vec2(LABEL_W, 44.0), Sense::hover());
        parts::text(ui.painter(), pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, "Password", W::Medium, 12.0, t.muted);
        let value = shown.clone().unwrap_or_else(|| "\u{2022}".repeat(10));
        let w = if shown.is_some() { W::MonoMedium } else { W::Medium };
        ui.label(eframe::egui::RichText::new(value).font(font(w, 13.0)).color(t.text));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if let Some(s) = secret.filter(|s| !s.is_empty())
                && parts::icon_button(ui, t, Icon::Copy, false).on_hover_text("Copy").clicked()
            {
                acts.push(Act::Copy(s.to_string()));
            }
            let (ic, tip) = if secret.is_some() { (Icon::EyeOff, "Hide") } else { (Icon::Eye, "Show the password") };
            if parts::icon_button(ui, t, ic, false).on_hover_text(tip).clicked() {
                acts.push(Act::Reveal(secret.is_none()));
            }
        });
    });
}

fn wrapped(ui: &mut Ui, t: &Theme, msg: &str) {
    eframe::egui::Frame::NONE.inner_margin(Margin::symmetric(0, 6)).show(ui, |ui| {
        ui.set_max_width(ui.available_width().min(520.0));
        ui.label(eframe::egui::RichText::new(msg).font(font(W::Medium, 13.0)).color(t.subtle));
    });
}
