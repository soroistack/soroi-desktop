use eframe::egui::{Id, Ui};

use super::keyboard::{force_save, set_input, value_label};
use super::{notice, page_head, row, section};
use crate::app::App;
use crate::theme::Theme;
use crate::theme::parts;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    page_head(ui, t, "Mouse and touchpad", "Pointer speed, scrolling and taps. Changes apply at once.");
    let Some(s) = app.snap.clone() else { return };
    let i = s.input.clone();

    section(ui, t, "Pointer", None);
    row(ui, t, "Speed", "Slower to the left, faster to the right. The middle is the device's own speed.", |ui| {
        let v = parts::slider(ui, t, Id::unique("sensitivity"), 300.0, i.sensitivity as f32, parts::Span(-1.0, 1.0, 0.05), None);
        value_label(ui, t, &format!("{:+.2}", v.value));
        if v.changed
            && let Some(x) = &mut app.snap
        {
            x.input.sensitivity = v.value as f64;
        }
        if v.released {
            force_save(app);
        }
    });
    row(ui, t, "Acceleration", "Adaptive moves further on fast moves. Flat keeps the same speed, as many players like.", |ui| {
        let flat = i.accel_profile == "flat";
        if parts::chip(ui, t, "Adaptive", !flat).clicked() && flat {
            set_input(app, |x| x.accel_profile = "adaptive".into());
        }
        if parts::chip(ui, t, "Flat", flat).clicked() && !flat {
            set_input(app, |x| x.accel_profile = "flat".into());
        }
    });
    row(ui, t, "Natural scrolling", "For mice: content moves the way the wheel turns.", |ui| {
        if parts::switch(ui, t, i.natural_scroll).clicked() {
            set_input(app, |x| x.natural_scroll = !x.natural_scroll);
        }
    });

    section(ui, t, "Touchpad", None);
    if !s.touchpad {
        notice(ui, t, t.subtle, "No touchpad found. These settings apply when one is plugged in.", None);
    }
    row(ui, t, "Tap to click", "A light tap clicks. Two fingers right-click.", |ui| {
        if parts::switch(ui, t, i.tap_to_click).clicked() {
            set_input(app, |x| x.tap_to_click = !x.tap_to_click);
        }
    });
    row(ui, t, "Natural scrolling", "Content moves with your fingers, as on a phone.", |ui| {
        if parts::switch(ui, t, i.tp_natural_scroll).clicked() {
            set_input(app, |x| x.tp_natural_scroll = !x.tp_natural_scroll);
        }
    });
    row(ui, t, "Ignore while typing", "Stops a palm on the touchpad from moving the pointer.", |ui| {
        if parts::switch(ui, t, i.disable_while_typing).clicked() {
            set_input(app, |x| x.disable_while_typing = !x.disable_while_typing);
        }
    });
    row(ui, t, "Scroll speed", "How far one swipe scrolls.", |ui| {
        let v = parts::slider(ui, t, Id::unique("tp-scroll"), 300.0, i.tp_scroll_factor as f32, parts::Span(0.2, 3.0, 0.1), None);
        value_label(ui, t, &format!("{:.1}x", v.value));
        if v.changed
            && let Some(x) = &mut app.snap
        {
            x.input.tp_scroll_factor = v.value as f64;
        }
        if v.released {
            force_save(app);
        }
    });
}
