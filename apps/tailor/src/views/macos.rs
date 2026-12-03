use eframe::egui::{Id, Ui};

use super::keyboard::value_label;
use super::{notice, page_head, row, section};
use crate::app::{App, Page};
use crate::sys::macos::{ACCENTS, Field, Look};
use crate::theme::Theme;
use crate::theme::parts;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    match app.page {
        Page::Keyboard => keyboard(ui, t, app),
        Page::Pointer => pointer(ui, t, app),
        _ => appearance(ui, t, app),
    }
}

fn login_note(ui: &mut Ui, t: &Theme) {
    notice(ui, t, t.subtle, "macOS reads these at login. Log out and back in to feel a change.", None);
}

fn appearance(ui: &mut Ui, t: &Theme, app: &mut App) {
    page_head(ui, t, "Appearance", "Light or dark, and the accent colour of controls.");
    section(ui, t, "Mode", None);
    row(ui, t, "Appearance", "Auto follows the time of day.", |ui| {
        for (look, name) in [(Look::Light, "Light"), (Look::Dark, "Dark"), (Look::Auto, "Auto")] {
            if parts::chip(ui, t, name, app.mac.look == look).clicked() && app.mac.look != look {
                app.mac_set(Field::Look, |p| p.look = look);
            }
        }
    });
    section(ui, t, "Accent", None);
    row(ui, t, "Accent colour", "Buttons, switches and selections. Open apps pick it up when they restart.", |ui| {
        for (value, name, _) in ACCENTS {
            if parts::chip(ui, t, name, app.mac.accent == value).clicked() && app.mac.accent != value {
                app.mac_set(Field::Accent, |p| p.accent = value);
            }
        }
    });
}

fn keyboard(ui: &mut Ui, t: &Theme, app: &mut App) {
    page_head(ui, t, "Keyboard", "How fast a held key repeats, and what the top row does.");
    login_note(ui, t);
    section(ui, t, "Key repeat", None);
    row(ui, t, "Delay before repeat", "How long a key is held before it repeats.", |ui| {
        let v = parts::slider(ui, t, Id::unique("mac-delay"), 300.0, app.mac.initial_delay as f32, parts::Span(15.0, 120.0, 1.0), None);
        value_label(ui, t, &format!("{} ms", v.value as i32 * 15));
        if v.changed {
            app.mac.initial_delay = v.value as i32;
        }
        if v.released {
            app.mac_set(Field::InitialDelay, |_| {});
        }
    });
    row(ui, t, "Repeat every", "Shorter repeats faster.", |ui| {
        let v = parts::slider(ui, t, Id::unique("mac-repeat"), 300.0, app.mac.key_repeat as f32, parts::Span(2.0, 120.0, 1.0), None);
        value_label(ui, t, &format!("{} ms", v.value as i32 * 15));
        if v.changed {
            app.mac.key_repeat = v.value as i32;
        }
        if v.released {
            app.mac_set(Field::KeyRepeat, |_| {});
        }
    });
    row(ui, t, "Accent menu on hold", "Holding a letter shows its accented forms instead of repeating it.", |ui| {
        if parts::switch(ui, t, app.mac.press_and_hold).clicked() {
            app.mac_set(Field::PressAndHold, |p| p.press_and_hold = !p.press_and_hold);
        }
    });
    section(ui, t, "Top row", None);
    row(ui, t, "F1, F2 as function keys", "Press fn for brightness, volume and the other printed actions.", |ui| {
        if parts::switch(ui, t, app.mac.fn_keys).clicked() {
            app.mac_set(Field::FnKeys, |p| p.fn_keys = !p.fn_keys);
        }
    });
}

fn pointer(ui: &mut Ui, t: &Theme, app: &mut App) {
    page_head(ui, t, "Mouse and trackpad", "Pointer speed, scrolling and taps.");
    login_note(ui, t);
    section(ui, t, "Speed", None);
    row(ui, t, "Mouse speed", "Slower to the left, faster to the right.", |ui| {
        let v = parts::slider(ui, t, Id::unique("mac-mouse"), 300.0, app.mac.mouse_speed, parts::Span(0.0, 3.0, 0.125), None);
        value_label(ui, t, &format!("{:.2}", v.value));
        if v.changed {
            app.mac.mouse_speed = v.value;
        }
        if v.released {
            app.mac_set(Field::MouseSpeed, |_| {});
        }
    });
    row(ui, t, "Trackpad speed", "Slower to the left, faster to the right.", |ui| {
        let v = parts::slider(ui, t, Id::unique("mac-trackpad"), 300.0, app.mac.trackpad_speed, parts::Span(0.0, 3.0, 0.125), None);
        value_label(ui, t, &format!("{:.2}", v.value));
        if v.changed {
            app.mac.trackpad_speed = v.value;
        }
        if v.released {
            app.mac_set(Field::TrackpadSpeed, |_| {});
        }
    });
    section(ui, t, "Gestures", None);
    row(ui, t, "Natural scrolling", "Content moves with your fingers, as on a phone. macOS sets mouse and trackpad together.", |ui| {
        if parts::switch(ui, t, app.mac.natural).clicked() {
            app.mac_set(Field::Natural, |p| p.natural = !p.natural);
        }
    });
    row(ui, t, "Tap to click", "A light tap on the trackpad clicks.", |ui| {
        if parts::switch(ui, t, app.mac.tap).clicked() {
            app.mac_set(Field::Tap, |p| p.tap = !p.tap);
        }
    });
}
