use eframe::egui::{
    self, Align, Align2, CursorIcon, Key, Layout, Margin, RichText, ScrollArea, Sense, Stroke,
    TextEdit, Ui, pos2, vec2,
};

use crate::app::{App, View, ago};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Choice, Palette, Theme, W, font};
use crate::views;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    ui.horizontal(|ui| {
        views::title(ui, t, "Calendars", "");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let can_close = !app.settings.calendars.is_empty();
            if can_close
                && parts::icon_button(ui, t, Icon::X, false)
                    .on_hover_text("Back  Esc")
                    .clicked()
            {
                app.view = View::Month;
            }
            if can_close
                && parts::icon_button(ui, t, Icon::Refresh, false)
                    .on_hover_text("Sync all")
                    .clicked()
            {
                let ctx = ui.ctx().clone();
                app.sync_all(&ctx);
            }
        });
    });
    ui.add_space(10.0);
    let footer_h = 30.0;
    let h = (ui.available_height() - footer_h).max(120.0);
    ui.allocate_ui(vec2(ui.available_width(), h), |ui| {
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                // Until connected, Soroi goes first so the button is easy to find.
                let connected = app.account.is_some();
                if !connected {
                    soroi(ui, t, app);
                    ui.add_space(14.0);
                }
                list(ui, t, app);
                ui.add_space(14.0);
                if connected {
                    soroi(ui, t, app);
                    ui.add_space(14.0);
                }
                add_form(ui, t, app);
                ui.add_space(18.0);
                options(ui, t, app);
            });
    });
    ui.add_space(8.0);
    views::footer(ui, t, app, &[("Esc", "back")]);
}

fn list(ui: &mut Ui, t: &Theme, app: &mut App) {
    let mut toggle = None;
    let mut recolor = None;
    let mut remove = None;
    let hide_local = app.local_hidden();
    for (idx, c) in app.settings.calendars.clone().iter().enumerate() {
        if hide_local && crate::local::is_local(&c.url) {
            continue;
        }
        let entry = app.store.get(&c.url);
        let builtin = crate::notes::is_builtin(&c.url);
        let remote = crate::soroi::is_soroi(&c.url);
        let remote_cal = app.soroi.calendar(&c.url).cloned();
        let from_link = remote_cal.as_ref().is_some_and(|r| r.feed);
        let view_only = remote && !from_link && remote_cal.as_ref().is_some_and(|r| !r.writable);
        let removable = app.removable_feed(&c.url);
        let (sub, bad) = match entry {
            Some(e) if builtin => (
                if crate::notes::is_notes(&c.url) {
                    format!("Pages with a date · {}", e.feed.events.len())
                } else {
                    format!("On this computer · {} events", e.feed.events.len())
                },
                false,
            ),
            Some(e) if e.loading => ("Syncing…".to_string(), false),
            Some(e) if e.error.is_some() => (e.error.clone().unwrap_or_default(), true),
            _ if remote_cal.as_ref().is_some_and(|r| r.feed_error.is_some()) => (
                remote_cal
                    .as_ref()
                    .and_then(|r| r.feed_error.clone())
                    .unwrap_or_default(),
                true,
            ),
            Some(e) => {
                let n = e.feed.events.len();
                let when = e.synced.map(ago).unwrap_or_else(|| "never".into());
                let from = if from_link {
                    "Soroi, from a link · "
                } else if view_only {
                    "Soroi, view only · "
                } else if remote {
                    "Soroi · "
                } else {
                    ""
                };
                (format!("{from}{n} events · synced {when}"), false)
            }
            None => ("Not synced yet".into(), false),
        };
        egui::Frame::NONE
            .fill(t.surface)
            .corner_radius(10)
            .inner_margin(Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (dot, resp) = ui.allocate_exact_size(vec2(18.0, 36.0), Sense::click());
                    let resp = resp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text("Change color");
                    let hue = c.hue.color(t);
                    let p = ui.painter();
                    if c.on {
                        p.circle_filled(dot.center(), 6.0, hue);
                    } else {
                        p.circle_stroke(dot.center(), 5.5, Stroke::new(1.5, hue));
                    }
                    if resp.clicked() {
                        recolor = Some(idx);
                    }
                    let confirming = app.confirm_remove == Some(idx);
                    let right_w = if confirming { 120.0 } else { 74.0 };
                    let text_w = (ui.available_width() - right_w).max(60.0);
                    let (r, _) = ui.allocate_exact_size(vec2(text_w, 36.0), Sense::hover());
                    let p = ui.painter();
                    let name = parts::fit(p, &app.display_name(c), W::SemiBold, 13.0, text_w);
                    parts::text(
                        p,
                        pos2(r.min.x, r.min.y + 9.0),
                        Align2::LEFT_CENTER,
                        &name,
                        W::SemiBold,
                        13.0,
                        if c.on { t.text } else { t.subtle },
                    );
                    let sub = parts::fit(p, &sub, W::Medium, 11.0, text_w);
                    parts::text(
                        p,
                        pos2(r.min.x, r.min.y + 27.0),
                        Align2::LEFT_CENTER,
                        &sub,
                        W::Medium,
                        11.0,
                        if bad { t.love } else { t.muted },
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if confirming {
                            if parts::button(ui, t, "Remove", Btn::Primary, None).clicked() {
                                remove = Some(idx);
                            }
                            if parts::icon_button(ui, t, Icon::X, false)
                                .on_hover_text("Keep")
                                .clicked()
                            {
                                app.confirm_remove = None;
                            }
                        } else {
                            if builtin || (remote && !removable) {
                                ui.allocate_exact_size(vec2(29.0, 29.0), Sense::hover());
                            } else if parts::icon_button(ui, t, Icon::X, false)
                                .on_hover_text("Remove")
                                .clicked()
                            {
                                app.confirm_remove = Some(idx);
                            }
                            ui.add_space(4.0);
                            if parts::switch(ui, t, c.on)
                                .on_hover_text(if c.on { "Hide" } else { "Show" })
                                .clicked()
                            {
                                toggle = Some(idx);
                            }
                        }
                    });
                });
            });
    }
    if let Some(i) = toggle {
        app.change(|s| s.calendars[i].on = !s.calendars[i].on);
    }
    if let Some(i) = recolor {
        app.change(|s| s.calendars[i].hue = s.calendars[i].hue.next());
    }
    if let Some(i) = remove {
        app.remove_calendar(ui.ctx(), i);
    }
}

