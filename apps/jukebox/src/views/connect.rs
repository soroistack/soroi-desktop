use eframe::egui::{
    Align, Align2, CornerRadius, Id, Key, Layout, Margin, Rect, RichText, ScrollArea, Sense, Ui, UiBuilder, pos2, vec2,
};

use super::{at, field};
use crate::app::{App, CLIENT_ID, Page, SOUND_ID};
use crate::auth;
use crate::sound::{self, State};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font};

const COLUMN: f32 = 580.0;
/// The room for the number on the left of a step.
const INDENT: f32 = 38.0;
/// What to type in Spotify's form. The consent page shows the name and the description.
const FORM: [(&str, &str); 3] =
    [("App name", "Jukebox"), ("App description", "My music player"), ("Redirect URI", auth::REDIRECT)];

/// The guide to a client ID and the sign-in. It fills the window on the first start.
pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    ScrollArea::vertical().id_salt("connect").auto_shrink([false, false]).show(ui, |ui| {
        let area = ui.available_rect_before_wrap();
        let w = COLUMN.min(area.width() - 40.0);
        ui.add_space(((area.height() - 560.0) / 2.0).clamp(20.0, 120.0));
        let column = Rect::from_min_size(pos2(area.center().x - w / 2.0, ui.cursor().min.y), vec2(w, area.height()));
        ui.scope_builder(UiBuilder::new().max_rect(column), |ui| guide(ui, t, app));
        ui.add_space(20.0);
    });
}

fn guide(ui: &mut Ui, t: &Theme, app: &mut App) {
    ui.spacing_mut().item_spacing.y = 8.0;
    ui.label(RichText::new("Connect your Spotify").font(font(W::Bold, 26.0)).color(t.text));
    para(
        ui,
        t,
        "Spotify wants everyone to have their own free key for an app like this. You make it once, and you need Spotify Premium.",
    );
    ui.add_space(10.0);
    let sound = app.sound.state();
    if app.connected && sound == State::Ready {
        app.toast(true, "All set", "music plays on this computer now");
        return app.open(Page::Home);
    }
    let on = match (app.connected, &app.signing) {
        (true, _) if sound == State::Pairing => 4,
        (true, _) => 3,
        (false, Some(_)) => 2,
        (false, None) => app.has_key as usize,
    };
    // Enter presses the main button, unless Tab moved to another one or the person types.
    let free = ui.memory(|m| m.focused().is_none()) && !app.show_keys;
    let enter = free && ui.input(|i| i.key_pressed(Key::Enter));

    head(ui, t, 0, on, "Make your key at Spotify");
    if on == 0 {
        body(ui, "make", |ui| make(ui, t, app, enter));
    }
    head(ui, t, 1, on, "Paste the Client ID");
    if on == 1 {
        body(ui, "paste", |ui| paste(ui, t, app));
    }
    head(ui, t, 2, on, "Agree in the browser");
    if on == 2 {
        body(ui, "agree", |ui| agree(ui, t, app));
    }
    head(ui, t, 3, on, "Get the sound on this computer");
    if on == 3 {
        body(ui, "sound", |ui| player(ui, t, app, &sound));
    }
    head(ui, t, 4, on, "Pick Jukebox in a Spotify app, once");
    if on == 4 {
        body(ui, "pair", |ui| pair(ui, t));
    }

    ui.add_space(14.0);
    ui.horizontal(|ui| {
        if parts::button(ui, t, "Not now", Btn::Secondary, None, None).clicked() {
            app.skip_guide();
        }
        if app.connected {
            para(ui, t, "Then it plays on another device with Spotify open.");
        } else if cfg!(target_os = "linux") {
            para(ui, t, "Without a key it only controls the Spotify app on this computer.");
        }
    });
}

fn para(ui: &mut Ui, t: &Theme, s: &str) {
    ui.label(RichText::new(s).font(font(W::Medium, 13.0)).color(t.subtle));
}

/// The number and the name of a step. A step that is done gets a check.
fn head(ui: &mut Ui, t: &Theme, n: usize, on: usize, name: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let p = ui.painter();
    let c = pos2(r.min.x + 13.0, r.center().y);
    let (fill, ink) = if n == on { (t.iris, t.base) } else { (t.overlay, t.muted) };
    p.circle_filled(c, 13.0, fill);
    if n < on {
        parts::icon(p, c, Icon::Check, 13.0, t.foam);
    } else {
        parts::text(p, c, Align2::CENTER_CENTER, &(n + 1).to_string(), W::Bold, 12.0, ink);
    }
    let ink = if n == on { t.text } else { t.muted };
    parts::text(p, pos2(r.min.x + INDENT, c.y), Align2::LEFT_CENTER, name, W::SemiBold, 15.0, ink);
}

fn body(ui: &mut Ui, salt: &str, f: impl FnOnce(&mut Ui)) {
    eframe::egui::Frame::NONE.inner_margin(Margin { left: INDENT as i8, right: 0, top: 0, bottom: 12 }).show(
        ui,
        |ui| {
            ui.push_id(salt, f);
        },
    );
}

fn make(ui: &mut Ui, t: &Theme, app: &mut App, enter: bool) {
    para(ui, t, "Log in there with your Premium account, press Create app, and copy these into the form:");
    for (name, value) in FORM {
        copy_row(ui, t, app, name, value);
    }
    para(ui, t, "Agree to the terms and press Save. If the form asks which API you use, tick Web API.");
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let opened = app.opened_dashboard;
        let key = |main: bool| if main { (Btn::Primary, Some("Enter")) } else { (Btn::Secondary, None) };
        let ((open, open_key), (next, next_key)) = (key(!opened), key(opened));
        let open = parts::button(ui, t, "Open Spotify's page", open, Some(Icon::Open), open_key).clicked();
        let next = parts::button(ui, t, "I saved it, next", next, None, next_key).clicked();
        if open || enter && !opened {
            app.open_dashboard();
        } else if next || enter {
            (app.has_key, app.focus_query) = (true, true);
        }
    });
}

