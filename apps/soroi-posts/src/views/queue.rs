use eframe::egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, Frame, Id, Label, Layout, Margin, RichText, ScrollArea, Sense,
    TextEdit, Ui, pos2,
    scroll_area::ScrollBarVisibility,
    text::{LayoutJob, TextFormat, TextWrapping},
    vec2,
};

use super::{note, problem, wrapped};
use crate::app::{App, Phase, text_id};
use crate::icon;
use crate::model::{Item, State, network_name};
use crate::theme::parts::{self, Btn};
use crate::theme::{Theme, W, font, motion};

const TILE: f32 = 40.0;
const ACTIONS: f32 = 46.0;
const TEXT: f32 = 15.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(state) = app.state.clone() else {
        return note(ui, t, "Loading");
    };
    let Some(item) = app.selected() else {
        return empty(ui, t, app, &state);
    };
    let phase = app.phase(&item);
    strip(ui, t, app, &state, &item);
    ui.add_space(12.0);
    clamped(ui, &item.title, W::Bold, 23.0, t.text);
    clamped(ui, &item.why, W::Regular, 14.0, t.subtle);
    match (phase, &item.error) {
        (Phase::Unclear, error) => {
            let why = error.as_deref().unwrap_or("The app stopped while it was posting.");
            problem(ui, t, &format!("{why} Look on {} before you try again.", network_name(&item.network)));
        }
        (_, Some(error)) => problem(ui, t, error),
        _ => {}
    }
    ui.add_space(8.0);
    let height = ui.available_height();
    reply(ui, t, app, &item, phase, height);
}

fn clamped(ui: &mut Ui, text: &str, w: W, size: f32, color: Color32) {
    let format = TextFormat { font_id: font(w, size), color, ..Default::default() };
    let mut job = LayoutJob::single_section(text.to_string(), format);
    job.wrap = TextWrapping { max_width: ui.available_width(), max_rows: 3, ..Default::default() };
    let galley = ui.painter().layout_job(job);
    let cut = galley.elided;
    let label = ui.add(Label::new(galley));
    if cut {
        label.on_hover_text(text);
    }
}

fn place(item: &Item) -> String {
    match item.url.split_once("/r/").and_then(|(_, rest)| rest.split('/').next()) {
        Some(name) if item.network == "reddit" => format!("{} in r/{name}", item.brand),
        _ => format!("{} on {}", item.brand, network_name(&item.network)),
    }
}

fn strip(ui: &mut Ui, t: &Theme, app: &mut App, state: &State, selected: &Item) {
    let scroll = std::mem::take(&mut app.scroll);
    let bars = ScrollBarVisibility::AlwaysHidden;
    ScrollArea::horizontal().id_salt("strip").scroll_bar_visibility(bars).max_height(TILE).show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.horizontal(|ui| {
            for item in state.queue() {
                let on = item.id == selected.id;
                let k = motion::toggle(ui.ctx(), Id::unique(("tile", &item.id)), on);
                let place = place(item);
                let words = parts::text_size(ui.painter(), &place, W::SemiBold, 13.0).x + 6.0;
                let (rect, resp) = ui.allocate_exact_size(vec2(TILE + words * k, TILE), Sense::click());
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
                let color = app.brand_color(t, &item.brand);
                let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
                let quiet = Theme::tint(color, 0.14 + 0.1 * hover);
                p.rect_filled(rect, CornerRadius::same(11), quiet.lerp_to_gamma(color, k));
                let ink = t.readable(color, t.surface).lerp_to_gamma(parts::ink(color), k);
                let mark = pos2(rect.min.x + TILE / 2.0, rect.center().y);
                icon::network(&p, &item.network, mark, 19.0, ink);
                if k > 0.0 {
                    let at = pos2(rect.min.x + TILE - 4.0, mark.y);
                    parts::text(&p, at, Align2::LEFT_CENTER, &place, W::SemiBold, 13.0, ink.gamma_multiply(k));
                }
                if on && scroll {
                    resp.scroll_to_me(None);
                }
                if resp.clicked() {
                    app.open = Some(item.id.clone());
                }
                resp.on_hover_text(&item.title);
            }
        });
    });
}

