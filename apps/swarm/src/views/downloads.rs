use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Id, Key, Layout, Margin, Order, Rect, ScrollArea, Sense, Ui, UiBuilder,
    pos2, vec2,
};

use super::{detail, field, segmented, title};
use crate::app::{App, Filter, LINK_ID, Page};
use crate::fmt;
use crate::model::{State, Torrent};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, motion};

const ROW_H: f32 = 66.0;
const DETAIL_W: f32 = 360.0;

pub fn state_color(t: &Theme, s: State) -> Color32 {
    match s {
        State::Checking => t.gold,
        State::Downloading => t.iris,
        State::Seeding | State::Done => t.foam,
        State::Paused => t.muted,
        State::Error | State::Missing => t.love,
    }
}

/// "Downloading · 2.6 of 4.1 GB · 12 min left"
pub fn status_line(x: &Torrent) -> String {
    let mut parts = vec![x.state.label().to_string()];
    match x.state {
        State::Error => parts.push(x.error.clone().unwrap_or_default()),
        State::Missing => {
            let deleted = x.files.iter().filter(|f| f.missing).count();
            let chosen = x.files.iter().filter(|f| f.selected).count();
            if deleted < chosen {
                parts.push(format!("{deleted} of {chosen}"));
            }
            parts.push(fmt::size(x.total));
        }
        State::Seeding | State::Done => {
            parts.push(fmt::size(x.total));
            if x.total > 0 {
                parts.push(format!("ratio {:.2}", x.uploaded as f64 / x.total as f64));
            }
        }
        _ => {
            parts.push(format!("{} of {}", fmt::size(x.done), fmt::size(x.total)));
            if let Some(eta) = x.eta() {
                parts.push(format!("{} left", fmt::eta(eta)));
            }
        }
    }
    parts.join(" \u{b7} ")
}

/// What Space and the button of a stopped torrent do.
pub fn resume_label(x: &Torrent) -> &'static str {
    if x.state == State::Missing { "Download again" } else { "Resume" }
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let n = app.snap.torrents.len();
    let busy = app.snap.torrents.iter().filter(|x| x.state == State::Downloading).count();
    let sub = match (n, busy) {
        // The icon rail has no room for the error.
        _ if super::compact(ui) && app.snap.error.is_some() => {
            format!("Torrents are off: {}", app.snap.error.as_deref().unwrap_or_default())
        }
        (0, _) => "Magnet links, torrent files and streams".to_string(),
        (_, 0) => format!("{n} torrent{}", if n == 1 { "" } else { "s" }),
        _ => format!("{busy} downloading \u{b7} {}", fmt::speed(app.snap.down)),
    };
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 48.0), Layout::left_to_right(Align::Min), |ui| {
        if super::compact(ui) {
            ui.spacing_mut().item_spacing.x = 0.0;
        }
        let room = ui.available_width() - 220.0;
        let sub = parts::fit(ui.painter(), &sub, W::Medium, 12.5, room);
        title(ui, t, "Downloads", &sub);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let labels: Vec<&str> = Filter::ALL.iter().map(|f| f.label()).collect();
            let on = Filter::ALL.iter().position(|f| *f == app.filter).unwrap_or(0);
            if let Some(i) = segmented(ui, t, &labels, on, t.surface) {
                app.filter = Filter::ALL[i];
            }
        });
    });
    ui.add_space(14.0);
    add_bar(ui, t, app);
    ui.add_space(16.0);

    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    let wide = rect.width() > 820.0;
    let show_detail = wide && app.selected_torrent().is_some();
    let list =
        if show_detail { Rect::from_min_max(rect.min, pos2(rect.max.x - DETAIL_W - 16.0, rect.max.y)) } else { rect };
    ui.scope_builder(UiBuilder::new().max_rect(list), |ui| rows(ui, t, app));
    if show_detail {
        let r = Rect::from_min_max(pos2(rect.max.x - DETAIL_W, rect.min.y), rect.max);
        ui.painter().rect_filled(r, CornerRadius::same(14), t.surface);
        ui.scope_builder(UiBuilder::new().max_rect(r.shrink(18.0)), |ui| detail::show(ui, t, app));
    }
    confirm(ui.ctx(), t, app);
}