fn soroi(ui: &mut Ui, t: &Theme, app: &mut App) {
    ui.label(
        RichText::new("Soroi Calendar")
            .font(font(W::SemiBold, 14.0))
            .color(t.text),
    );
    let body = |ui: &mut Ui, s: &str| {
        ui.label(
            RichText::new(s)
                .font(font(W::Regular, 12.0))
                .color(t.subtle),
        );
    };
    let ctx = ui.ctx().clone();
    if let Some(a) = app.account.clone() {
        body(ui, &format!("Connected as {}.", a.email));
        ui.horizontal(|ui| {
            if parts::button(ui, t, "Sync now", Btn::Secondary, Some(Icon::Refresh)).clicked() {
                app.sync_soroi(&ctx);
            }
            if parts::button(ui, t, "Disconnect", Btn::Ghost, None)
                .on_hover_text("Removes the Soroi calendars from this computer. Soroi keeps them.")
                .clicked()
            {
                app.disconnect_soroi(&ctx);
            }
        });
    } else if let Some(url) = app.signin.as_ref().map(|p| p.url.clone()) {
        body(ui, "Finish in the browser. Dayglass waits for it.");
        ui.horizontal(|ui| {
            if parts::button(ui, t, "Open the browser again", Btn::Secondary, None).clicked() {
                crate::signin::open_url(&url);
            }
            if parts::button(ui, t, "Cancel", Btn::Ghost, None).clicked() {
                app.signin = None;
            }
        });
    } else {
        body(
            ui,
            "Sync your events with calendar.soroi.dev, so they show on the web and your phone too. Your Personal events move to your Soroi calendar.",
        );
        if parts::button(ui, t, "Connect to Soroi", Btn::Primary, None).clicked() {
            app.connect_soroi(&ctx);
        }
    }
    if let Some(e) = &app.soroi_error {
        ui.label(RichText::new(e).font(font(W::Medium, 12.0)).color(t.love));
    }
}

