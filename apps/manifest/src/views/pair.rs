use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Id, Key, Label, Layout, Margin, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, pos2, vec2,
};

use super::{field, kind_icon};
use crate::app::App;
use crate::hw::build::bt_kind;
use crate::pairing::{Nearby, Phase, Prompt, State};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font, layout};

const ROW_H: f32 = 50.0;

/// What a click in the window asks for. They run after drawing.
enum Do {
    Pair(String, String),
    Answer(String),
    Cancel,
    PowerOn,
    Close,
    ToggleUnnamed,
}

pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let Some(session) = &app.pairing else { return };
    let st = session.state();
    let mut acts = Vec::new();
    let backdrop = Color32::from_black_alpha(if t.dark { 150 } else { 80 });
    let modal = egui::Modal::new(Id::unique("pair"))
        .backdrop_color(backdrop)
        .frame(parts::float_frame(t).inner_margin(Margin::same(20)))
        .show(ctx, |ui| {
            ui.set_width(layout::dialog_width(ctx, 460.0));
            ui.spacing_mut().item_spacing.y = 0.0;
            header(ui, t, &st, &mut acts);
            ui.add_space(16.0);
            body(ui, t, &st, app.pair_unnamed, &mut app.pair_pin, &mut acts);
        });
    if modal.should_close() {
        acts.push(Do::Close);
    }
    for a in acts {
        match a {
            Do::Close => app.pairing = None,
            Do::ToggleUnnamed => app.pair_unnamed = !app.pair_unnamed,
            Do::Pair(address, name) => {
                if let Some(s) = &app.pairing {
                    s.pair(&address, &name);
                }
            }
            Do::Answer(text) => {
                if let Some(s) = &app.pairing {
                    s.answer(&text);
                }
                app.pair_pin.clear();
            }
            Do::Cancel => {
                if let Some(s) = &app.pairing {
                    s.cancel();
                }
            }
            Do::PowerOn => {
                if let Some(s) = &app.pairing {
                    s.power_on();
                }
            }
        }
    }
}

fn header(ui: &mut Ui, t: &Theme, st: &State, acts: &mut Vec<Do>) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    let p = ui.painter().clone();
    let tile = Rect::from_min_size(row.min, vec2(40.0, 40.0));
    p.rect_filled(tile, CornerRadius::same(10), Theme::tint(t.iris, 0.14));
    parts::icon(&p, tile.center(), Icon::Bluetooth, 20.0, t.iris);
    let x = tile.max.x + 12.0;
    parts::text(&p, pos2(x, row.min.y + 11.0), Align2::LEFT_CENTER, "Add a Bluetooth device", W::Bold, 16.0, t.text);
    let (status, spin) = match &st.phase {
        Phase::Starting => ("Starting".to_string(), true),
        Phase::NoAdapter => ("No adapter".into(), false),
        Phase::Off => ("Bluetooth is off".into(), false),
        Phase::Searching | Phase::Failed { .. } | Phase::Done { .. } => ("Looking for devices nearby".into(), true),
        Phase::Pairing { name, .. } => (format!("Pairing with {name}"), true),
        Phase::Connecting { name, .. } => (format!("Connecting to {name}"), true),
    };
    let sy = row.min.y + 30.0;
    let mut sx = x;
    if spin && st.error.is_none() {
        parts::spinner(&p, pos2(x + 5.0, sy), 4.5, t.iris, ui.input(|i| i.time));
        sx += 15.0;
    }
    parts::text(&p, pos2(sx, sy), Align2::LEFT_CENTER, &status, W::Medium, 12.0, t.muted);
    let close = Rect::from_min_size(pos2(row.max.x - 29.0, row.min.y), vec2(29.0, 29.0));
    let mut child = ui.new_child(UiBuilder::new().max_rect(close));
    if parts::icon_button(&mut child, t, Icon::X, false).on_hover_text("Close (Esc)").clicked() {
        acts.push(Do::Close);
    }
}

