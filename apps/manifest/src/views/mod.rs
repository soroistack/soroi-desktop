pub mod detail;
pub mod list;
pub mod pair;
pub mod theme_menu;
mod topbar;

use eframe::egui::{Align2, Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, pos2};

use crate::app::App;
use crate::hw::{Kind, Status};
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, font, layout};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    topbar::show(ui, t, app);
    ui.add_space(16.0);
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    let list_w = (rect.width() * 0.42).clamp(380.0, 540.0);
    let (left, right) = layout::split(rect, list_w, 14.0, 400.0);
    ui.scope_builder(UiBuilder::new().max_rect(left), |ui| list::show(ui, t, app));
    ui.scope_builder(UiBuilder::new().max_rect(right), |ui| detail::show(ui, t, app));
}

/// A framed one-line text field with a leading icon. Returns the edit's response.
pub fn field(ui: &mut Ui, t: &Theme, rect: Rect, id: eframe::egui::Id, text: &mut String, hint: &str, ic: Icon) -> eframe::egui::Response {
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    let p = ui.painter().clone();
    let stroke = if focused { Stroke::new(1.5, t.iris) } else { Stroke::new(1.0, t.hl_med) };
    p.rect(rect, CornerRadius::same(8), t.base.lerp_to_gamma(t.surface, 0.5), stroke, StrokeKind::Inside);
    parts::icon(&p, pos2(rect.min.x + 18.0, rect.center().y), ic, 14.0, if focused { t.iris } else { t.muted });
    let inner = Rect::from_min_max(pos2(rect.min.x + 34.0, rect.min.y + 1.0), pos2(rect.max.x - 34.0, rect.max.y - 1.0));
    let edit = TextEdit::singleline(text)
        .id(id)
        .frame(eframe::egui::Frame::NONE)
        .hint_text(eframe::egui::RichText::new(hint).font(font(W::Medium, 13.0)).color(t.muted))
        .font(font(W::Medium, 13.0))
        .text_color(t.text)
        .align(Align2::LEFT_CENTER)
        .desired_width(inner.width());
    ui.put(inner, edit)
}

pub fn kind_icon(k: Kind) -> Icon {
    match k {
        Kind::Cpu => Icon::Cpu,
        Kind::Gpu => Icon::Gpu,
        Kind::Monitor => Icon::Monitor,
        Kind::Disk => Icon::Disk,
        Kind::UsbDrive => Icon::UsbDrive,
        Kind::Wifi => Icon::Wifi,
        Kind::Ethernet => Icon::Ethernet,
        Kind::Bluetooth => Icon::Bluetooth,
        Kind::Audio => Icon::Speaker,
        Kind::Headphones => Icon::Headphones,
        Kind::Camera => Icon::Camera,
        Kind::Keyboard => Icon::Keyboard,
        Kind::Mouse => Icon::Mouse,
        Kind::Touchpad => Icon::Touchpad,
        Kind::Gamepad => Icon::Gamepad,
        Kind::Battery => Icon::Battery,
        Kind::Plug => Icon::Plug,
        Kind::Usb => Icon::Usb,
        Kind::Hub => Icon::Hub,
        Kind::Fingerprint => Icon::Fingerprint,
        Kind::Button => Icon::Button,
        Kind::Chip => Icon::Chip,
    }
}

/// The dot color and the words for a device's state.
pub fn status_look(t: &Theme, s: &Status) -> (Color32, &'static str) {
    match s {
        Status::Ok => (t.foam, "Working"),
        Status::NoDriver { expected: true } => (t.gold, "No driver"),
        Status::NoDriver { expected: false } => (t.muted, "No kernel driver"),
        Status::Off(_) => (t.muted, "Off"),
    }
}
