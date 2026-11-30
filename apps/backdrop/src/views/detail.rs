use eframe::egui::{
    Align, Align2, CornerRadius, CursorIcon, Id, Layout, Rect, Sense, Stroke, StrokeKind, Ui, pos2,
    vec2,
};

use chrono::{DateTime, Local, TimeZone, Timelike};

use super::page::every_label;
use crate::app::App;
use crate::library::{Kind, Set};
use crate::settings::EVERY_CHOICES;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, motion};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(set) = app.view_set().cloned() else {
        if let Some(pin) = app.settings.pin.clone() {
            hero(ui, t, app, &pin, "Pinned");
            pinned_bar(ui, t, app);
        }
        return;
    };
    let now = app.now();
    let every = app.settings.every;
    let active = set.name == app.settings.set;
    let pinned = app.settings.pin.clone();
    let due = set.images[set.index_at(now, every)].path.clone();
    let on_now = app.on_now();
    // A pin from this set is what the screen shows, so the preview starts on it.
    let pin_here = pinned
        .clone()
        .filter(|p| set.images.iter().any(|i| &i.path == p));
    let shown = app
        .preview
        .clone()
        .or(pin_here)
        .unwrap_or_else(|| due.clone());

    let label = if Some(&shown) == pinned.as_ref() {
        "Pinned".to_string()
    } else if Some(&shown) == on_now.as_ref() {
        "On screen now".to_string()
    } else if shown == due {
        "Due now in this set".to_string()
    } else {
        image_label(&set, &shown)
    };
    hero(ui, t, app, &shown, &label);

    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 34.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let name = shown
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            super::title(ui, t, &set.name, &name);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let is_pin = pinned.as_ref() == Some(&shown);
                // The pinned bar below has the Resume button for a pinned image.
                if !is_pin
                    && parts::button(ui, t, "Pin this image", Btn::Ghost, Some(Icon::Pin))
                        .on_hover_text("Keeps this image on and stops the rotation")
                        .clicked()
                {
                    app.pin(shown.clone());
                }
                if (!active || pinned.is_some()) && !is_pin {
                    let resp =
                        parts::button(ui, t, "Use this set", Btn::Secondary, Some(Icon::Check));
                    if resp.clicked() {
                        let name = set.name.clone();
                        app.use_set(&name);
                    }
                }
            });
        },
    );
    if pinned.is_some() {
        pinned_bar(ui, t, app);
    }
    match set.kind {
        Kind::ByHour => ribbon(ui, t, app, &set, &shown, now),
        Kind::Cycle => interval(ui, t, app, every),
    }
    ui.add_space(4.0);
    let note = match set.kind {
        Kind::ByHour => "Each image starts at the hour in its file name".to_string(),
        Kind::Cycle => format!(
            "{} images, one every {}",
            set.images.len(),
            every_label(every)
        ),
    };
    super::heading(ui, t, "Images", &note);
    grid(ui, t, app, &set, &shown, &due);
}

fn image_label(set: &Set, path: &std::path::Path) -> String {
    match set
        .images
        .iter()
        .find(|i| i.path == path)
        .and_then(|i| i.hour)
    {
        Some(h) => format!("From {h:02}:00"),
        None => "Preview".into(),
    }
}

