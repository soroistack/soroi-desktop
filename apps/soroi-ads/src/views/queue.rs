//! What waits for approval, and the approved texts on their way out. One item is open at a time.

use eframe::egui::{Align, CursorIcon, Frame, Id, Layout, Margin, RichText, Sense, TextEdit, Ui, vec2};

use super::{card, note, section_head, wrapped};
use crate::app::App;
use crate::model::{Item, network_name};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(state) = app.state.clone() else {
        return note(ui, t, "Loading");
    };
    let open = app.open_item();
    for item in &state.outgoing {
        going(ui, t, app, item, state.held(item));
    }
    if state.waiting.is_empty() {
        ui.add_space(20.0);
        wrapped(ui, "Nothing to approve", W::SemiBold, 15.0, t.text);
        let text = match state.missing() {
            Some(missing) => format!("{missing}."),
            None => "New threads show here while Claude looks.".into(),
        };
        note(ui, t, &text);
        if state.missing().is_some() && parts::button(ui, t, "Open Soroi Ads", Btn::Secondary, None, None).clicked() {
            let page = if state.accounts.is_empty() { "accounts" } else { "settings" };
            crate::signin::open_url(&format!("{}/{page}", state.url));
        }
        return;
    }
    for item in &state.waiting {
        if open.as_ref() == Some(&item.id) { waiting(ui, t, app, item) } else { closed(ui, t, app, item) }
    }
}

/// The network, and the thread's place when the address shows it: "Reddit  r/hyprland".
fn place(ui: &mut Ui, t: &Theme, item: &Item) {
    let sub = item.url.as_deref().and_then(|u| u.split("/r/").nth(1)).and_then(|r| r.split('/').next());
    let detail = match sub {
        Some(sub) => format!("r/{sub}"),
        None if item.kind == "post" => "New post".into(),
        None => String::new(),
    };
    ui.horizontal(|ui| {
        ui.label(RichText::new(network_name(&item.network)).font(font(W::SemiBold, 12.0)).color(t.readable(t.foam, t.surface)));
        ui.label(RichText::new(detail).font(font(W::Medium, 12.0)).color(t.muted));
    });
}

fn closed(ui: &mut Ui, t: &Theme, app: &mut App, item: &Item) {
    let frame = card(t).inner_margin(Margin::symmetric(14, 9)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 3.0;
        place(ui, t, item);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
        parts::line(ui.painter(), r.left_center(), &item.title, W::Medium, 13.0, t.text, r.width());
    });
    let resp = ui.interact(frame.response.rect, Id::unique(("item", &item.id)), Sense::click());
    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        app.open = Some(item.id.clone());
    }
}

fn waiting(ui: &mut Ui, t: &Theme, app: &mut App, item: &Item) {
    card(t).show(ui, |ui| {
        ui.set_width(ui.available_width());
        place(ui, t, item);
        wrapped(ui, &item.title, W::SemiBold, 15.0, t.text);
        wrapped(ui, &item.why, W::Regular, 12.5, t.subtle);
        ui.add_space(2.0);
        if item.by_hand {
            let name = network_name(&item.network);
            note(ui, t, &format!("{name} does not allow text written by AI. Open the thread and answer it yourself."));
        } else {
            Frame::NONE.fill(t.overlay).corner_radius(8).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
                let text = app.text_of(item);
                let edit = TextEdit::multiline(text)
                    .id(Id::unique(("text", &item.id)))
                    .frame(Frame::NONE)
                    .font(font(W::Regular, 13.5))
                    .text_color(t.text)
                    .desired_rows(4)
                    .desired_width(f32::INFINITY);
                if ui.add(edit).changed() {
                    app.save_texts();
                }
            });
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if item.by_hand {
                if parts::button(ui, t, "I answered it", Btn::Primary, Some(Icon::Check), None).clicked() {
                    app.decide("mark-sent", &item.id);
                }
            } else {
                let full = !app.text_of(item).trim().is_empty();
                let approve = ui.add_enabled_ui(full, |ui| parts::button(ui, t, "Approve and post", Btn::Primary, None, Some("Ctrl ↵")));
                if approve.inner.clicked() {
                    app.approve(item);
                }
            }
            if let Some(url) = &item.url
                && parts::button(ui, t, "Open thread", Btn::Secondary, None, None).clicked()
            {
                app.open_page(url);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if parts::button(ui, t, "Skip", Btn::Ghost, None, None).clicked() {
                    app.decide("skip", &item.id);
                }
            });
        });
    });
}

/// An approved text: on its way, going out now, or stuck.
fn going(ui: &mut Ui, t: &Theme, app: &mut App, item: &Item, held: bool) {
    let name = network_name(&item.network);
    card(t).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let line = if item.unclear() {
            format!("Not posted on {name}")
        } else if item.status == "posting" {
            format!("Posting on {name}")
        } else if held {
            format!("Waits for the other one on {name}")
        } else {
            format!("Goes out on {name} next")
        };
        section_head(ui, t, &line, None);
        wrapped(ui, &item.title, W::Medium, 12.5, t.subtle);
        if item.unclear() {
            let why = item.error.clone().unwrap_or_else(|| "The app stopped while it was posting.".into());
            wrapped(ui, &format!("{why} Look on {name} before you try again."), W::Medium, 12.5, t.readable(t.love, t.surface));
        }
        if item.status == "posting" && !item.stopped {
            return;
        }
        ui.horizontal(|ui| {
            if item.unclear() {
                if let Some(url) = &item.url
                    && parts::button(ui, t, "Open thread", Btn::Secondary, None, None).clicked()
                {
                    app.open_page(url);
                }
                if parts::button(ui, t, "It was posted", Btn::Ghost, None, None).clicked() {
                    app.decide("mark-sent", &item.id);
                }
                if parts::button(ui, t, "Try again", Btn::Ghost, None, None).clicked() {
                    app.decide("reopen", &item.id);
                }
            } else if parts::button(ui, t, "Take back", Btn::Ghost, None, None).clicked() {
                app.decide("reopen", &item.id);
            }
        });
    });
}
