use eframe::egui::{self, Align2, Color32, CornerRadius, CursorIcon, Id, Order, Rect, Sense, Stroke, StrokeKind, TextEdit, Ui, pos2, vec2};

use crate::app::{App, SyncStatus};
use crate::signin;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Choice, Palette, Theme, W, font};
use crate::views::{sync_line, wide_button};

const WIDTH: f32 = 460.0;

fn line(ui: &mut Ui, t: &Theme, s: &str, w: W, size: f32, c: Color32) {
    let width = ui.available_width();
    let galley = ui.fonts_mut(|f| f.layout(s.to_string(), font(w, size), c, width));
    let (r, _) = ui.allocate_exact_size(vec2(width, galley.size().y), Sense::hover());
    ui.painter().galley(r.min, galley, t.text);
}

fn theme_chip(ui: &mut Ui, t: &Theme, label: &str, swatch: &Theme, on: bool, width: f32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let fill = if on { Theme::tint(t.iris, 0.14) } else if resp.hovered() { t.hl_low } else { t.surface };
    p.rect(rect, CornerRadius::same(7), fill, Stroke::new(1.0, if on { t.iris } else { t.hl_med }), StrokeKind::Inside);
    for (i, c) in [swatch.base, swatch.iris, swatch.foam].into_iter().enumerate() {
        p.circle(pos2(rect.min.x + 12.0 + i as f32 * 9.0, rect.center().y), 4.5, c, Stroke::new(1.0, t.hl_med));
    }
    parts::text(p, pos2(rect.min.x + 40.0, rect.center().y), Align2::LEFT_CENTER, label, W::Medium, 12.0, if on { t.text } else { t.subtle });
    resp.clicked()
}