/// The whole day in one strip: one slice per hour, with a line at the current time.
fn ribbon(
    ui: &mut Ui,
    t: &Theme,
    app: &mut App,
    set: &Set,
    shown: &std::path::Path,
    now: DateTime<Local>,
) {
    let w = ui.available_width();
    let (area, _) = ui.allocate_exact_size(vec2(w, 66.0), Sense::hover());
    let bar = Rect::from_min_size(area.min, vec2(w, 44.0));
    let slice = w / 24.0;
    ui.painter()
        .rect_filled(bar, CornerRadius::same(8), t.surface);
    for h in 0..24u32 {
        let r = Rect::from_min_size(
            bar.min + vec2(h as f32 * slice, 0.0),
            vec2(slice, bar.height()),
        );
        let hour_now = now
            .date_naive()
            .and_hms_opt(h, 30, 0)
            .and_then(|d| Local.from_local_datetime(&d).earliest());
        let Some(at) = hour_now else { continue };
        let img = &set.images[set.index_at(at, app.settings.every)];
        let resp = ui
            .interact(r, Id::unique(("ribbon", h)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(format!("{h:02}:00 · {}", img.name));
        let radius = match h {
            0 | 23 => 8,
            _ => 0,
        };
        super::picture(
            ui,
            t,
            &mut app.thumbs,
            &img.path,
            r.shrink2(vec2(0.5, 0.0)),
            false,
            radius,
        );
        if img.path == shown {
            ui.painter().rect_stroke(
                r,
                CornerRadius::same(radius),
                Stroke::new(2.0, t.text),
                StrokeKind::Inside,
            );
        }
        if resp.clicked() {
            app.preview = Some(img.path.clone());
        }
        let now_x = bar.min.x + (now.hour() as f32 + now.minute() as f32 / 60.0) * slice;
        if h % 3 == 0 && (r.min.x + 8.0 - now_x).abs() > 30.0 {
            let lp = pos2(r.min.x + 1.0, bar.max.y + 12.0);
            parts::text(
                ui.painter(),
                lp,
                Align2::LEFT_CENTER,
                &format!("{h:02}"),
                W::Medium,
                10.0,
                t.muted,
            );
        }
    }
    let x = bar.min.x + (now.hour() as f32 + now.minute() as f32 / 60.0) * slice;
    let p = ui.painter();
    p.vline(x, bar.y_range().expand(4.0), Stroke::new(2.0, t.iris));
    p.circle_filled(pos2(x, bar.min.y - 4.0), 3.5, t.iris);
    let label = now.format("%H:%M").to_string();
    parts::text(
        p,
        pos2(x, bar.max.y + 12.0),
        Align2::CENTER_CENTER,
        &label,
        W::SemiBold,
        10.0,
        t.iris,
    );
}

/// The large preview, 16:9, at most 42 percent of the window height.
fn hero(ui: &mut Ui, t: &Theme, app: &mut App, path: &std::path::Path, label: &str) {
    let w = ui.available_width();
    let max_h = (ui.ctx().content_rect().height() * 0.42).max(200.0);
    let h = (w * 9.0 / 16.0).min(max_h);
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    super::picture(ui, t, &mut app.thumbs, path, rect, true, 12);
    let p = ui.painter();
    let ts = parts::text_size(p, label, W::SemiBold, 12.0);
    let chip = Rect::from_min_size(
        rect.left_bottom() + vec2(12.0, -38.0),
        vec2(ts.x + 20.0, 26.0),
    );
    p.rect_filled(chip, CornerRadius::same(8), t.shade(170));
    parts::text(
        p,
        chip.center(),
        Align2::CENTER_CENTER,
        label,
        W::SemiBold,
        12.0,
        eframe::egui::Color32::WHITE,
    );
}

fn pinned_bar(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(pin) = app.settings.pin.clone() else {
        return;
    };
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    ui.painter()
        .rect_filled(r, CornerRadius::same(10), Theme::tint(t.gold, 0.12));
    let p = ui.painter();
    parts::icon(
        p,
        r.left_center() + vec2(18.0, 0.0),
        Icon::Pin,
        14.0,
        t.readable(t.gold, t.surface),
    );
    let name = pin.file_name().unwrap_or_default().to_string_lossy();
    let text = format!("{name} is pinned. The rotation is paused.");
    parts::text(
        p,
        r.left_center() + vec2(34.0, 0.0),
        Align2::LEFT_CENTER,
        &text,
        W::Medium,
        12.0,
        t.text,
    );
    let btn = Rect::from_min_size(r.right_center() - vec2(140.0, 14.5), vec2(132.0, 29.0));
    let mut child = ui.new_child(
        eframe::egui::UiBuilder::new()
            .max_rect(btn)
            .layout(Layout::right_to_left(Align::Center)),
    );
    if parts::button(
        &mut child,
        t,
        "Resume rotation",
        Btn::Secondary,
        Some(Icon::Play),
    )
    .clicked()
    {
        app.resume();
    }
}

/// Minutes between images, for sets that are not named by hour.
fn interval(ui: &mut Ui, t: &Theme, app: &mut App, every: u32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let lw = parts::text_size(ui.painter(), "Change every", W::Medium, 12.0).x;
        let (r, _) = ui.allocate_exact_size(vec2(lw + 32.0, 28.0), Sense::hover());
        parts::icon(
            ui.painter(),
            r.left_center() + vec2(8.0, 0.0),
            Icon::Clock,
            14.0,
            t.subtle,
        );
        parts::text(
            ui.painter(),
            r.left_center() + vec2(22.0, 0.0),
            Align2::LEFT_CENTER,
            "Change every",
            W::Medium,
            12.0,
            t.subtle,
        );
        for m in EVERY_CHOICES {
            let label = every_label(m);
            let on = m == every;
            let tw = parts::text_size(ui.painter(), &label, W::SemiBold, 12.0).x;
            let (r, resp) = ui.allocate_exact_size(vec2(tw + 20.0, 28.0), Sense::click());
            let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
            let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
            let fill = if on {
                Theme::tint(t.iris, 0.18)
            } else {
                t.surface.lerp_to_gamma(t.overlay, hover)
            };
            ui.painter().rect_filled(r, CornerRadius::same(7), fill);
            let c = if on {
                t.iris
            } else {
                t.subtle.lerp_to_gamma(t.text, hover)
            };
            parts::text(
                ui.painter(),
                r.center(),
                Align2::CENTER_CENTER,
                &label,
                W::SemiBold,
                12.0,
                c,
            );
            if resp.clicked() && !on {
                app.set_every(m);
            }
        }
    });
}

