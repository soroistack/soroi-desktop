use eframe::egui::{self, Align2, Color32, Id, Order, Rect, Sense, TextEdit, Ui, pos2, vec2};

use crate::app::{App, SyncState};
use crate::backend::Backend;
use crate::format;
use crate::signin;
use crate::theme::{Theme, W, font, parts};
use crate::views::primary_button;

const WIDTH: f32 = 420.0;

fn line(ui: &mut Ui, t: &Theme, s: &str, w: W, size: f32, c: Color32) {
    let width = ui.available_width();
    let galley = ui.fonts_mut(|f| f.layout(s.to_string(), font(w, size), c, width));
    let (r, _) = ui.allocate_exact_size(vec2(width, galley.size().y), Sense::hover());
    ui.painter().galley(r.min, galley, t.text);
}

/// One line about sync, for Settings and the sidebar.
pub fn sync_line(state: &SyncState) -> String {
    match state {
        SyncState::Off => "Saved on this computer".into(),
        SyncState::Syncing => "Syncing…".into(),
        SyncState::Done(at) => format!("Synced {}", format::relative(&format::iso(*at), format::now())),
        SyncState::Failed(e) => format!("Not synced: {e}"),
    }
}

/// The Settings window: where pages live, and the optional Soroi connection.
pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let screen = ctx.content_rect();
    let mut close = false;
    let mut connect = false;
    let mut disconnect = false;
    let mut sync_now = false;
    let mut crash = app.settings.crash_reports;
    let mut reports = soroi_desktop_report::Rows::default();
    egui::Area::new(Id::unique("settings-shade"))
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(r, 0.0, Color32::from_black_alpha(if t.dark { 120 } else { 60 }));
            close |= resp.clicked();
        });
    let w = WIDTH.min(screen.width() - 32.0);
    egui::Area::new(Id::unique("settings"))
        .order(Order::Tooltip)
        .fixed_pos(pos2(screen.center().x - w / 2.0, screen.min.y + 96.0))
        .show(ctx, |ui| {
            parts::float_frame(t).inner_margin(22).show(ui, |ui| {
                ui.set_width(w - 44.0);
                // A low window scrolls the dialog.
                ui.set_max_height(screen.height() - 68.0);
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 6.0);
                    let (head, _) = ui.allocate_exact_size(vec2(w - 44.0, 28.0), Sense::hover());
                    parts::text(ui.painter(), head.left_center(), Align2::LEFT_CENTER, "Settings", W::SemiBold, 20.0, t.text);
                    ui.add_space(10.0);

                    line(ui, t, "Pages", W::SemiBold, 12.0, t.subtle);
                    let folder = match &app.notes.worker.backend {
                        Backend::Local(l) => l
                            .store()
                            .dir()
                            .map_or("Not saved. The data folder did not open.".to_string(), |d| d.display().to_string()),
                        Backend::Demo(_) => "Demo pages, kept in memory".to_string(),
                    };
                    line(ui, t, "Every page is saved on this computer first, so Notes works offline.", W::Regular, 13.0, t.text);
                    line(ui, t, &folder, W::Mono, 12.0, t.muted);
                    ui.add_space(14.0);

                    line(ui, t, "Reports", W::SemiBold, 12.0, t.subtle);
                    reports = soroi_desktop_report::rows(ui, &crate::theme::shared(t), &mut crash, w - 44.0);
                    ui.add_space(14.0);

                    line(ui, t, "Soroi sync", W::SemiBold, 12.0, t.subtle);
                    let c = &mut app.connect;
                    if let Some(a) = &app.notes.account {
                        let workspace = if a.workspace.is_empty() { "your workspace" } else { a.workspace.as_str() };
                        line(ui, t, &format!("Connected to {workspace} as {}.", a.email), W::Medium, 13.0, t.text);
                        let state = &app.notes.sync;
                        let color = if matches!(state, SyncState::Failed(_)) { t.readable(t.love, t.surface) } else { t.muted };
                        line(ui, t, &sync_line(state), W::Medium, 12.5, color);
                        line(ui, t, &a.server, W::Mono, 12.0, t.muted);
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            sync_now = parts::button(ui, t, "Sync now", parts::Btn::Secondary, None).clicked();
                            ui.add_space(6.0);
                            disconnect = parts::button(ui, t, "Disconnect", parts::Btn::Ghost, Some(parts::Icon::SignOut))
                                .on_hover_text("Stops syncing. Your pages stay on this computer.")
                                .clicked();
                        });
                    } else if let Some(p) = &c.pending {
                        line(ui, t, "Finish signing in in your browser.", W::Medium, 13.5, t.text);
                        line(ui, t, "Confirm there, and Notes starts syncing. You can keep writing meanwhile.", W::Regular, 13.0, t.subtle);
                        ui.add_space(8.0);
                        let mut cancel = false;
                        ui.horizontal(|ui| {
                            if parts::button(ui, t, "Open the browser again", parts::Btn::Secondary, Some(parts::Icon::External)).clicked() {
                                signin::open_url(&p.url);
                            }
                            ui.add_space(6.0);
                            cancel = parts::button(ui, t, "Cancel", parts::Btn::Ghost, None).clicked();
                        });
                        if cancel {
                            c.pending = None;
                        }
                        ctx.request_repaint_after(std::time::Duration::from_millis(250));
                    } else {
                        line(
                            ui,
                            t,
                            "Connect a Soroi account to sync your pages with the web app and your other computers. Nothing leaves this computer until you do.",
                            W::Regular,
                            13.0,
                            t.text,
                        );
                        ui.add_space(6.0);
                        line(ui, t, "Server", W::SemiBold, 11.5, t.muted);
                        egui::Frame::NONE
                            .fill(t.base)
                            .stroke(egui::Stroke::new(1.0, t.hl_med))
                            .corner_radius(9)
                            .inner_margin(egui::Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                let resp = ui.add(
                                    TextEdit::singleline(&mut c.server)
                                        .frame(egui::Frame::NONE)
                                        .font(font(W::Mono, 12.5))
                                        .desired_width(f32::INFINITY),
                                );
                                connect |= resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            });
                        ui.add_space(8.0);
                        connect |= primary_button(ui, t, "Connect to Soroi", w - 44.0).clicked();
                    }
                    if let Some(e) = &c.error {
                        ui.add_space(4.0);
                        line(ui, t, e, W::Medium, 12.5, t.readable(t.love, t.surface));
                    }
                    ui.add_space(12.0);
                    let (r, resp) = ui.allocate_exact_size(vec2(w - 44.0, 20.0), Sense::click());
                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    parts::text(
                        ui.painter(),
                        Rect::from_min_size(r.min, r.size()).right_center(),
                        Align2::RIGHT_CENTER,
                        "Close",
                        W::Medium,
                        13.0,
                        if resp.hovered() { t.text } else { t.subtle },
                    );
                    close |= resp.clicked();
                });
            });
        });
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        close = true;
    }
    if reports.toggled {
        app.settings.crash_reports = crash;
        app.settings.save();
    }
    if reports.report {
        app.bug.open();
        close = true;
    }
    if connect {
        app.start_connect(ctx);
    }
    if disconnect {
        app.disconnect(ctx, None);
        app.toast("Disconnected. Your pages stay on this computer.");
    }
    if sync_now {
        app.notes.worker.sync();
    }
    if close {
        app.settings_open = false;
    }
}
