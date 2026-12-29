//! Settings: the theme, the workspace, the work of this computer, the tray and reports.

use eframe::egui::{self, Id, Margin, RichText, Ui};

use super::{card, field, note, row, section_head};
use crate::app::App;
use crate::claude;
use crate::model::network_name;
use crate::theme::parts::{self, Btn};
use crate::theme::{Choice, Palette, Theme, W, font};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    section(ui, t, "This computer", |ui| computer(ui, t, app));
    brands(ui, t, app);
    section(ui, t, "Tray", |ui| crate::autostart::settings(ui, t, app.demo));
    section(ui, t, "Soroi Posts", |ui| soroi(ui, t, app));
    section(ui, t, "Appearance", |ui| {
        row(ui, t, "Theme", "System follows the desktop", |ui| theme_picker(ui, app));
    });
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

/// Each brand has its own Rove window with its own logins.
fn brands(ui: &mut Ui, t: &Theme, app: &mut App) {
    let brands = app.state.as_ref().map(|s| s.brands.clone()).unwrap_or_default();
    if brands.is_empty() {
        return;
    }
    section(ui, t, "Brands", |ui| {
        for brand in &brands {
            let names: Vec<&str> = brand.accounts.iter().map(|(network, _)| network_name(network)).collect();
            let names = if names.is_empty() { "No accounts yet".to_string() } else { names.join(", ") };
            row(ui, t, &brand.name, &names, |ui| {
                if !brand.accounts.is_empty()
                    && parts::button(ui, t, "Sign in", Btn::Secondary, None, None)
                        .on_hover_text("Opens the brand's own Rove window. Your personal logins are not in it.")
                        .clicked()
                {
                    app.sign_in(brand);
                }
            });
        }
    });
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

fn computer(ui: &mut Ui, t: &Theme, app: &mut App) {
    row(ui, t, "Look and post", "Claude works in the Rove window of each brand", |ui| {
        if parts::switch(ui, t, app.settings.work) {
            app.set_work(!app.settings.work);
        }
    });
    row(ui, t, "Claude Code login", "Only logins that Rove is connected to", |ui| login_picker(ui, app));
    let mut daily = app.state.as_ref().and_then(|s| s.daily_at.clone());
    let before = daily.clone();
    row(ui, t, "Look every day at", "On this computer's clock", |ui| {
        egui::ComboBox::from_id_salt("daily").selected_text(daily.clone().unwrap_or("Off".into())).width(90.0).show_ui(
            ui,
            |ui| {
                ui.selectable_value(&mut daily, None, "Off");
                for hour in 6..=22 {
                    let time = format!("{hour:02}:00");
                    ui.selectable_value(&mut daily, Some(time.clone()), time);
                }
            },
        );
    });
    if daily != before {
        app.set_daily(daily);
    }
}

fn login_picker(ui: &mut Ui, app: &mut App) {
    if app.demo {
        ui.label("claude");
        return;
    }
    let logins = app.logins.get_or_insert_with(|| claude::logins().into_iter().filter(|l| l.rove.is_some()).collect());
    if logins.is_empty() {
        ui.label("None. Open rove://settings");
        return;
    }
    let current = logins.iter().find(|l| l.name == app.settings.login).unwrap_or(&logins[0]).name.clone();
    let mut picked = current.clone();
    egui::ComboBox::from_id_salt("login").selected_text(&current).width(150.0).show_ui(ui, |ui| {
        for l in logins.iter() {
            ui.selectable_value(&mut picked, l.name.clone(), format!("{} ({})", l.name, l.email));
        }
    });
    if picked != current {
        app.settings.login = picked;
        app.settings.save();
    }
}

fn soroi(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(a) = app.account.clone() else {
        ui.add_space(4.0);
        return connect(ui, t, app);
    };
    row(ui, t, &a.workspace, &format!("{} on {}", a.email, a.server), |ui| {
        if parts::button(ui, t, "Disconnect", Btn::Secondary, None, None).clicked() {
            app.disconnect();
        }
    });
    row(ui, t, "Brands and accounts", "You change them on the web", |ui| {
        if parts::button(ui, t, "Open", Btn::Secondary, None, None).clicked() {
            app.open_page(&format!("{}/settings", a.server));
        }
    });
}

/// The server and the button that connects this computer.
pub fn connect(ui: &mut Ui, t: &Theme, app: &mut App) {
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
    note(ui, t, "Server");
    let mut focus = false;
    field(ui, t, Id::unique("server"), &mut app.settings.server, "Server", &mut focus);
    ui.add_space(2.0);
    if parts::button(ui, t, "Connect", Btn::Primary, None, None).clicked() && !app.demo {
        app.settings.save();
        match crate::signin::start(&app.settings.server, ui.ctx().clone(), app.connect_tx.clone()) {
            Ok(p) => app.connect = Some(p),
            Err(e) => app.error = Some(e),
        }
    }
    ui.add_space(6.0);
}
