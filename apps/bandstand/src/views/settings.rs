use eframe::egui::{Align, Align2, CornerRadius, CursorIcon, Id, Key, Layout, Rect, ScrollArea, Sense, Ui, pos2, vec2};

use super::{at, field, heading, title};
use crate::app::{App, CLIENT_ID};
use crate::auth;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Choice, Palette, Theme, W, motion};

const W_MAX: f32 = 640.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    title(ui, t, "Settings", "Saved at once. ~/.config/bandstand/settings");
    ui.add_space(8.0);
    ScrollArea::vertical().id_salt("settings").auto_shrink([false, false]).show(ui, |ui| {
        ui.set_max_width(W_MAX.min(ui.available_width() - 8.0));
        let w = ui.available_width();
        heading(ui, t, "Spotify");
        if app.connected {
            connected(ui, t, app);
        } else {
            steps(ui, t, app);
        }

        ui.add_space(10.0);
        heading(ui, t, "Look");
        themes(ui, t, app);

        ui.add_space(10.0);
        heading(ui, t, "Reports");
        let mut crash = app.settings.crash_reports;
        let rows = soroi_desktop_report::rows(ui, t, &mut crash, w);
        if rows.toggled {
            app.settings.crash_reports = crash;
            soroi_desktop_report::set_enabled(crash);
            app.save();
        }
        if rows.report {
            app.bug.open();
        }
        ui.add_space(24.0);
    });
}

fn connected(ui: &mut Ui, t: &Theme, app: &mut App) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
    let p = ui.painter().clone();
    let who = if app.name.is_empty() { "Connected".into() } else { format!("Connected as {}", app.name) };
    parts::text(&p, pos2(r.min.x, r.center().y - 8.0), Align2::LEFT_CENTER, &who, W::SemiBold, 13.0, t.text);
    let note = "Disconnect deletes the sign-in from this computer";
    parts::text(&p, pos2(r.min.x, r.center().y + 9.0), Align2::LEFT_CENTER, note, W::Medium, 11.5, t.muted);
    let out = at(ui, r, "disconnect", Layout::right_to_left(Align::Center), |ui| {
        parts::button(ui, t, "Disconnect", Btn::Secondary, None, None)
    });
    if out.clicked() {
        app.disconnect(ui.ctx());
    }
}

/// The three steps to a client id, then the sign-in.
fn steps(ui: &mut Ui, t: &Theme, app: &mut App) {
    let w = ui.available_width();
    let intro = "Spotify gives each person their own key for an app like this. It needs Premium.";
    let (r, _) = ui.allocate_exact_size(vec2(w, 24.0), Sense::hover());
    let intro_fit = parts::fit(ui.painter(), intro, W::Medium, 12.5, w);
    parts::text(ui.painter(), r.left_center(), Align2::LEFT_CENTER, &intro_fit, W::Medium, 12.5, t.subtle);

    if step(
        ui,
        t,
        1,
        "Create an app on the Spotify dashboard",
        "Any name works. Tick Web API",
        "Open dashboard",
        Icon::Open,
    ) {
        if app.demo {
            app.toast(true, "Demo", "this opens the dashboard");
        } else {
            auth::open_url(auth::DASHBOARD);
        }
    }
    if step(ui, t, 2, "Add this redirect URI to the app", auth::REDIRECT, "Copy", Icon::Copy) {
        ui.ctx().copy_text(auth::REDIRECT.into());
        app.toast(true, "Copied", auth::REDIRECT);
    }
    let (r, _) = ui.allocate_exact_size(vec2(w, 48.0), Sense::hover());
    number(ui, t, r, 3);
    let p = ui.painter().clone();
    let x = r.min.x + 38.0;
    parts::text(&p, pos2(x, r.center().y - 8.0), Align2::LEFT_CENTER, "Paste the client ID", W::SemiBold, 13.0, t.text);
    let note = "The app's page shows it. The client secret is not needed";
    parts::text(&p, pos2(x, r.center().y + 9.0), Align2::LEFT_CENTER, note, W::Medium, 11.5, t.muted);
    let (r, _) = ui.allocate_exact_size(vec2(w, 38.0), Sense::hover());
    let f = Rect::from_min_max(pos2(x, r.min.y), pos2(r.max.x - 82.0, r.max.y));
    let mut id = std::mem::take(&mut app.client_id);
    let resp = field(ui, t, f, Id::unique(CLIENT_ID), &mut id, "Client ID", None, t.surface);
    app.client_id = id;
    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    let b = Rect::from_min_max(pos2(f.max.x + 8.0, r.min.y), r.max);
    let go = at(ui, b, "connect", Layout::right_to_left(Align::Center), |ui| {
        parts::button(ui, t, "Connect", Btn::Primary, None, None)
    });
    if go.clicked() || enter {
        app.connect(ui.ctx());
    }
    if let Some(url) = app.signing.as_ref().map(|s| s.url.clone()) {
        ui.add_space(4.0);
        let (r, _) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
        let r = Rect::from_min_max(pos2(x, r.min.y), r.max);
        let wait = "Waiting for you to agree in the browser";
        parts::text(&p, r.left_center(), Align2::LEFT_CENTER, wait, W::Medium, 12.5, t.gold);
        at(ui, r, "waiting", Layout::right_to_left(Align::Center), |ui| {
            if parts::button(ui, t, "Cancel", Btn::Secondary, None, None).clicked() {
                app.signing = None;
            }
            if parts::button(ui, t, "Copy the link", Btn::Secondary, None, None).clicked() {
                ui.ctx().copy_text(url);
            }
        });
    }
}