fn add_bar(ui: &mut Ui, t: &Theme, app: &mut App) {
    let id = Id::unique(LINK_ID);
    if std::mem::take(&mut app.focus_link) {
        ui.memory_mut(|m| m.request_focus(id));
    }
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    let btn = Rect::from_min_max(pos2(bar.max.x - 90.0, bar.min.y), bar.max);
    let fr = Rect::from_min_max(bar.min, pos2(btn.min.x - 8.0, bar.max.y));
    let mut link = std::mem::take(&mut app.link);
    let resp =
        field(ui, t, fr, id, &mut link, "Paste a magnet link or a torrent URL  (Ctrl L)", Some(Icon::Link), t.surface);
    let layout = Layout::right_to_left(Align::Center);
    let add = super::at(ui, btn, "add", layout, |ui| parts::button(ui, t, "Add", Btn::Primary, Some(Icon::Plus), None));
    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    if (add.clicked() || enter) && !link.trim().is_empty() {
        app.add(&link.clone(), false);
        link.clear();
    } else if add.clicked() {
        ui.memory_mut(|m| m.request_focus(id));
    }
    app.link = link;
}

fn rows(ui: &mut Ui, t: &Theme, app: &mut App) {
    let pending = app.snap.pending.clone();
    let visible: Vec<Torrent> = app.visible().into_iter().cloned().collect();
    if visible.is_empty() && pending.is_empty() {
        return empty(ui, t, app);
    }
    ScrollArea::vertical().id_salt("list").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        for p in &pending {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
            let painter = ui.painter().clone();
            painter.rect_filled(rect, CornerRadius::same(10), t.surface);
            let x = rect.min.x + 52.0;
            let name = parts::fit(&painter, &p.name, W::SemiBold, 13.5, rect.width() - 120.0);
            parts::text(&painter, pos2(x, rect.min.y + 22.0), Align2::LEFT_CENTER, &name, W::SemiBold, 13.5, t.text);
            let dots = ".".repeat((ui.input(|i| i.time) * 2.0) as usize % 4);
            let msg = format!("Getting the torrent info from peers{dots}");
            let msg = parts::fit(&painter, &msg, W::Medium, 12.0, rect.width() - 100.0);
            parts::text(&painter, pos2(x, rect.min.y + 42.0), Align2::LEFT_CENTER, &msg, W::Medium, 12.0, t.muted);
            spinner(&painter, t, pos2(rect.min.x + 26.0, rect.center().y), ui.input(|i| i.time) as f32);
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
            let b = Rect::from_center_size(pos2(rect.max.x - 26.0, rect.center().y), vec2(30.0, 30.0));
            let cancel = super::at(ui, b, ("cancel", p.key), Layout::left_to_right(Align::Center), |ui| {
                parts::icon_button(ui, t, Icon::X, None)
            });
            if cancel.on_hover_text("Stop looking").clicked() {
                app.send(crate::engine::Cmd::CancelPending(p.key));
            }
        }
        for x in &visible {
            row(ui, t, app, x);
        }
    });
}

fn spinner(p: &egui::Painter, t: &Theme, c: egui::Pos2, time: f32) {
    let n = 24;
    let start = time * 5.0;
    let pts = (0..=n).map(|i| {
        let a = start + i as f32 / n as f32 * 4.2;
        c + vec2(a.cos(), a.sin()) * 8.0
    });
    p.add(egui::Shape::line(pts.collect(), egui::Stroke::new(2.0, t.iris)));
}