fn body(ui: &mut Ui, t: &Theme, st: &State, unnamed: bool, pin: &mut String, acts: &mut Vec<Do>) {
    if let Some(e) = &st.error {
        paragraph(ui, e, t.love);
        return;
    }
    match &st.phase {
        Phase::Starting => return paragraph(ui, "Starting Bluetooth discovery.", t.subtle),
        Phase::NoAdapter => {
            return paragraph(ui, "This computer has no Bluetooth adapter, or a switch blocks its radio.", t.subtle);
        }
        Phase::Off => {
            paragraph(ui, "Turn Bluetooth on to look for devices.", t.subtle);
            ui.add_space(12.0);
            if parts::button(ui, t, "Turn on", Btn::Primary, Some(Icon::Power), None).clicked() {
                acts.push(Do::PowerOn);
            }
            return;
        }
        _ => {}
    }
    if let (Some(prompt), Phase::Pairing { name, .. }) = (&st.prompt, &st.phase) {
        return prompt_card(ui, t, prompt, name, pin, acts);
    }
    if let Phase::Failed { name, error } = &st.phase {
        banner(ui, t, &format!("Cannot pair {name}"), error);
        ui.add_space(12.0);
    }
    paragraph(ui, "Put the device in pairing mode and hold it close. It shows here in a few seconds.", t.subtle);
    ui.add_space(12.0);

    let hidden = st.nearby.iter().filter(|d| !d.named).count();
    let rows: Vec<&Nearby> = st.nearby.iter().filter(|d| d.named || unnamed).collect();
    let busy = st.busy_address();
    if rows.is_empty() {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 120.0), Sense::hover());
        let p = ui.painter();
        p.rect_stroke(r, CornerRadius::same(8), Stroke::new(1.0, t.hl_med), StrokeKind::Inside);
        parts::text(p, r.center() - vec2(0.0, 9.0), Align2::CENTER_CENTER, "Nothing found yet", W::SemiBold, 13.0, t.subtle);
        let hint = "Headphones often pair after a long press on the power button";
        parts::text(p, r.center() + vec2(0.0, 11.0), Align2::CENTER_CENTER, hint, W::Medium, 11.0, t.muted);
    } else {
        ScrollArea::vertical().max_height(ROW_H * 6.0).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for d in rows {
                row(ui, t, d, busy, st, acts);
            }
        });
    }
    if hidden > 0 {
        ui.add_space(10.0);
        let label = if unnamed {
            "Hide devices without a name".to_string()
        } else if hidden == 1 {
            "Show 1 device without a name".to_string()
        } else {
            format!("Show {hidden} devices without a name")
        };
        if parts::button(ui, t, &label, Btn::Ghost, None, None).clicked() {
            acts.push(Do::ToggleUnnamed);
        }
    }
}

fn row(ui: &mut Ui, t: &Theme, d: &Nearby, busy: Option<&str>, st: &State, acts: &mut Vec<Do>) {
    let width = ui.available_width();
    let free = busy.is_none();
    let (rect, resp) = ui.allocate_exact_size(vec2(width, ROW_H), if free { Sense::click() } else { Sense::hover() });
    let resp = if free { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp };
    let p = ui.painter().clone();
    let this = busy == Some(d.address.as_str());
    if this {
        p.rect_filled(rect, CornerRadius::same(8), Theme::tint(t.iris, 0.12));
    } else if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(8), t.hl_low);
    }
    let (_, kind, what) = bt_kind(&d.icon);
    let tile = Rect::from_center_size(pos2(rect.min.x + 26.0, rect.center().y), vec2(34.0, 34.0));
    p.rect_filled(tile, CornerRadius::same(8), t.surface);
    parts::icon(&p, tile.center(), kind_icon(kind), 17.0, if d.named { t.subtle } else { t.muted });
    let x = tile.max.x + 12.0;
    let name = if d.named { d.name.as_str() } else { "No name" };
    parts::text(&p, pos2(x, rect.center().y - 8.0), Align2::LEFT_CENTER, name, W::SemiBold, 13.0, t.text);
    let sub = if d.named { what.to_string() } else { d.address.clone() };
    let sub_w = if d.named { W::Medium } else { W::MonoMedium };
    parts::text(&p, pos2(x, rect.center().y + 9.0), Align2::LEFT_CENTER, &sub, sub_w, 11.0, t.muted);

    let right = Rect::from_min_max(pos2(rect.center().x, rect.min.y), pos2(rect.max.x - 10.0, rect.max.y));
    let mut child = ui.new_child(UiBuilder::new().max_rect(right).layout(Layout::right_to_left(Align::Center)));
    child.spacing_mut().item_spacing.x = 12.0;
    let mut clicked = resp.clicked();
    if this {
        let label = if matches!(st.phase, Phase::Connecting { .. }) { "Connecting" } else { "Pairing" };
        if parts::button(&mut child, t, "Cancel", Btn::Ghost, None, None).clicked() {
            acts.push(Do::Cancel);
        }
        let (r, _) = child.allocate_exact_size(vec2(parts::text_size(&p, label, W::Medium, 12.0).x + 18.0, 20.0), Sense::hover());
        let l = parts::text(&p, r.right_center(), Align2::RIGHT_CENTER, label, W::Medium, 12.0, t.iris);
        parts::spinner(&p, pos2(l.min.x - 10.0, r.center().y), 5.0, t.iris, child.input(|i| i.time));
    } else {
        let b = child.add_enabled_ui(free, |ui| parts::button(ui, t, "Pair", Btn::Secondary, None, None)).inner;
        clicked |= b.clicked();
        let (r, _) = child.allocate_exact_size(vec2(22.0, 16.0), Sense::hover());
        signal(&p, t, r, d.rssi);
    }
    if clicked && free {
        acts.push(Do::Pair(d.address.clone(), name.to_string()));
    }
}

