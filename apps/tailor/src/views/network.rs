use eframe::egui::{self, Align, Color32, CornerRadius, Id, Key, Label, Layout, Rect, RichText, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, vec2};

use super::{notice, page_head, para, row, section};
use crate::app::{App, PublicIp};
use crate::sys::network::{self, Connection};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    page_head(ui, t, "Network", "Your IP addresses, and the DNS servers that look up names for each connection.");
    app.watch_network(ui.ctx());
    if matches!(app.public_ip, PublicIp::Unasked) {
        app.look_up_public_ip();
    }

    section(ui, t, "Internet", None);
    row(ui, t, "Public IP", "The address websites see. Tailor asks Cloudflare for it when you open this page.", |ui| {
        let asking = matches!(app.public_ip, PublicIp::Asking);
        match &app.public_ip {
            PublicIp::Known(ip) => value(ui, t, ip),
            PublicIp::Failed(e) => plain(ui, t, e),
            _ => plain(ui, t, "Looking it up"),
        }
        if !asking && parts::button(ui, t, "Check again", Btn::Secondary, Some(Icon::Refresh)).clicked() {
            app.look_up_public_ip();
        }
    });

    let Some(net) = app.snap.as_ref().map(|s| s.network.clone()) else { return };
    let net = match net {
        Ok(n) => n,
        Err(e) => {
            notice(ui, t, t.gold, &format!("Tailor reads connections from NetworkManager. {e}"), None);
            return;
        }
    };
    if net.connections.is_empty() {
        section(ui, t, "Connections", None);
        para(ui, t, "No active connection.");
    }
    for c in &net.connections {
        connection(ui, t, app, c);
    }
    if let Some(ip) = &net.local_dns {
        ui.add_space(6.0);
        let text = format!("Apps here ask a DNS service on this computer first ({ip}). It can use other servers than the ones above.");
        notice(ui, t, t.subtle, &text, None);
    }
}

fn connection(ui: &mut Ui, t: &Theme, app: &mut App, c: &Connection) {
    section(ui, t, &c.name, Some(&format!("{} · {}", c.kind, c.device)));
    row(ui, t, "Local IP", "", |ui| list(ui, t, &c.ip4, "No IPv4 address"));
    if !c.ip6.is_empty() {
        row(ui, t, "IPv6", "", |ui| list(ui, t, &c.ip6, ""));
    }
    row(ui, t, "DNS servers in use", "", |ui| list(ui, t, &c.dns, "None from this connection"));
    let Some(uuid) = &c.uuid else { return };
    let own = !c.own_dns.is_empty();
    let mut edit = app.dns_edit.take_if(|(u, _)| u == uuid).map(|(_, text)| text);
    let mut save = None;
    row(ui, t, "Set DNS", "Automatic uses the servers the network gives.", |ui| {
        if parts::chip(ui, t, "Automatic", !own && edit.is_none()).clicked() {
            edit = None;
            if own {
                save = Some(String::new());
            }
        }
        if parts::chip(ui, t, "My own", own || edit.is_some()).clicked() && edit.is_none() {
            edit = Some(c.own_dns.join(", "));
        }
        let Some(text) = &mut edit else { return };
        ui.end_row();
        let entered = field(ui, t, Id::unique(("dns", uuid)), text);
        if parts::button(ui, t, "Save", Btn::Primary, None).clicked() || entered {
            save = Some(text.clone());
        }
        if parts::button(ui, t, "Cancel", Btn::Secondary, None).clicked() {
            edit = None;
        }
    });
    if let Some(text) = save {
        match network::parse_dns(&text) {
            Ok(servers) => {
                edit = None;
                app.set_dns(uuid, &c.device, servers);
            }
            Err(e) => app.fail(&e),
        }
    }
    if let Some(text) = edit {
        app.dns_edit = Some((uuid.clone(), text));
    }
}

/// The DNS server field. Returns true when Enter ends the edit.
fn field(ui: &mut Ui, t: &Theme, id: Id, text: &mut String) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(300.0, 30.0), Sense::hover());
    let focused = ui.memory(|m| m.has_focus(id));
    let stroke = if focused { Stroke::new(1.5, t.iris) } else { Stroke::new(1.0, t.hl_med) };
    ui.painter().rect(r, CornerRadius::same(7), t.overlay, stroke, StrokeKind::Inside);
    let edit = TextEdit::singleline(text)
        .id(id)
        .frame(egui::Frame::NONE)
        .hint_text(RichText::new("1.1.1.1, 9.9.9.9").font(font(W::MonoMedium, 12.0)).color(t.muted))
        .font(font(W::MonoMedium, 12.0))
        .text_color(t.text)
        .desired_width(r.width() - 20.0);
    let inner = Rect::from_min_max(r.min + vec2(10.0, 6.0), r.max - vec2(10.0, 6.0));
    let resp = ui.new_child(UiBuilder::new().max_rect(inner)).add(edit);
    let entered = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    if !resp.has_focus() {
        resp.request_focus();
    }
    entered
}

fn list(ui: &mut Ui, t: &Theme, items: &[String], none: &str) {
    if items.is_empty() {
        plain(ui, t, none);
    }
    ui.spacing_mut().item_spacing.y = 0.0;
    for s in items {
        value(ui, t, s);
        ui.end_row();
    }
}

/// An address the user can select and copy.
fn value(ui: &mut Ui, t: &Theme, s: &str) {
    label(ui, s, W::MonoMedium, t.text);
}

fn plain(ui: &mut Ui, t: &Theme, s: &str) {
    label(ui, s, W::Medium, t.muted);
}

fn label(ui: &mut Ui, s: &str, w: W, c: Color32) {
    let size = vec2((parts::text_size(ui.painter(), s, w, 12.5).x + 4.0).min(ui.max_rect().width()), 26.0);
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        ui.add(Label::new(RichText::new(s).font(font(w, 12.5)).color(c)).selectable(true));
    });
}
