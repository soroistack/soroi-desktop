use std::path::PathBuf;

use eframe::egui::{Align2, CornerRadius, CursorIcon, Rect, ScrollArea, Sense, Stroke, Ui, UiBuilder, pos2, vec2};

use super::bar;
use crate::app::App;
use crate::format;
use crate::net::Connect;
use crate::places::{Drive, Place};
use crate::remote::{self, Kind, Remote};
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W};

const ROW_H: f32 = 32.0;
const DRIVE_H: f32 = 46.0;

enum PlaceAct {
    Remove(PathBuf),
    Move(PathBuf, Option<PathBuf>),
    Reset,
}

enum NetAct {
    Open(Remote),
    Eject(Remote),
    Connect,
    Forget(String),
    Install,
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    ui.painter().rect_filled(rect, CornerRadius::same(10), t.surface);
    let mut go: Option<PathBuf> = None;
    let mut empty_trash = false;
    let mut place_act: Option<PlaceAct> = None;
    let customized = !app.demo && app.settings.places.is_some();
    let places = app.places.clone();
    let dir = app.dir.clone();
    let in_trash = app.in_trash();
    let mut net_act: Option<NetAct> = None;
    let soroi = app.net.soroi_remote();
    let remotes: Vec<Remote> = app.net.remotes.iter().filter(|r| r.kind != Kind::Soroi).cloned().collect();
    let gvfs = app.net.available;
    let busy = app.net.busy().map(str::to_string);
    let saved: Vec<String> =
        app.settings.servers.iter().filter(|s| !remotes.iter().any(|r| remote::same_uri(&r.uri, s))).cloned().collect();
    let inner = rect.shrink2(vec2(8.0, 10.0));
    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
        ScrollArea::vertical().id_salt("sidebar").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            head(ui, t, "Places");
            let mut rows: Vec<Rect> = Vec::new();
            let mut drag: Option<(usize, bool)> = None;
            for (i, pl) in places.places.iter().enumerate() {
                let resp = place(ui, t, pl, dir == pl.path).on_hover_text(pl.path.display().to_string());
                if resp.dragged() {
                    ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                }
                rows.push(resp.rect);
                if resp.dragged() {
                    drag = Some((i, false));
                } else if resp.drag_stopped() {
                    drag = Some((i, true));
                }
                if resp.clicked() {
                    go = Some(pl.path.clone());
                }
                resp.context_menu(|ui| {
                    if pl.icon == Icon::Trash && parts::menu_item(ui, t, Icon::Trash, "Empty trash", None, true, 210.0).clicked() {
                        empty_trash = true;
                        ui.close();
                    }
                    if parts::menu_item(ui, t, Icon::X, "Remove from Places", None, false, 210.0).clicked() {
                        place_act = Some(PlaceAct::Remove(pl.path.clone()));
                        ui.close();
                    }
                    if customized && parts::menu_item(ui, t, Icon::Undo, "Reset Places", None, false, 210.0).clicked() {
                        place_act = Some(PlaceAct::Reset);
                        ui.close();
                    }
                });
            }
            // A dragged place goes in front of the row under the pointer. A line shows where it lands.
            if let Some((from, dropped)) = drag
                && let Some(pos) = ui.ctx().pointer_latest_pos()
            {
                let slot = rows.iter().position(|r| pos.y < r.center().y).unwrap_or(rows.len());
                if slot != from && slot != from + 1 {
                    if dropped {
                        let before = places.places.get(slot).map(|p| p.path.clone());
                        place_act = Some(PlaceAct::Move(places.places[from].path.clone(), before));
                    } else {
                        let y = rows.get(slot).map_or(rows[rows.len() - 1].max.y, |r| r.min.y);
                        let x = rows[from].x_range().shrink(4.0);
                        ui.painter().hline(x, y, Stroke::new(2.0, t.iris));
                    }
                }
            }
            if !places.drives.is_empty() {
                ui.add_space(10.0);
                head(ui, t, "Drives");
                for d in &places.drives {
                    if drive(ui, t, d, !in_trash && dir == d.mount).clicked() {
                        go = Some(d.mount.clone());
                    }
                }
            }
            // Phones and shares come from GVfs, which is Linux only.
            if cfg!(target_os = "linux") {
                ui.add_space(10.0);
                head(ui, t, "Network");
                if !gvfs {
                    let tip = format!("Phones and network shares need GVfs. Click to copy the command:\n{}", remote::install_command());
                    if action(ui, t, Icon::Network, "Needs GVfs, click to copy", true).on_hover_text(tip).clicked() {
                        net_act = Some(NetAct::Install);
                    }
                } else {
                    let saved_rows = saved.iter().map(|uri| Remote { label: remote::label_of(uri), kind: Kind::Share, uri: uri.clone(), path: None });
                    for r in soroi.iter().cloned().chain(remotes.iter().cloned()).chain(saved_rows) {
                        let on = !in_trash && r.path.as_ref().is_some_and(|p| dir.starts_with(p));
                        let connecting = busy.as_deref().is_some_and(|b| remote::same_uri(b, &r.uri));
                        let (resp, eject) = remote_row(ui, t, &r, on, connecting);
                        if eject {
                            net_act = Some(NetAct::Eject(r.clone()));
                        } else if resp.clicked() {
                            net_act = Some(NetAct::Open(r.clone()));
                        }
                        if r.path.is_none() && r.kind == Kind::Share && saved.iter().any(|s| s == &r.uri) {
                            resp.context_menu(|ui| {
                                if parts::menu_item(ui, t, Icon::X, "Forget this server", None, false, 190.0).clicked() {
                                    net_act = Some(NetAct::Forget(r.uri.clone()));
                                    ui.close();
                                }
                            });
                        }
                    }
                    if action(ui, t, Icon::Plus, "Connect to server…", false).clicked() {
                        net_act = Some(NetAct::Connect);
                    }
                }
            }
        });
    });
    if let Some(p) = go {
        app.go(ui.ctx(), p, true);
    }
    if empty_trash {
        app.ask_empty_trash();
    }
    match place_act {
        Some(PlaceAct::Remove(p)) => app.remove_place(&p),
        Some(PlaceAct::Move(p, before)) => app.move_place(&p, before.as_deref()),
        Some(PlaceAct::Reset) => app.set_places(None),
        None => {}
    }
    match net_act {
        Some(NetAct::Open(r)) => app.open_remote(ui.ctx(), &r),
        Some(NetAct::Eject(r)) => app.net.unmount(ui.ctx(), &r),
        Some(NetAct::Connect) => app.net.dialog = Some(Connect { focus: true, ..Connect::default() }),
        Some(NetAct::Forget(uri)) => {
            app.settings.servers.retain(|s| s != &uri);
            app.settings.save();
        }
        Some(NetAct::Install) => {
            let cmd = remote::install_command();
            ui.ctx().copy_text(cmd.to_string());
            app.toast(true, "Copied the install command", cmd);
        }
        None => {}
    }
}