/// The Settings window: theme, where sheets live, and the optional Soroi connection.
pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let screen = ctx.content_rect();
    let mut close = false;
    let mut connect = false;
    let mut disconnect = false;
    let mut sync_now = false;
    let mut theme = None;
    let mut crash = app.settings.crash_reports;
    let mut reports = soroi_desktop_report::Rows::default();
    egui::Area::new(Id::unique("settings-shade")).order(Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
        ui.painter().rect_filled(r, 0.0, t.shade(if t.dark { 120 } else { 60 }));
        close |= resp.clicked();
    });
    let w = WIDTH.min(screen.width() - 32.0);
    egui::Area::new(Id::unique("settings")).order(Order::Tooltip).fixed_pos(pos2(screen.center().x - w / 2.0, screen.min.y + 64.0)).show(ctx, |ui| {
        parts::float_frame(t).fill(t.surface).inner_margin(22).show(ui, |ui| {
            let inner = w - 44.0;
            ui.set_width(inner);
            // A low window scrolls the dialog.
            ui.set_max_height(screen.height() - 68.0);
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                let (head, _) = ui.allocate_exact_size(vec2(inner, 28.0), Sense::hover());
                parts::text(ui.painter(), head.left_center(), Align2::LEFT_CENTER, "Settings", W::SemiBold, 20.0, t.text);
                ui.add_space(10.0);

                line(ui, t, "Theme", W::SemiBold, 12.0, t.subtle);
                let sys = app.system_palette(ctx);
                let chip_w = (inner - 6.0) / 2.0;
                let choices: Vec<(String, Theme, Choice)> = std::iter::once(("System".to_string(), sys.theme(), Choice::System))
                    .chain(Palette::ALL.into_iter().map(|p| (p.label().to_string(), p.theme(), Choice::Fixed(p))))
                    .collect();
                for pair in choices.chunks(2) {
                    ui.horizontal(|ui| {
                        for (label, swatch, choice) in pair {
                            if theme_chip(ui, t, label, swatch, app.settings.theme == *choice, chip_w) {
                                theme = Some(*choice);
                            }
                        }
                    });
                }
                ui.add_space(14.0);

                line(ui, t, "Reports", W::SemiBold, 12.0, t.subtle);
                reports = soroi_desktop_report::rows(ui, t, &mut crash, inner);
                ui.add_space(14.0);

                line(ui, t, "Sheets", W::SemiBold, 12.0, t.subtle);
                line(ui, t, "Every sheet is saved on this computer first, so Sheets works offline.", W::Regular, 13.0, t.text);
                let folder = if app.demo {
                    "Demo sheets, kept in memory".to_string()
                } else {
                    crate::store::default_dir().map_or("No data folder".into(), |d| d.join("books").display().to_string())
                };
                line(ui, t, &folder, W::Mono, 12.0, t.muted);
                ui.add_space(14.0);

                line(ui, t, "Soroi sync", W::SemiBold, 12.0, t.subtle);
                if let Some(a) = &app.account {
                    let workspace = if a.workspace.is_empty() { "your workspace" } else { a.workspace.as_str() };
                    line(ui, t, &format!("Connected to {workspace} as {}.", a.email), W::Medium, 13.0, t.text);
                    let color = if matches!(app.sync_status, SyncStatus::Failed(_)) { t.readable(t.love, t.surface) } else { t.muted };
                    line(ui, t, &sync_line(app), W::Medium, 12.5, color);
                    line(ui, t, &a.server, W::Mono, 12.0, t.muted);
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        sync_now = parts::button(ui, t, "Sync now", Btn::Secondary, Some(Icon::Refresh), None).clicked();
                        disconnect = parts::button(ui, t, "Disconnect", Btn::Ghost, None, None)
                            .on_hover_text("Stops syncing. Your sheets stay on this computer.")
                            .clicked();
                    });
                } else if let Some(p) = &app.connect.pending {
                    line(ui, t, "Finish signing in in your browser.", W::Medium, 13.5, t.text);
                    line(ui, t, "Confirm there, and Sheets starts syncing. You can keep working meanwhile.", W::Regular, 13.0, t.subtle);
                    ui.add_space(8.0);
                    let mut cancel = false;
                    ui.horizontal(|ui| {
                        if parts::button(ui, t, "Open the browser again", Btn::Secondary, None, None).clicked() {
                            signin::open_url(&p.url);
                        }
                        cancel = parts::button(ui, t, "Cancel", Btn::Ghost, None, None).clicked();
                    });
                    if cancel {
                        app.connect.pending = None;
                    }
                    ctx.request_repaint_after(std::time::Duration::from_millis(250));
                } else {
                    line(
                        ui,
                        t,
                        "Connect a Soroi account to use your sheets in the web app and on your other computers. Nothing leaves this computer until you do.",
                        W::Regular,
                        13.0,
                        t.text,
                    );
                    ui.add_space(4.0);
                    line(ui, t, "Server", W::SemiBold, 11.5, t.muted);
                    egui::Frame::NONE
                        .fill(t.base)
                        .stroke(Stroke::new(1.0, t.hl_med))
                        .corner_radius(8)
                        .inner_margin(egui::Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            let resp = ui.add(
                                TextEdit::singleline(&mut app.connect.server)
                                    .frame(egui::Frame::NONE)
                                    .font(font(W::Mono, 12.5))
                                    .desired_width(f32::INFINITY),
                            );
                            connect |= resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        });
                    ui.add_space(6.0);
                    connect |= wide_button(ui, t, "Connect to Soroi", inner).clicked();
                }
                if let Some(e) = &app.connect.error {
                    ui.add_space(4.0);
                    line(ui, t, e, W::Medium, 12.5, t.readable(t.love, t.surface));
                }
                ui.add_space(12.0);
                let (r, resp) = ui.allocate_exact_size(vec2(inner, 20.0), Sense::click());
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                parts::text(ui.painter(), Rect::from_min_size(r.min, r.size()).right_center(), Align2::RIGHT_CENTER, "Close", W::Medium, 13.0, if resp.hovered() { t.text } else { t.subtle });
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
    if let Some(c) = theme {
        app.settings.theme = c;
        app.settings.save();
    }
    if connect {
        app.start_connect(ctx);
    }
    if disconnect {
        app.disconnect(ctx);
    }
    if sync_now {
        app.sync_now();
    }
    if close {
        app.settings_open = false;
    }
}
