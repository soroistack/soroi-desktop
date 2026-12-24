use eframe::egui::{Align, Align2, CornerRadius, Id, Layout, Rect, Sense, Ui, pos2, vec2};

use super::{field, field_fill};
use crate::actions::Act;
use crate::app::App;
use crate::ask::PickFor;
use crate::format::count;
use crate::keys::SEARCH_ID;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W};

/// Below this width there is no room for a search field next to the buttons.
const TIGHT: f32 = 420.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let branch = app.repo.as_ref().and_then(|r| r.state.current());
    let (ahead, behind) = branch.map_or((0, 0), |b| (b.ahead, b.behind));
    let area = ui.max_rect();
    let tight = area.width() < TIGHT;
    let searching = app.focus_search || app.search.on() || ui.memory(|m| m.has_focus(Id::unique(SEARCH_ID)));
    if tight && searching {
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| search(ui, t, app, area.width()));
        return busy(ui, t, app, area);
    }
    // In a small window the buttons are icons only, so the search field keeps its place.
    let word = |w: &'static str| if area.width() < 700.0 { "" } else { w };
    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if parts::tool(ui, t, Icon::Refresh, word("Fetch"), 0).on_hover_text("Fetch every remote (F)").clicked() {
            app.run(Act::Fetch);
        }
        if parts::tool(ui, t, Icon::Down, word("Pull"), behind).on_hover_text("Pull into this branch (P)").clicked() {
            app.pull();
        }
        if parts::tool(ui, t, Icon::Up, word("Push"), ahead).on_hover_text("Push this branch (Shift P)").clicked() {
            app.push();
        }
        if parts::tool(ui, t, Icon::Branch, word("Branch"), 0).on_hover_text("New branch here (B)").clicked()
            && let Some(sha) = app
                .selected_commit()
                .map(|c| c.sha.clone())
                .or_else(|| app.repo.as_ref().and_then(|r| r.state.head.clone()))
        {
            app.ask_branch(&sha);
        }
        if parts::tool(ui, t, Icon::Check, word("Check out"), 0).on_hover_text("Check out a branch (O)").clicked() {
            app.ask_pick(PickFor::Checkout);
        }
        if parts::tool(ui, t, Icon::Stash, word("Stash"), 0).on_hover_text("Put the changes aside (S)").clicked() {
            app.ask_stash();
        }
        let left = ui.cursor().min.x;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let gear = parts::icon_button(ui, t, Icon::Gear, 30.0).on_hover_text("Settings");
            app.theme_button = gear.rect;
            if gear.clicked() {
                app.theme_menu = !app.theme_menu;
            }
            if tight {
                app.focus_search |= parts::icon_button(ui, t, Icon::Search, 30.0).on_hover_text("Search (/)").clicked();
                return;
            }
            ui.add_space(6.0);
            let room = ui.cursor().max.x - left - 12.0;
            search(ui, t, app, room.min(300.0));
        });
    });
    busy(ui, t, app, area);
}

fn search(ui: &mut Ui, t: &Theme, app: &mut App, width: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
    let id = Id::unique(SEARCH_ID);
    let p = ui.painter().clone();
    let hits = if app.search.on() { hits_word(app) } else { String::new() };
    let mut text = r;
    if !hits.is_empty() {
        // The count sits in the field, and the typed text ends before it.
        p.rect_filled(r, CornerRadius::same(8), field_fill(ui, t, id));
        text.max.x -= parts::text_size(&p, &hits, W::MonoMedium, 11.0).x + 8.0;
    }
    let resp = field(ui, t, text, id, &mut app.search.query, "Search", Some(Icon::Search));
    parts::text(&p, pos2(r.max.x - 11.0, r.center().y), Align2::RIGHT_CENTER, &hits, W::MonoMedium, 11.0, t.subtle);
    if resp.changed() {
        app.query_changed();
    }
    if std::mem::take(&mut app.focus_search) {
        resp.request_focus();
    }
    if !resp.has_focus() && app.search.query.is_empty() {
        let ks = parts::kbd_size(&p, "/");
        parts::kbd(&p, t, pos2(r.max.x - ks.x - 8.0, r.center().y), "/");
    }
}

/// "3 of 41", or "41+" while older commits still load.
fn hits_word(app: &App) -> String {
    let Some(r) = &app.repo else { return String::new() };
    let hits = &app.search.hits;
    let row = app.sel.as_ref().and_then(|s| r.row_of(s));
    let at = row.and_then(|row| hits.binary_search(&row.checked_sub(r.wip as usize)?).ok());
    let more = if r.done { "" } else { "+" };
    match (at, hits.len()) {
        (_, 0) if r.done => "None".into(),
        (Some(i), n) => format!("{} of {n}{more}", i + 1),
        (None, n) => format!("{n}{more}"),
    }
}

/// What git does now, under the toolbar. A fetch, pull or push can be stopped.
fn busy(ui: &mut Ui, t: &Theme, app: &mut App, area: Rect) {
    let Some(b) = &app.busy else { return };
    let (label, can_stop) = (b.label, b.can_stop);
    // Staging takes a few milliseconds. It must not flash.
    let id = Id::unique("busy-since");
    let now = ui.input(|i| i.time);
    let (since, frame) = ui.data(|d| d.get_temp::<(f64, f64)>(id)).unwrap_or((now, now));
    let since = if now - frame > 0.5 { now } else { since };
    ui.data_mut(|d| d.insert_temp(id, (since, now)));
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    if now - since < 0.25 {
        return;
    }
    let w = 34.0 + parts::text_size(ui.painter(), label, W::SemiBold, 12.5).x + if can_stop { 82.0 } else { 14.0 };
    let r = Rect::from_center_size(pos2(area.center().x, area.max.y + 24.0), vec2(w, 36.0));
    eframe::egui::Area::new(Id::unique("busy")).fixed_pos(r.min).show(ui.ctx(), |ui| {
        let (r, _) = ui.allocate_exact_size(r.size(), Sense::hover());
        let p = ui.painter().clone();
        p.add(t.shadow_sm().as_shape(r, 10));
        p.rect_filled(r, 10, t.overlay);
        parts::spinner(&p, t, pos2(r.min.x + 18.0, r.center().y), 6.0, now as f32);
        let at = pos2(r.min.x + 34.0, r.center().y);
        parts::text(&p, at, Align2::LEFT_CENTER, label, W::SemiBold, 12.5, t.text);
        if can_stop {
            let b = Rect::from_min_max(pos2(r.max.x - 58.0, r.min.y + 4.0), r.max);
            if super::at(ui, b, "stop", |ui| parts::button(ui, t, "Stop", Btn::Secondary, None, None)).clicked() {
                app.stop();
            }
        }
    });
}

/// "3 files" for the row of uncommitted changes.
pub fn files_word(n: usize) -> String {
    count(n, "file")
}