fn head(ui: &mut Ui, t: &Theme, label: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    parts::text(ui.painter(), pos2(r.min.x + 10.0, r.center().y + 2.0), Align2::LEFT_CENTER, label, W::SemiBold, 11.0, t.muted);
}

fn row_bg(ui: &Ui, t: &Theme, r: Rect, on: bool, hover: bool) {
    let p = ui.painter();
    if on {
        p.rect_filled(r, CornerRadius::same(6), Theme::tint(t.iris, 0.16));
        p.rect_filled(Rect::from_min_size(pos2(r.min.x, r.center().y - 8.0), vec2(3.0, 16.0)), CornerRadius::same(2), t.iris);
    } else if hover {
        p.rect_filled(r, CornerRadius::same(6), t.overlay);
    }
}

fn place(ui: &mut Ui, t: &Theme, pl: &Place, on: bool) -> eframe::egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click_and_drag());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    row_bg(ui, t, r, on, resp.hovered());
    let p = ui.painter();
    let c = if on { t.iris } else if resp.hovered() { t.text } else { t.subtle };
    parts::icon(p, pos2(r.min.x + 20.0, r.center().y), pl.icon, 15.0, c);
    let label_c = if on { t.iris } else { t.text };
    let w = if on { W::SemiBold } else { W::Medium };
    let clip = Rect::from_min_max(pos2(r.min.x + 36.0, r.min.y), pos2(r.max.x - 6.0, r.max.y));
    parts::text(&p.with_clip_rect(clip), pos2(clip.min.x, r.center().y), Align2::LEFT_CENTER, &pl.label, w, 13.0, label_c);
    resp
}