fn number(ui: &Ui, t: &Theme, r: Rect, n: usize) {
    let c = pos2(r.min.x + 13.0, r.center().y);
    ui.painter().circle_filled(c, 12.0, t.overlay);
    parts::text(ui.painter(), c, Align2::CENTER_CENTER, &n.to_string(), W::Bold, 12.0, t.text);
}

/// One numbered step with a button. Returns true when the button is pressed.
fn step(ui: &mut Ui, t: &Theme, n: usize, name: &str, note: &str, action: &str, ic: Icon) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
    number(ui, t, r, n);
    let p = ui.painter();
    let x = r.min.x + 38.0;
    parts::text(p, pos2(x, r.center().y - 8.0), Align2::LEFT_CENTER, name, W::SemiBold, 13.0, t.text);
    parts::text(p, pos2(x, r.center().y + 9.0), Align2::LEFT_CENTER, note, W::Medium, 11.5, t.muted);
    let layout = Layout::right_to_left(Align::Center);
    at(ui, r, ("step", n), layout, |ui| parts::button(ui, t, action, Btn::Secondary, Some(ic), None)).clicked()
}

fn themes(ui: &mut Ui, t: &Theme, app: &mut App) {
    let choices: Vec<(Choice, &str)> = std::iter::once((Choice::System, "System"))
        .chain(Palette::ALL.iter().map(|p| (Choice::Fixed(*p), p.label())))
        .collect();
    let w = ui.available_width();
    let cols = 4;
    let cw = (w - (cols - 1) as f32 * 6.0) / cols as f32;
    for chunk in choices.chunks(cols) {
        let (r, _) = ui.allocate_exact_size(vec2(w, 40.0), Sense::hover());
        for (i, (c, name)) in chunk.iter().enumerate() {
            let cell = Rect::from_min_size(pos2(r.min.x + i as f32 * (cw + 6.0), r.min.y), vec2(cw, 36.0));
            let resp = ui
                .interact(cell, ui.scope_id().with(("theme", name)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            let on = app.settings.theme == *c;
            let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
            let sel = motion::toggle(ui.ctx(), resp.id.with("on"), on);
            let p = ui.painter();
            p.rect_filled(
                cell,
                CornerRadius::same(9),
                t.surface.lerp_to_gamma(t.hl_low, hover).lerp_to_gamma(t.overlay, sel),
            );
            let sample = match c {
                Choice::Fixed(p) => p.theme(),
                Choice::System => *t,
            };
            for (j, col) in [sample.base, sample.iris, sample.foam, sample.rose].into_iter().enumerate() {
                p.circle_filled(pos2(cell.min.x + 14.0 + j as f32 * 7.0, cell.center().y), 5.0, col);
            }
            let tc = if on { t.text } else { t.subtle };
            let name = parts::fit(p, name, W::SemiBold, 12.0, cw - 52.0);
            parts::text(p, pos2(cell.min.x + 46.0, cell.center().y), Align2::LEFT_CENTER, &name, W::SemiBold, 12.0, tc);
            if resp.clicked() {
                app.set_theme(*c);
            }
        }
    }
}