/// A value for Spotify's form with its copy button.
fn copy_row(ui: &mut Ui, t: &Theme, app: &mut App, name: &str, value: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(r, CornerRadius::same(8), t.surface);
    parts::text(&p, pos2(r.min.x + 12.0, r.center().y), Align2::LEFT_CENTER, name, W::Medium, 12.5, t.muted);
    let x = r.min.x + 122.0;
    let shown = parts::fit(&p, value, W::MonoMedium, 12.0, r.max.x - x - 66.0);
    parts::text(&p, pos2(x, r.center().y), Align2::LEFT_CENTER, &shown, W::MonoMedium, 12.0, t.text);
    let b = r.shrink2(vec2(6.0, 0.0));
    let copy = at(ui, b, name, Layout::right_to_left(Align::Center), |ui| {
        parts::button(ui, t, "Copy", Btn::Secondary, None, None)
    });
    if copy.clicked() {
        ui.ctx().copy_text(value.into());
        app.toast(true, "Copied", value);
    }
}

fn paste(ui: &mut Ui, t: &Theme, app: &mut App) {
    para(
        ui,
        t,
        "After Save, Spotify shows your app's page with the Client ID on it. The client secret is not needed, so leave it there.",
    );
    let id = Id::unique(CLIENT_ID);
    if std::mem::take(&mut app.focus_query) {
        ui.memory_mut(|m| m.request_focus(id));
    }
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::hover());
    let mut text = std::mem::take(&mut app.client_id);
    let resp = field(ui, t, r, id, &mut text, "Client ID, 32 letters and digits", None, t.surface, false);
    app.client_id = text;
    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        if parts::button(ui, t, "Connect", Btn::Primary, None, Some("Enter")).clicked() || enter {
            app.connect(ui.ctx());
        }
        if parts::button(ui, t, "Back", Btn::Secondary, None, None).clicked() {
            app.has_key = false;
        }
    });
}

fn agree(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(url) = app.signing.as_ref().map(|s| s.url.clone()) else { return };
    para(ui, t, "Your browser asks if Jukebox may use your Spotify. Press Agree there, and your music opens here.");
    ui.horizontal(|ui| {
        if parts::button(ui, t, "Open it again", Btn::Secondary, Some(Icon::Open), None).clicked() {
            auth::open_url(&url);
        }
        if parts::button(ui, t, "Copy the link", Btn::Secondary, Some(Icon::Copy), None).clicked() {
            ui.ctx().copy_text(url);
            app.toast(true, "Copied", "open it in a browser on this computer");
        }
        if parts::button(ui, t, "Back", Btn::Secondary, None, None).clicked() {
            (app.signing, app.focus_query) = (None, true);
        }
    });
    ui.add_space(6.0);
    ui.label(RichText::new("The browser shows an error?").font(font(W::SemiBold, 13.0)).color(t.text));
    para(ui, t, "Invalid client: the Client ID is not right. Go back and copy it again.");
    para(
        ui,
        t,
        "Invalid redirect URI: your app at Spotify needs exactly this address. Add it there, then open the link again.",
    );
    copy_row(ui, t, app, "Redirect URI", auth::REDIRECT);
}

/// Gets the key for Spotify's player, and starts it.
fn player(ui: &mut Ui, t: &Theme, app: &mut App, state: &State) {
    para(
        ui,
        t,
        "Jukebox can run Soloist, Spotify's own player without a window. Then no other Spotify app has to be open. It needs a key too: agree to the terms on Spotify's page, make the key, and paste it here.",
    );
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::hover());
    let mut text = std::mem::take(&mut app.sound_key);
    let resp = field(ui, t, r, Id::unique(SOUND_ID), &mut text, "Soloist API key", None, t.surface, true);
    app.sound_key = text;
    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    ui.add_space(4.0);
    let busy = matches!(state, State::Downloading | State::Starting);
    ui.horizontal(|ui| {
        if parts::button(ui, t, "Open Spotify's page", Btn::Secondary, Some(Icon::Open), None).clicked() {
            if app.demo {
                app.toast(true, "Demo", "this opens Spotify's page in the browser");
            } else {
                auth::open_url(sound::KEY_PAGE);
            }
        }
        let go = parts::button(ui, t, "Set up", Btn::Primary, None, Some("Enter")).clicked() || enter;
        if go && !busy {
            app.set_up_sound(ui.ctx());
        }
    });
    match state {
        State::Downloading => para(ui, t, "Downloading the player from Spotify\u{2026}"),
        State::Starting => para(ui, t, "Starting the player\u{2026}"),
        State::Failed(why) => {
            ui.label(RichText::new(why).font(font(W::Medium, 13.0)).color(t.love));
        }
        _ => para(ui, t, "Set up downloads it from Spotify (14 MB). Jukebox then keeps it up to date."),
    }
}

fn pair(ui: &mut Ui, t: &Theme) {
    let name = sound::device_name();
    para(ui, t, "Open Spotify on your phone or computer, in the same network as this computer.");
    para(ui, t, &format!("Play a song there, press the devices button, and pick \"{name}\"."));
    para(ui, t, "This is needed only once. Jukebox goes on by itself, and then you can close that app.");
}