/// All images of the set. Iris marks the one due now, a text outline marks the preview.
fn grid(
    ui: &mut Ui,
    t: &Theme,
    app: &mut App,
    set: &Set,
    shown: &std::path::Path,
    due: &std::path::Path,
) {
    let w = ui.available_width();
    let gap = 10.0;
    let cols = ((w + gap) / (120.0 + gap)).floor().max(2.0);
    let cw = ((w - gap * (cols - 1.0)) / cols).floor();
    let ch = (cw * 9.0 / 16.0).round();
    let row_h = ch + 24.0;
    let rows = set.images.len().div_ceil(cols as usize);
    let (area, _) = ui.allocate_exact_size(vec2(w, rows as f32 * (row_h + gap)), Sense::hover());
    for (i, img) in set.images.iter().enumerate() {
        let (r, c) = (i / cols as usize, i % cols as usize);
        let min = area.min + vec2(c as f32 * (cw + gap), r as f32 * (row_h + gap));
        let rect = Rect::from_min_size(min, vec2(cw, ch));
        let resp = ui
            .interact(rect, Id::unique(("img", &img.path)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        super::picture(ui, t, &mut app.thumbs, &img.path, rect, false, 8);
        let p = ui.painter();
        let is_due = img.path == due;
        if img.path == shown {
            p.rect_stroke(
                rect.expand(2.0),
                CornerRadius::same(10),
                Stroke::new(2.0, t.text),
                StrokeKind::Middle,
            );
        } else if resp.hovered() {
            p.rect_stroke(
                rect.expand(1.0),
                CornerRadius::same(9),
                Stroke::new(1.0, t.hl_high),
                StrokeKind::Middle,
            );
        }
        let label = match img.hour {
            Some(h) => format!("{h:02}:00"),
            None => parts::fit(p, &img.name, W::Medium, 11.0, cw - 16.0),
        };
        let lc = if is_due { t.iris } else { t.subtle };
        let lp = pos2(rect.min.x + 2.0, rect.max.y + 12.0);
        let lr = parts::text(p, lp, Align2::LEFT_CENTER, &label, W::SemiBold, 11.0, lc);
        if is_due {
            p.circle_filled(pos2(lr.max.x + 8.0, lr.center().y), 3.0, t.iris);
        }
        if resp.clicked() {
            app.preview = Some(img.path.clone());
        }
        if resp.double_clicked() {
            app.pin(img.path.clone());
        }
    }
}