fn row(ui: &mut Ui, t: &Theme, app: &mut App, x: &Torrent) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
    let on = app.selected == Some(x.id);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let sel = motion::toggle(ui.ctx(), resp.id.with("sel"), on);
    let p = ui.painter().clone();
    let fill = t.base.lerp_to_gamma(t.surface, 0.55 + 0.45 * hover).lerp_to_gamma(t.overlay, sel);
    p.rect_filled(rect, CornerRadius::same(10), fill);
    if resp.clicked() {
        app.selected = Some(x.id);
    }
    if on && std::mem::take(&mut app.reveal) {
        ui.scroll_to_rect(rect, None);
    }
    if resp.double_clicked() {
        app.play(x.id, None);
    }
    resp.context_menu(|ui| menu(ui, app, x));

    let c = state_color(t, x.state);
    let tb = Rect::from_center_size(pos2(rect.min.x + 26.0, rect.center().y), vec2(30.0, 30.0));
    let ic = match x.state {
        s if s.running() => Icon::Pause,
        State::Missing => Icon::Down,
        _ => Icon::Play,
    };
    let tip = format!("{} (Space)", if x.state.running() { "Pause" } else { resume_label(x) });
    let toggle = super::at(ui, tb, ("toggle", x.id), Layout::left_to_right(Align::Center), |ui| {
        parts::icon_button(ui, t, ic, Some(c))
    });
    if toggle.on_hover_text(tip).clicked() {
        app.toggle_pause(x.id);
    }

    let right_w = 150.0;
    let x0 = rect.min.x + 52.0;
    let name_w = rect.max.x - right_w - x0 - 16.0;
    let name = parts::fit(&p, &x.name, W::SemiBold, 13.5, name_w);
    parts::text(&p, pos2(x0, rect.min.y + 20.0), Align2::LEFT_CENTER, &name, W::SemiBold, 13.5, t.text);
    let status = parts::fit(&p, &status_line(x), W::Medium, 12.0, name_w);
    let sc = if matches!(x.state, State::Error | State::Missing) { t.love } else { t.muted };
    parts::text(&p, pos2(x0, rect.min.y + 39.0), Align2::LEFT_CENTER, &status, W::Medium, 12.0, sc);
    let bar = Rect::from_min_size(pos2(x0, rect.max.y - 14.0), vec2(rect.max.x - x0 - 16.0, 4.0));
    parts::bar(&p, t, bar, x.progress(), c);

    let rx = rect.max.x - 16.0;
    if x.state != State::Missing {
        let pct = format!("{:.0}%", (x.progress() * 100.0).floor());
        parts::text(&p, pos2(rx, rect.min.y + 20.0), Align2::RIGHT_CENTER, &pct, W::MonoMedium, 12.5, t.subtle);
    }
    let speed = match x.state {
        State::Downloading => Some((Icon::Down, x.down, t.iris)),
        State::Seeding => Some((Icon::Up, x.up, t.foam)),
        _ => None,
    };
    if let Some((ic, v, ic_c)) = speed {
        let s = fmt::speed(v);
        let r = parts::text(&p, pos2(rx, rect.min.y + 39.0), Align2::RIGHT_CENTER, &s, W::MonoMedium, 11.5, t.subtle);
        parts::icon(&p, pos2(r.min.x - 9.0, r.center().y), ic, 11.0, ic_c);
        let peers = format!("{} peers", x.peers);
        parts::text(&p, pos2(r.min.x - 24.0, r.center().y), Align2::RIGHT_CENTER, &peers, W::Medium, 11.5, t.muted);
    }
}

fn menu(ui: &mut Ui, app: &mut App, x: &Torrent) {
    let id = x.id;
    if x.state != State::Missing && x.main_media().is_some() && ui.button("Play").clicked() {
        app.play(id, None);
        ui.close();
    }
    let label = if x.state.running() { "Pause" } else { resume_label(x) };
    if ui.button(label).clicked() {
        app.toggle_pause(id);
        ui.close();
    }
    if ui.button("Open folder").clicked() {
        app.open_folder(id);
        ui.close();
    }
    if ui.button("Copy magnet link").clicked() {
        ui.ctx().copy_text(format!("magnet:?xt=urn:btih:{}&dn={}", x.hash, fmt::encode(&x.name)));
        ui.close();
    }
    if ui.button("Remove\u{2026}").clicked() {
        app.confirm_remove = Some(id);
        ui.close();
    }
}

