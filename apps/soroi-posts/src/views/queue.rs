//! The queue: replies on their way out, then the ones that wait. One item is selected and shows its text.

use eframe::egui::{CursorIcon, Frame, Id, Image, Margin, Response, RichText, Sense, TextEdit, Ui, vec2};

use super::{card, note, problem, wrapped};
use crate::app::{App, Phase, text_id};
use crate::model::{Item, network_name};
use crate::theme::parts::{self, Btn};
use crate::theme::{Theme, W, font};

const PICTURE: f32 = 180.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(state) = app.state.clone() else {
        return note(ui, t, "Loading");
    };
    let selected = app.selected();
    let Some(selected) = selected else {
        ui.add_space(20.0);
        wrapped(ui, "Nothing to go through", W::SemiBold, 15.0, t.text);
        let text = match state.missing() {
            Some(missing) => format!("{missing}."),
            None => "Posts you publish on the web and threads Claude finds show here.".into(),
        };
        note(ui, t, &text);
        if state.missing().is_some() && parts::button(ui, t, "Open Soroi Posts", Btn::Secondary, None, None).clicked() {
            crate::signin::open_url(&format!("{}/settings", state.url));
        }
        return;
    };
    for item in state.queue() {
        let on = item.id == selected.id;
        let resp = if on { opened(ui, t, app, item) } else { closed(ui, t, app, item) };
        if on && std::mem::take(&mut app.scroll) {
            resp.scroll_to_me(None);
        }
    }
}

/// The network and the thread's place when the address shows it, like "Reddit  r/hyprland", then what happens now.
fn place(ui: &mut Ui, t: &Theme, item: &Item, phase: Phase) {
    let sub = item.url.as_deref().and_then(|u| u.split("/r/").nth(1)).and_then(|r| r.split('/').next());
    let detail = match sub {
        Some(sub) => format!("r/{sub}"),
        None if item.kind == "post" => item.handle.clone().unwrap_or("New post".into()),
        None => String::new(),
    };
    let (now, color) = match phase {
        Phase::Waiting if item.error.is_some() => ("Not posted", t.love),
        Phase::Waiting => ("", t.muted),
        Phase::Paused => ("Not open in Rove", t.muted),
        Phase::Next => ("Opens next", t.muted),
        Phase::Filling => ("Filling in", t.iris),
        Phase::Ready => ("Ready in Rove", t.foam),
        Phase::Posting => ("Posting", t.iris),
        Phase::Unclear => ("May not be posted", t.love),
    };
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(network_name(&item.network))
                .font(font(W::SemiBold, 12.0))
                .color(t.readable(t.foam, t.surface)),
        );
        ui.label(RichText::new(detail).font(font(W::Medium, 12.0)).color(t.muted));
        ui.label(RichText::new(now).font(font(W::SemiBold, 12.0)).color(t.readable(color, t.surface)));
    });
}

fn closed(ui: &mut Ui, t: &Theme, app: &mut App, item: &Item) -> Response {
    let frame = card(t).inner_margin(Margin::symmetric(14, 9)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 3.0;
        place(ui, t, item, app.phase(item));
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
        parts::line(ui.painter(), r.left_center(), &item.title, W::Medium, 13.0, t.text, r.width());
    });
    let resp = ui.interact(frame.response.rect, Id::unique(("item", &item.id)), Sense::click());
    if resp.clone().on_hover_cursor(CursorIcon::PointingHand).clicked() {
        app.open = Some(item.id.clone());
    }
    resp
}

fn opened(ui: &mut Ui, t: &Theme, app: &mut App, item: &Item) -> Response {
    let phase = app.phase(item);
    let frame = card(t).show(ui, |ui| {
        ui.set_width(ui.available_width());
        place(ui, t, item, phase);
        wrapped(ui, &item.title, W::SemiBold, 15.0, t.text);
        wrapped(ui, &item.why, W::Regular, 12.5, t.subtle);
        ui.add_space(2.0);
        if let Some(picture) = item.picture.as_ref().and_then(|id| app.picture(ui.ctx(), id)) {
            ui.add(Image::new(&picture).max_height(PICTURE).corner_radius(8));
        }
        if phase == Phase::Waiting {
            Frame::NONE.fill(t.overlay).corner_radius(8).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
                let edit = TextEdit::multiline(app.text_of(item))
                    .id(text_id(&item.id))
                    .frame(Frame::NONE)
                    .font(font(W::Regular, 13.5))
                    .text_color(t.text)
                    .desired_rows(4)
                    .desired_width(f32::INFINITY);
                let resp = ui.add(edit);
                if app.edit.take_if(|id| *id == item.id).is_some() {
                    resp.request_focus();
                }
                if resp.changed() {
                    app.save_texts();
                }
            });
        } else {
            wrapped(ui, item.text.as_deref().unwrap_or_default(), W::Regular, 13.5, t.text);
        }
        match (phase, &item.error) {
            (Phase::Unclear, error) => {
                let why = error.as_deref().unwrap_or("The app stopped while it was posting.");
                problem(ui, t, &format!("{why} Look on {} before you try again.", network_name(&item.network)));
            }
            (_, Some(error)) => problem(ui, t, error),
            _ => {}
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| buttons(ui, t, app, item, phase));
    });
    frame.response
}

fn buttons(ui: &mut Ui, t: &Theme, app: &mut App, item: &Item, phase: Phase) {
    if phase == Phase::Posting {
        return;
    }
    let enter = match phase {
        Phase::Waiting | Phase::Paused => Some("Fill in"),
        Phase::Ready => Some("Post"),
        _ => None,
    };
    if let Some(label) = enter {
        let full = phase != Phase::Waiting || !app.text_of(item).trim().is_empty();
        let button = ui.add_enabled_ui(full, |ui| parts::button(ui, t, label, Btn::Primary, None, Some("↵")));
        if button.inner.clicked() {
            app.enter(item);
        }
    }
    // The text may have gone out: from the person's own click in Rove, or before something failed.
    if (matches!(phase, Phase::Ready | Phase::Unclear) || item.error.is_some())
        && parts::button(ui, t, "It was posted", Btn::Ghost, None, None).clicked()
    {
        app.decide("mark-sent", &item.id);
    }
    if parts::button(ui, t, "Edit", Btn::Ghost, None, Some("E")).clicked() {
        app.change_text(item);
    }
    if let Some(url) = &item.url
        && parts::button(ui, t, "Open", Btn::Ghost, None, Some("O")).clicked()
    {
        app.open_page(url);
    }
    if parts::button(ui, t, "Skip", Btn::Ghost, None, Some("S")).clicked() {
        app.decide("skip", &item.id);
    }
}
