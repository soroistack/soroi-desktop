//! The "Connect to server" dialog: an address, and a user and password when the server asks for them.

use eframe::egui::{self, Align2, CornerRadius, Id, Key, Margin, Modifiers, Rect, Sense, Stroke, StrokeKind, TextEdit, Ui, pos2, vec2};

use crate::app::App;
use crate::remote;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font};

const EXAMPLES: &str = "Windows or NAS share: smb://nas/photos\nSSH server: sftp://me@example.com\nWebDAV: davs://cloud.example.com/remote.php/webdav\nFTP: ftp://example.com";

pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let busy = app.net.busy().is_some();
    let Some(d) = &mut app.net.dialog else { return };
    let mut connect = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    let mut cancel = false;
    let focus = std::mem::take(&mut d.focus);
    let modal = egui::Modal::new(Id::unique("burrow-connect"))
        .backdrop_color(t.shade(110))
        .frame(parts::float_frame(t).fill(t.surface).corner_radius(12).inner_margin(Margin::same(20)).shadow(t.shadow()))
        .show(ctx, |ui| {
            ui.set_width(crate::theme::layout::dialog_width(ctx, 440.0));
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.label(egui::RichText::new("Connect to server").font(font(W::SemiBold, 16.0)).color(t.text));
            let a = field(ui, t, "Address", &mut d.address, false, "smb://nas/photos");
            let nothing_focused = ui.ctx().memory(|m| m.focused().is_none());
            if !d.needs_login && (focus || nothing_focused) {
                a.request_focus();
            }
            if d.needs_login {
                ui.label(egui::RichText::new("The server wants a login.").font(font(W::Regular, 13.0)).color(t.subtle));
                let u = field(ui, t, "User", &mut d.user, false, "");
                let p = field(ui, t, "Password", &mut d.password, true, "");
                if focus {
                    if d.user.is_empty() { u.request_focus() } else { p.request_focus() }
                }
            } else {
                ui.label(egui::RichText::new(EXAMPLES).font(font(W::Regular, 12.0)).color(t.muted));
            }
            if let Some(e) = &d.error {
                ui.label(egui::RichText::new(e).font(font(W::Medium, 12.5)).color(t.love));
            }
            ui.add_space(6.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if busy { "Connecting…" } else { "Connect" };
                if parts::button(ui, t, label, Btn::Primary, Some(Icon::Link), Some("Enter")).clicked() {
                    connect = true;
                }
                if parts::button(ui, t, "Cancel", Btn::Ghost, None, Some("Esc")).clicked() {
                    cancel = true;
                }
            });
        });
    if modal.should_close() {
        cancel = true;
    }
    if cancel {
        app.net.dialog = None;
        return;
    }
    if !connect || busy {
        return;
    }
    let Some(d) = &mut app.net.dialog else { return };
    let Some(uri) = remote::normalize(&d.address) else {
        d.error = Some("Type an address like smb://nas/photos or sftp://me@server.".into());
        return;
    };
    d.error = None;
    let login = d.needs_login.then(|| (d.user.clone(), d.password.clone()));
    app.net.mount(ctx, uri, login);
}

/// A labelled one-line text field in the style of the picker's name field.
pub(super) fn field(ui: &mut Ui, t: &Theme, label: &str, text: &mut String, password: bool, hint: &str) -> egui::Response {
    let id = Id::unique(("burrow-connect-field", label));
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    let painter = ui.painter().clone();
    let stroke = if focused { Stroke::new(1.5, t.iris) } else { Stroke::new(1.0, t.hl_med) };
    painter.rect(rect, CornerRadius::same(8), t.base, stroke, StrokeKind::Inside);
    parts::text(&painter, pos2(rect.min.x + 12.0, rect.center().y), Align2::LEFT_CENTER, label, W::SemiBold, 12.0, t.muted);
    let inner = Rect::from_min_max(pos2(rect.min.x + 92.0, rect.min.y + 1.0), pos2(rect.max.x - 10.0, rect.max.y - 1.0));
    let edit = TextEdit::singleline(text)
        .id(id)
        .password(password)
        .hint_text(hint)
        .frame(egui::Frame::NONE)
        .font(font(W::Medium, 13.0))
        .text_color(t.text)
        .align(Align2::LEFT_CENTER)
        .desired_width(inner.width());
    ui.put(inner, edit)
}