fn empty(ui: &mut Ui, t: &Theme, app: &mut App) {
    let rect = ui.available_rect_before_wrap();
    let drop = rect;
    let hovering = ui.input(|i| !i.raw.hovered_files.is_empty());
    let p = ui.painter().clone();
    let fill = if hovering { t.overlay } else { t.surface.lerp_to_gamma(t.base, 0.35) };
    p.rect_filled(drop, CornerRadius::same(16), fill);
    let c = drop.center() - vec2(0.0, 40.0);
    let mark = Rect::from_center_size(c, vec2(64.0, 64.0));
    parts::brand(&p, t, mark);
    let head = if app.filter == Filter::All { "Nothing downloads yet" } else { "Nothing here" };
    parts::text(&p, c + vec2(0.0, 58.0), Align2::CENTER_CENTER, head, W::Bold, 17.0, t.text);
    let line = "Paste a magnet link, drop a .torrent file here, or search";
    let line = parts::fit(&p, line, W::Medium, 13.0, drop.width() - 24.0);
    parts::text(&p, c + vec2(0.0, 84.0), Align2::CENTER_CENTER, &line, W::Medium, 13.0, t.muted);
    let br = Rect::from_center_size(c + vec2(0.0, 124.0), vec2(220.0, 34.0));
    super::at(ui, br, "empty", Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let w = parts::text_size(&p, "Search", W::SemiBold, 12.0).x
            + 44.0
            + parts::text_size(&p, "Paste", W::SemiBold, 12.0).x
            + 52.0;
        ui.add_space(((220.0 - w) / 2.0).max(0.0));
        if parts::button(ui, t, "Search", Btn::Secondary, Some(Icon::Search), None).clicked() {
            app.page = Page::Search;
            app.focus_query = true;
        }
        if parts::button(ui, t, "Paste", Btn::Secondary, Some(Icon::Link), None).clicked() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste);
        }
    });
}

fn confirm(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let Some(id) = app.confirm_remove else { return };
    let Some(name) = app.snap.torrents.iter().find(|x| x.id == id).map(|x| x.name.clone()) else {
        app.confirm_remove = None;
        return;
    };
    let screen = ctx.content_rect();
    egui::Area::new(Id::unique("remove-shade")).order(Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
        let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
        ui.painter().rect_filled(r, CornerRadius::ZERO, t.shade(110));
        if resp.clicked() {
            app.confirm_remove = None;
        }
    });
    egui::Area::new(Id::unique("remove")).order(Order::Foreground).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(
        ctx,
        |ui| {
            parts::float_frame(t).inner_margin(Margin::same(22)).show(ui, |ui| {
                ui.set_width(380.0);
                let p = ui.painter().clone();
                let (r, _) = ui.allocate_exact_size(vec2(380.0, 24.0), Sense::hover());
                let head = parts::fit(&p, &format!("Remove {name}?"), W::Bold, 15.0, 380.0);
                parts::text(&p, r.left_center(), Align2::LEFT_CENTER, &head, W::Bold, 15.0, t.text);
                let (r, _) = ui.allocate_exact_size(vec2(380.0, 22.0), Sense::hover());
                let note = "The files on disk stay unless you delete them.";
                parts::text(&p, r.left_center(), Align2::LEFT_CENTER, note, W::Medium, 12.5, t.muted);
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if parts::button(ui, t, "Keep files", Btn::Secondary, None, Some("Enter")).clicked() {
                        app.remove(id, false);
                    }
                    if parts::button(ui, t, "Delete files", Btn::Danger, Some(Icon::Trash), Some("D")).clicked() {
                        app.remove(id, true);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if parts::button(ui, t, "Cancel", Btn::Secondary, None, Some("Esc")).clicked() {
                            app.confirm_remove = None;
                        }
                    });
                });
            });
        },
    );
}