fn drive(ui: &mut Ui, t: &Theme, d: &Drive, on: bool) -> eframe::egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), DRIVE_H), Sense::click());
    let tip = format!(
        "{}\n{} of {} used",
        d.mount.display(),
        format::size(d.total.saturating_sub(d.free)),
        format::size(d.total)
    );
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tip);
    row_bg(ui, t, r, on, resp.hovered());
    let p = ui.painter();
    let top = r.min.y + 16.0;
    let c = if on { t.iris } else if resp.hovered() { t.text } else { t.subtle };
    parts::icon(p, pos2(r.min.x + 20.0, top), Icon::Drive, 15.0, c);
    let free = format!("{} free", format::size(d.free));
    let fr = parts::text(p, pos2(r.max.x - 10.0, top), Align2::RIGHT_CENTER, &free, W::Medium, 11.0, t.muted);
    let clip = Rect::from_min_max(pos2(r.min.x + 36.0, r.min.y), pos2(fr.min.x - 6.0, r.max.y));
    let label_c = if on { t.iris } else { t.text };
    parts::text(&p.with_clip_rect(clip), pos2(clip.min.x, top), Align2::LEFT_CENTER, &d.label, W::Medium, 13.0, label_c);
    let track = Rect::from_min_max(pos2(r.min.x + 36.0, r.max.y - 13.0), pos2(r.max.x - 10.0, r.max.y - 9.0));
    bar(p, t, track, d.used_frac());
    resp
}

/// A phone or share. A mounted one has an eject button; one that is not mounted shows in a softer colour.
/// Returns the row and whether the eject button was clicked.
fn remote_row(ui: &mut Ui, t: &Theme, r: &Remote, on: bool, connecting: bool) -> (eframe::egui::Response, bool) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
    let mounted = r.path.is_some();
    let place = if r.kind == Kind::Soroi { "Your files in Soroi" } else { r.uri.as_str() };
    let tip = if mounted { place.to_string() } else { format!("{place}\nClick to connect") };
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tip);
    let eject_rect = Rect::from_center_size(pos2(rect.max.x - 16.0, rect.center().y), vec2(24.0, 24.0));
    let eject = mounted && {
        let e = ui.interact(eject_rect, ui.scope_id().with(("eject", &r.uri)), Sense::click()).on_hover_text("Disconnect");
        if e.hovered() {
            ui.painter().rect_filled(eject_rect, CornerRadius::same(5), t.hl_med);
        }
        e.clicked()
    };
    row_bg(ui, t, rect, on, resp.hovered());
    let p = ui.painter();
    let ic = match r.kind {
        Kind::Phone => Icon::Phone,
        Kind::Share => Icon::Network,
        Kind::Soroi => Icon::Cloud,
    };
    let c = if on { t.iris } else if resp.hovered() { t.text } else { t.subtle };
    parts::icon(p, pos2(rect.min.x + 20.0, rect.center().y), ic, 15.0, c);
    if mounted {
        parts::icon(p, eject_rect.center(), Icon::Eject, 13.0, t.muted);
    }
    let label_c = if on { t.iris } else if mounted { t.text } else { t.subtle };
    let right = if mounted { eject_rect.min.x - 4.0 } else { rect.max.x - 6.0 };
    let clip = Rect::from_min_max(pos2(rect.min.x + 36.0, rect.min.y), pos2(right, rect.max.y));
    let label = if connecting { format!("{} · connecting…", r.label) } else { r.label.clone() };
    let w = if on { W::SemiBold } else { W::Medium };
    parts::text(&p.with_clip_rect(clip), pos2(clip.min.x, rect.center().y), Align2::LEFT_CENTER, &label, w, 13.0, label_c);
    (resp, eject)
}

/// A row that does something instead of opening a folder, like "Connect to server".
fn action(ui: &mut Ui, t: &Theme, ic: Icon, label: &str, warn: bool) -> eframe::egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    row_bg(ui, t, r, false, resp.hovered());
    let p = ui.painter();
    let c = if warn { t.gold } else if resp.hovered() { t.text } else { t.muted };
    parts::icon(p, pos2(r.min.x + 20.0, r.center().y), ic, 15.0, c);
    let clip = Rect::from_min_max(pos2(r.min.x + 36.0, r.min.y), pos2(r.max.x - 6.0, r.max.y));
    parts::text(&p.with_clip_rect(clip), pos2(clip.min.x, r.center().y), Align2::LEFT_CENTER, label, W::Medium, 13.0, c);
    resp
}
