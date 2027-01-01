//! Settings: theme, Soroi Time, billing, the tray and reports. Each section is a card of rows.

use eframe::egui::{self, Align, Id, Layout, Margin, RichText, Ui};

use super::{card, field, note, row, section_head};
use crate::app::{App, Billing};
use crate::backend::Cmd;
use crate::model::{MAX_MIN_MINUTES, ROUND_STEPS, hours};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Choice, Palette, Theme, W, font};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    section(ui, t, "Appearance", |ui| {
        row(ui, t, "Theme", "System follows the desktop", |ui| theme_picker(ui, app));
    });
    section(ui, t, "Soroi Time", |ui| soroi(ui, t, app));
    section(ui, t, "Billing", |ui| billing(ui, t, app));
    let place = if cfg!(target_os = "macos") { "Menu bar" } else { "Tray" };
    section(ui, t, place, |ui| crate::autostart::settings(ui, t, app.demo));
    section(ui, t, "Reports", |ui| {
        let w = ui.available_width();
        let r = soroi_desktop_report::rows(ui, t, &mut app.settings.crash_reports, w);
        if r.toggled && !app.demo {
            app.settings.save();
        }
        if r.report {
            app.bug.open();
        }
    });
}

fn section(ui: &mut Ui, t: &Theme, name: &str, body: impl FnOnce(&mut Ui)) {
    ui.add_space(4.0);
    section_head(ui, t, name, None);
    card(t).inner_margin(Margin::symmetric(14, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        body(ui);
    });
    ui.add_space(6.0);
}

fn theme_picker(ui: &mut Ui, app: &mut App) {
    let current = match app.settings.theme {
        Choice::System => "System".to_string(),
        Choice::Fixed(p) => p.label().to_string(),
    };
    let before = app.settings.theme;
    egui::ComboBox::from_id_salt("theme").selected_text(current).width(150.0).show_ui(ui, |ui| {
        ui.selectable_value(&mut app.settings.theme, Choice::System, "System");
        for p in Palette::ALL {
            ui.selectable_value(&mut app.settings.theme, Choice::Fixed(p), p.label());
        }
    });
    if before != app.settings.theme && !app.demo {
        app.settings.save();
    }
}

fn soroi(ui: &mut Ui, t: &Theme, app: &mut App) {
    if let Some(a) = app.account.clone() {
        row(ui, t, &a.workspace, &format!("{} on {}", a.email, a.server), |ui| {
            if parts::button(ui, t, "Disconnect", Btn::Secondary, None, None).clicked() {
                app.disconnect(ui.ctx());
            }
        });
        note(ui, t, "The timer is your Soroi Time timer. The web app and the browser extension see it too.");
        ui.add_space(6.0);
        return;
    }
    if let Some(p) = &app.connect {
        let url = p.url.clone();
        row(ui, t, "Finish in the browser", "It asks you to confirm", |ui| {
            if parts::button(ui, t, "Cancel", Btn::Ghost, None, None).clicked() {
                app.connect = None;
            }
        });
        ui.hyperlink_to(RichText::new("Open the page again").font(font(W::SemiBold, 12.0)).color(t.iris), url);
        ui.add_space(6.0);
        return;
    }
    ui.add_space(4.0);
    note(ui, t, "Your hours stay on this computer. Connect to use the timer of your Soroi Time workspace instead.");
    ui.add_space(2.0);
    let mut focus = false;
    field(ui, t, Id::unique("server"), &mut app.settings.server, "Server", &mut focus);
    ui.add_space(2.0);
    if parts::button(ui, t, "Connect to Soroi", Btn::Primary, None, None).clicked() && !app.demo {
        app.settings.save();
        match crate::signin::start(&app.settings.server, ui.ctx().clone(), app.connect_tx.clone()) {
            Ok(p) => app.connect = Some(p),
            Err(e) => app.error = Some(e),
        }
    }
    ui.add_space(6.0);
}

fn billing(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(state) = app.state.clone() else {
        return;
    };
    if app.soroi {
        ui.add_space(4.0);
        note(
            ui,
            t,
            "Owners and admins set billed time and project multipliers in Soroi Time on the web. Fix times uses your own rule from the web.",
        );
        row(ui, t, "Your Fix times rule", &state.rule.text(), |_| {});
        return;
    }
    let saved = Billing {
        rule: state.rule,
        multipliers: state.projects.iter().map(|p| (p.id.clone(), p.name.clone(), p.bill_percent as f64 / 100.0)).collect(),
    };
    let form = app.billing.get_or_insert_with(|| saved.clone());
    ui.add_space(4.0);
    note(ui, t, "Billed hours count each entry at least this long. Fix times makes the entries this long too.");
    row(ui, t, "Minimum per entry", "", |ui| {
        ui.add(egui::DragValue::new(&mut form.rule.min_minutes).range(0..=MAX_MIN_MINUTES).suffix(" min"));
    });
    row(ui, t, "Round up to", "", |ui| {
        let text = |m: u32| if m == 0 { "No rounding".to_string() } else { format!("{m} min") };
        egui::ComboBox::from_id_salt("round").selected_text(text(form.rule.round_minutes)).width(120.0).show_ui(ui, |ui| {
            for step in ROUND_STEPS {
                ui.selectable_value(&mut form.rule.round_minutes, step, text(step));
            }
        });
    });
    if !form.multipliers.is_empty() {
        ui.add_space(6.0);
        ui.label(RichText::new("Billed hours per worked hour").font(font(W::SemiBold, 12.0)).color(t.subtle));
        for (_, name, value) in &mut form.multipliers {
            row(ui, t, name, "", |ui| {
                ui.add(egui::DragValue::new(value).range(0.1..=10.0).speed(0.05).fixed_decimals(2).prefix("× "));
            });
        }
    }
    let changed = *form != saved;
    let form = form.clone();
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let save = ui.add_enabled_ui(changed, |ui| parts::button(ui, t, "Save", Btn::Primary, Some(Icon::Check), None)).inner;
        if save.clicked() {
            if form.rule != saved.rule {
                app.send(Cmd::SetRule(form.rule));
            }
            for ((id, _, value), (_, _, before)) in form.multipliers.iter().zip(&saved.multipliers) {
                if value != before {
                    app.send(Cmd::SetMultiplier(id.clone(), (value * 100.0).round() as u32));
                }
            }
            app.billing = None;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let examples: Vec<String> =
                [10, 40].iter().map(|m| format!("{m} min → {}", hours(form.rule.apply(m * 60_000)))).collect();
            ui.label(RichText::new(examples.join("   ")).font(font(W::Mono, 11.0)).color(t.muted));
        });
    });
    ui.add_space(6.0);
}
