use eframe::egui::{
    Align, Align2, CornerRadius, CursorIcon, Layout, Rect, RichText, ScrollArea, Sense, Ui, pos2, vec2,
};

use super::{at, heading, segmented, title};
use crate::app::{App, Page};
use crate::settings::LOUDNESS;
use crate::sound::{self, State};
use crate::theme::parts::{self, Btn};
use crate::theme::{Choice, Palette, Theme, W, font, motion};

const W_MAX: f32 = 640.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    title(ui, t, "Settings", "Saved at once. ~/.config/jukebox/settings");
    ui.add_space(8.0);
    ScrollArea::vertical().id_salt("settings").auto_shrink([false, false]).show(ui, |ui| {
        ui.set_max_width(W_MAX.min(ui.available_width() - 8.0));
        let w = ui.available_width();
        heading(ui, t, "Spotify");
        if app.connected {
            connected(ui, t, app);
        } else {
            disconnected(ui, t, app);
        }

        let from = "Music, names and covers come from Spotify. Jukebox is not made or approved by Spotify.";
        ui.label(RichText::new(from).font(font(W::Medium, 11.5)).color(t.muted));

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
    let note = "Disconnect deletes the sign-in and your mixes from this computer";
    parts::text(&p, pos2(r.min.x, r.center().y + 9.0), Align2::LEFT_CENTER, note, W::Medium, 11.5, t.muted);
    let out = at(ui, r, "disconnect", Layout::right_to_left(Align::Center), |ui| {
        parts::button(ui, t, "Disconnect", Btn::Secondary, None, None)
    });
    if out.clicked() {
        return app.disconnect(ui.ctx());
    }

    let state = app.sound.state();
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
    let name = "Sound on this computer";
    parts::text(&p, pos2(r.min.x, r.center().y - 8.0), Align2::LEFT_CENTER, name, W::SemiBold, 13.0, t.text);
    let note = match &state {
        State::Off => "Off. Music plays on your other Spotify devices".into(),
        State::Downloading => "Downloading the player from Spotify\u{2026}".into(),
        State::Starting => "Starting\u{2026}".into(),
        State::Pairing => "Waits until you pick it in a Spotify app".into(),
        State::Ready => format!("On, as \"{}\"", sound::device_name()),
        State::Failed(why) => why.clone(),
    };
    let c = if matches!(state, State::Failed(_)) { t.love } else { t.muted };
    let short = parts::fit(&p, &note, W::Medium, 11.5, r.width() - 110.0);
    let line = parts::text(&p, pos2(r.min.x, r.center().y + 9.0), Align2::LEFT_CENTER, &short, W::Medium, 11.5, c);
    if short != note {
        ui.interact(line, ui.scope_id().with("sound-note"), Sense::hover()).on_hover_text(&note);
    }
    let ready = state == State::Ready;
    let label = if ready { "Turn off" } else { "Set up" };
    let press = at(ui, r, "sound", Layout::right_to_left(Align::Center), |ui| {
        parts::button(ui, t, label, Btn::Secondary, None, None)
    });
    if press.clicked() && ready {
        app.stop_sound();
    } else if press.clicked() {
        app.open(Page::Connect);
    }
    if ready {
        tuning(ui, t, app);
    }
}

/// How the player on this computer sounds. Each change starts it again.
fn tuning(ui: &mut Ui, t: &Theme, app: &mut App) {
    let row = |ui: &mut Ui, name: &str, note: &str, labels: &[&str], on: usize| {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
        let p = ui.painter().clone();
        parts::text(&p, pos2(r.min.x, r.center().y - 8.0), Align2::LEFT_CENTER, name, W::SemiBold, 13.0, t.text);
        let short = parts::fit(&p, note, W::Medium, 11.5, r.width() - 60.0 * labels.len() as f32 - 20.0);
        parts::text(&p, pos2(r.min.x, r.center().y + 9.0), Align2::LEFT_CENTER, &short, W::Medium, 11.5, t.muted);
        at(ui, r, name, Layout::right_to_left(Align::Center), |ui| segmented(ui, t, labels, on, t.surface))
    };
    let on = LOUDNESS.iter().position(|l| *l == app.settings.loudness).unwrap_or(0);
    let labels = ["Auto", "Quiet", "Normal", "Loud", "Off"];
    if let Some(i) = row(ui, "Same loudness", "Evens out loud and quiet songs. A change stops the music", &labels, on) {
        app.settings.loudness = LOUDNESS[i].into();
        app.retune(ui.ctx());
    }
    let on = app.settings.exclusive as usize;
    let note = "Takes the sound card for itself. Other apps stay silent";
    if let Some(i) = row(ui, "Exclusive output", note, &["Off", "On"], on) {
        app.settings.exclusive = i == 1;
        app.retune(ui.ctx());
    }
}

fn disconnected(ui: &mut Ui, t: &Theme, app: &mut App) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
    let p = ui.painter().clone();
    parts::text(&p, pos2(r.min.x, r.center().y - 8.0), Align2::LEFT_CENTER, "Not connected", W::SemiBold, 13.0, t.text);
    let note = "A short guide helps you make your own free key";
    parts::text(&p, pos2(r.min.x, r.center().y + 9.0), Align2::LEFT_CENTER, note, W::Medium, 11.5, t.muted);
    let go = at(ui, r, "connect", Layout::right_to_left(Align::Center), |ui| {
        parts::button(ui, t, "Connect", Btn::Primary, None, None)
    });
    if go.clicked() {
        app.open(Page::Connect);
    }
}

fn themes(ui: &mut Ui, t: &Theme, app: &mut App) {
    let choices: Vec<(Choice, &str)> = std::iter::once((Choice::System, "System"))
        .chain(Palette::ALL.iter().map(|p| (Choice::Fixed(*p), p.label())))
        .collect();
    let w = ui.available_width();
    let cols = if w < 560.0 { 2 } else { 4 };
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