fn reply(ui: &mut Ui, t: &Theme, app: &mut App, item: &Item, phase: Phase, height: f32) {
    let color = app.brand_color(t, &item.brand);
    let ink = t.text;
    let sheet = super::sheet(t, color);
    let fill = parts::fade(ui.ctx(), Id::unique("reply"), sheet);
    let editing = ui.memory(|m| m.has_focus(text_id(&item.id)));
    let now = match phase {
        Phase::Ready => "is ready in Rove",
        Phase::Posting => "is posting",
        Phase::Next => "opens next in Rove",
        Phase::Paused => "is not open in Rove",
        Phase::Unclear => "may have posted it",
        _ => "answers",
    };
    Frame::NONE.fill(fill).corner_radius(14).inner_margin(Margin::same(16)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let bottom = ui.cursor().top() + height - 32.0;
        let visuals = ui.visuals_mut();
        visuals.text_cursor.stroke.color = ink;
        visuals.selection.bg_fill = ink.gamma_multiply(0.2);
        visuals.selection.stroke.color = ink;
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 26.0), Layout::right_to_left(Align::Center), |ui| {
            if phase != Phase::Posting {
                let (label, key) = if editing { ("Done", "Esc") } else { ("Edit", "E") };
                if parts::ink_button(ui, ink, label, key, 26.0).clicked() && !editing {
                    app.change_text(item);
                }
                if (phase == Phase::Ready || item.error.is_some() && phase != Phase::Unclear)
                    && parts::ink_button(ui, ink, "It was posted", "", 26.0).clicked()
                {
                    app.decide("mark-sent", &item.id);
                }
            }
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
            let p = ui.painter();
            let name = parts::line(
                p,
                rect.left_center(),
                &item.handle,
                W::Bold,
                14.0,
                t.readable(color, sheet),
                rect.width() * 0.6,
            );
            let at = name.right_center() + vec2(6.0, 0.0);
            parts::line(p, at, now, W::Medium, 13.0, t.subtle, rect.max.x - at.x);
        });
        ui.add_space(4.0);
        let room = bottom - ACTIONS - 12.0 - ui.cursor().top();
        ScrollArea::vertical().id_salt(&item.id).max_height(room).auto_shrink([false, false]).show(ui, |ui| {
            if phase == Phase::Waiting {
                let line = ui.fonts_mut(|f| f.row_height(&font(W::Regular, TEXT)));
                let rows = (room / line).floor().max(1.0) as usize;
                let edit = TextEdit::multiline(app.text_of(item))
                    .id(text_id(&item.id))
                    .frame(Frame::NONE)
                    .font(font(W::Regular, TEXT))
                    .text_color(ink)
                    .desired_rows(rows)
                    .desired_width(f32::INFINITY);
                let resp = ui.add(edit);
                if app.edit.take_if(|id| *id == item.id).is_some() {
                    resp.request_focus();
                }
                if resp.changed() {
                    app.save_texts();
                }
            } else {
                let text = RichText::new(item.text.as_deref().unwrap_or_default());
                ui.add(Label::new(text.font(font(W::Regular, TEXT)).color(ink)).wrap());
            }
        });
        ui.add_space(4.0);
        actions(ui, app, item, phase, color, ink);
    });
}

fn actions(ui: &mut Ui, app: &mut App, item: &Item, phase: Phase, color: Color32, ink: Color32) {
    let network = network_name(&item.network);
    ui.allocate_ui_with_layout(vec2(ui.available_width(), ACTIONS), Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if phase != Phase::Posting {
            if parts::ink_button(ui, ink, "Skip", "S", ACTIONS).clicked() {
                app.decide("skip", &item.id);
            }
            if parts::ink_button(ui, ink, "Open", "O", ACTIONS).clicked() {
                app.open_item(item);
            }
            ui.add_space(4.0);
        }
        let width = ui.available_width();
        match phase {
            Phase::Waiting | Phase::Paused => {
                let full = phase != Phase::Waiting || !app.text_of(item).trim().is_empty();
                let label = format!("Fill in on {network}");
                let button = ui.add_enabled_ui(full, |ui| parts::wide_button(ui, color, &label, "↵", width));
                if button.inner.clicked() {
                    app.enter(item);
                }
            }
            Phase::Ready => {
                if parts::wide_button(ui, color, &format!("Post as {}", item.handle), "↵", width).clicked() {
                    app.enter(item);
                }
            }
            Phase::Unclear => {
                if parts::wide_button(ui, color, "It was posted", "", width).clicked() {
                    app.decide("mark-sent", &item.id);
                }
            }
            Phase::Next => parts::wide_progress(ui, ink, "Opens next", width),
            Phase::Filling => parts::wide_progress(ui, ink, &format!("Filling in on {network}"), width),
            Phase::Posting => parts::wide_progress(ui, ink, &format!("Posting on {network}"), width),
        }
    });
}

fn empty(ui: &mut Ui, t: &Theme, app: &mut App, state: &State) {
    ui.add_space(20.0);
    wrapped(ui, "Nothing to answer", W::Bold, 23.0, t.text);
    if let Some(missing) = state.missing() {
        wrapped(ui, &format!("{missing}."), W::Regular, 14.0, t.subtle);
        ui.add_space(8.0);
        if parts::button(ui, t, "Open Soroi Posts", Btn::Secondary, None, None).clicked() {
            app.open_page(&format!("{}/settings", state.url));
        }
        return;
    }
    wrapped(ui, "Claude looks for threads for these brands. What it finds shows here.", W::Regular, 14.0, t.subtle);
    ui.add_space(14.0);
    for brand in &state.brands {
        super::brand_block(ui, t, app.brand_color(t, &brand.name), brand);
    }
}