/// Four bars, more of them filled for a stronger signal.
fn signal(p: &egui::Painter, t: &Theme, r: Rect, rssi: Option<i16>) {
    let n = match rssi.unwrap_or(-127) {
        s if s >= -60 => 4,
        s if s >= -70 => 3,
        s if s >= -80 => 2,
        _ => 1,
    };
    for i in 0..4 {
        let h = 4.0 + i as f32 * 4.0;
        let bar = Rect::from_min_max(pos2(r.min.x + i as f32 * 6.0, r.max.y - h), pos2(r.min.x + i as f32 * 6.0 + 4.0, r.max.y));
        p.rect_filled(bar, CornerRadius::same(1), if i < n { t.subtle } else { t.hl_med });
    }
}

fn prompt_card(ui: &mut Ui, t: &Theme, prompt: &Prompt, name: &str, pin: &mut String, acts: &mut Vec<Do>) {
    let (title, note) = match prompt {
        Prompt::Confirm(_) => (format!("Does {name} show this number?"), "Pair only when the numbers match."),
        Prompt::Show(_) => (format!("Type this number on {name}"), "Then press Enter on the device."),
        Prompt::EnterPin => (format!("Type the PIN for {name}"), "Its manual or screen has the PIN. Many older devices use 0000."),
        Prompt::EnterPasskey => (format!("Type the passkey that {name} shows"), "It is a number of up to 6 digits."),
    };
    ui.label(RichText::new(title).font(font(W::SemiBold, 14.0)).color(t.text));
    ui.add_space(4.0);
    paragraph(ui, note, t.subtle);
    ui.add_space(14.0);
    match prompt {
        Prompt::Confirm(code) | Prompt::Show(code) => {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 76.0), Sense::hover());
            ui.painter().rect_filled(r, CornerRadius::same(10), t.surface);
            let spaced = if code.len() == 6 { format!("{} {}", &code[..3], &code[3..]) } else { code.clone() };
            parts::text(ui.painter(), r.center(), Align2::CENTER_CENTER, &spaced, W::MonoMedium, 34.0, t.text);
        }
        Prompt::EnterPin | Prompt::EnterPasskey => {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
            let id = Id::unique("pair-pin");
            let hint = if *prompt == Prompt::EnterPin { "PIN" } else { "Passkey" };
            let resp = field(ui, t, r, id, pin, hint, Icon::Keyboard);
            if !resp.has_focus() && !resp.lost_focus() {
                resp.request_focus();
            }
            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !pin.trim().is_empty() {
                acts.push(Do::Answer(pin.trim().to_string()));
            }
        }
    }
    ui.add_space(16.0);
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 30.0), Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        match prompt {
            Prompt::Confirm(_) => {
                if parts::button(ui, t, "Yes, pair", Btn::Primary, Some(Icon::Check), None).clicked() {
                    acts.push(Do::Answer("yes".into()));
                }
                if parts::button(ui, t, "No", Btn::Secondary, None, None).clicked() {
                    acts.push(Do::Answer("no".into()));
                }
            }
            Prompt::Show(_) => {
                if parts::button(ui, t, "Cancel", Btn::Secondary, None, None).clicked() {
                    acts.push(Do::Cancel);
                }
            }
            Prompt::EnterPin | Prompt::EnterPasskey => {
                let ok = !pin.trim().is_empty() && (*prompt == Prompt::EnterPin || pin.trim().parse::<u32>().is_ok_and(|n| n <= 999_999));
                let b = ui.add_enabled_ui(ok, |ui| parts::button(ui, t, "Pair", Btn::Primary, Some(Icon::Check), Some("Enter"))).inner;
                if b.clicked() {
                    acts.push(Do::Answer(pin.trim().to_string()));
                }
                if parts::button(ui, t, "Cancel", Btn::Secondary, None, None).clicked() {
                    acts.push(Do::Cancel);
                }
            }
        }
    });
}

fn banner(ui: &mut Ui, t: &Theme, title: &str, detail: &str) {
    egui::Frame::NONE.fill(Theme::tint(t.love, 0.12)).corner_radius(8).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.label(RichText::new(title).font(font(W::SemiBold, 13.0)).color(t.readable(t.love, t.overlay)));
        ui.add(Label::new(RichText::new(detail).font(font(W::Medium, 12.0)).color(t.subtle)).wrap());
    });
}

fn paragraph(ui: &mut Ui, s: &str, c: Color32) {
    ui.add(Label::new(RichText::new(s).font(font(W::Medium, 12.5)).color(c)).wrap());
}