fn add_form(ui: &mut Ui, t: &Theme, app: &mut App) {
    ui.label(
        RichText::new("Add a calendar feed")
            .font(font(W::SemiBold, 14.0))
            .color(t.text),
    );
    let edit = |ui: &mut Ui, s: &mut String, hint: &str| {
        ui.add(
            TextEdit::singleline(s)
                .hint_text(RichText::new(hint).color(t.muted))
                .font(font(W::Medium, 13.0))
                .desired_width(f32::INFINITY)
                .margin(vec2(10.0, 8.0)),
        )
    };
    let url = edit(
        ui,
        &mut app.add.url,
        "Paste an iCal link: https://… .ics or webcal://…",
    );
    let name = edit(
        ui,
        &mut app.add.name,
        "Name (optional, the feed's own name otherwise)",
    );
    let enter = (url.lost_focus() || name.lost_focus()) && ui.input(|i| i.key_pressed(Key::Enter));
    ui.horizontal(|ui| {
        let ctx = ui.ctx().clone();
        let label = if app.add.busy {
            "Adding…"
        } else {
            "Add calendar"
        };
        if parts::button(ui, t, label, Btn::Primary, Some(Icon::Plus)).clicked() || enter {
            app.add_calendar(&ctx);
        }
        let no_feeds = app
            .settings
            .calendars
            .iter()
            .all(|c| crate::notes::is_builtin(&c.url));
        if no_feeds && parts::button(ui, t, "Try demo calendars", Btn::Secondary, None).clicked() {
            app.change(|s| s.calendars.extend(crate::demo::calendars()));
            let urls = app
                .settings
                .calendars
                .iter()
                .map(|c| c.url.clone())
                .collect();
            app.sync(&ctx, urls);
        }
    });
    if let Some(e) = &app.add.error {
        ui.label(RichText::new(e).font(font(W::Medium, 12.0)).color(t.love));
    }
    ui.add_space(6.0);
    help(ui, t, app.account.is_some());
}

fn help(ui: &mut Ui, t: &Theme, connected: bool) {
    egui::Frame::NONE.fill(t.surface).corner_radius(10).inner_margin(Margin::same(12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 4.0;
        let head = |ui: &mut Ui, s: &str| ui.label(RichText::new(s).font(font(W::SemiBold, 12.0)).color(t.text));
        let body = |ui: &mut Ui, s: &str| ui.label(RichText::new(s).font(font(W::Regular, 12.0)).color(t.subtle));
        head(ui, "Google Calendar");
        body(ui, "Open calendar.google.com, then Settings. Pick the calendar under \"Settings for my calendars\". In \"Integrate calendar\", copy \"Secret address in iCal format\" and paste it here. Do it once for each calendar.");
        ui.add_space(4.0);
        head(ui, "Other calendars");
        body(ui, "Any .ics or webcal:// link works: Outlook (Publish a calendar), iCloud (Public calendar), Fastmail, Proton, a sports schedule. A public Google calendar ID works too.");
        ui.add_space(4.0);
        if connected {
            body(ui, "Links go to Soroi Calendar, which reads them every 15 minutes, so the web and your phone show them too. Their events change only at the source.");
        } else {
            body(ui, "Dayglass reads feeds and never changes them. Your own events go in Personal on this computer. Links stay in ~/.config/dayglass/settings, readable only by you. Connect to Soroi to see them on the web and your phone too.");
        }
    });
}

fn options(ui: &mut Ui, t: &Theme, app: &mut App) {
    ui.label(
        RichText::new("Settings")
            .font(font(W::SemiBold, 14.0))
            .color(t.text),
    );
    let row = |ui: &mut Ui, label: &str| {
        let (r, _) = ui.allocate_exact_size(vec2(110.0, 28.0), Sense::hover());
        parts::text(
            ui.painter(),
            r.left_center(),
            Align2::LEFT_CENTER,
            label,
            W::Medium,
            13.0,
            t.subtle,
        );
    };
    ui.horizontal(|ui| {
        row(ui, "Theme");
        let ctx = ui.ctx().clone();
        let current = app.settings.theme;
        let label = |c: Choice| match c {
            Choice::System => format!("System ({})", app.palette(&ctx).label()),
            Choice::Fixed(p) => p.label().to_string(),
        };
        let mut pick = None;
        egui::ComboBox::from_id_salt("theme")
            .selected_text(RichText::new(label(current)).font(font(W::Medium, 13.0)))
            .width(200.0)
            .show_ui(ui, |ui| {
                for c in std::iter::once(Choice::System)
                    .chain(Palette::ALL.into_iter().map(Choice::Fixed))
                {
                    let text = RichText::new(label(c)).font(font(W::Medium, 13.0));
                    if ui.selectable_label(c == current, text).clicked() {
                        pick = Some(c);
                    }
                }
            });
        if let Some(c) = pick {
            app.change(|s| s.theme = c);
        }
    });
    ui.horizontal(|ui| {
        row(ui, "Week numbers");
        let on = app.settings.week_numbers;
        if parts::switch(ui, t, on).clicked() {
            app.change(|s| s.week_numbers = !on);
        }
    });
    ui.horizontal(|ui| {
        row(ui, "Crash reports");
        let on = app.settings.crash_reports;
        let hint = "After a crash, the next start sends a report to the Soroi team";
        if parts::switch(ui, t, on).on_hover_text(hint).clicked() {
            app.change(|s| s.crash_reports = !on);
            soroi_desktop_report::set_enabled(!on);
        }
        ui.add_space(16.0);
        if parts::button(ui, t, "Send feedback", Btn::Ghost, None).clicked() {
            app.bug.open();
        }
    });
}
