use eframe::egui::{
    Align, Align2, CornerRadius, CursorIcon, Id, Layout, Rect, ScrollArea, Sense, Ui, UiBuilder,
    vec2,
};

use crate::app::App;
use crate::library::Kind;
use crate::settings::Mode;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, layout, motion};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    topbar(ui, t, app);
    ui.add_space(18.0);
    let avail = ui.available_rect_before_wrap();
    if app.settings.mode == Mode::Picture {
        column(ui, avail, "pictures", |ui| {
            super::pictures::show(ui, t, app)
        });
        return;
    }
    let (left, right) = layout::split(avail, 290.0, 24.0, 390.0);
    column(ui, left, "sets", |ui| super::sets::show(ui, t, app));
    column(ui, right, "detail", |ui| super::detail::show(ui, t, app));
}

fn column(ui: &mut Ui, rect: Rect, id: &str, add: impl FnOnce(&mut Ui)) {
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    ScrollArea::vertical()
        .id_salt(id)
        .auto_shrink([false, false])
        .show(&mut child, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            add(ui);
            ui.add_space(18.0);
        });
}

/// "lakeside · by hour · next 15:00", or the picture.
fn subtitle(app: &App) -> String {
    let s = &app.settings;
    if s.mode == Mode::Picture {
        return s.picture.label();
    }
    let Some(set) = app.sets.iter().find(|x| x.name == s.set) else {
        return "No set chosen".into();
    };
    let mut parts = vec![set.name.clone()];
    parts.push(match set.kind {
        Kind::ByHour => "by hour".into(),
        Kind::Cycle => format!("every {}", every_label(s.every)),
    });
    let now = app.now();
    if let Some(next) = set.next_change(now, s.every) {
        let fmt = if next.date_naive() == now.date_naive() {
            "%H:%M"
        } else {
            "%a %H:%M"
        };
        parts.push(format!("next {}", next.format(fmt)));
    }
    parts.join(" · ")
}

pub fn every_label(min: u32) -> String {
    match min {
        1440 => "day".into(),
        m if m % 60 == 0 => format!("{} h", m / 60),
        m => format!("{m} min"),
    }
}

fn topbar(ui: &mut Ui, t: &Theme, app: &mut App) {
    let sub = subtitle(app);
    let narrow = ui.available_width() < 700.0;
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 40.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let (mark, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
            parts::brand(ui.painter(), t, mark);
            ui.add_space(12.0);
            let keep = match app.settings.mode {
                _ if narrow => 210.0,
                Mode::Picture => 420.0,
                Mode::Timed => 540.0,
            };
            layout::title(ui, t, "Backdrop", &sub, keep);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let (r, _) = ui.allocate_exact_size(vec2(29.0, 29.0), Sense::hover());
                let theme = parts::icon_button(
                    ui,
                    t,
                    Id::unique("theme"),
                    r,
                    Icon::Gear,
                    app.theme_menu,
                    false,
                )
                .on_hover_text("Settings");
                app.theme_button = theme.rect;
                if theme.clicked() {
                    app.theme_menu = !app.theme_menu;
                }
                let (r, _) = ui.allocate_exact_size(vec2(29.0, 29.0), Sense::hover());
                if parts::icon_button(ui, t, Id::unique("refresh"), r, Icon::Refresh, false, false)
                    .on_hover_text("Read the folders again")
                    .clicked()
                {
                    app.rescan();
                }
                if parts::button(ui, t, "Open folder", Btn::Secondary, Some(Icon::Folder))
                    .on_hover_text(app.settings.library.display().to_string())
                    .clicked()
                {
                    app.open_folder();
                }
                if !narrow {
                    rotation_status(ui, t, app);
                    ui.add_space(6.0);
                    mode_switch(ui, t, app);
                }
            });
        },
    );
    if narrow {
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 40.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                mode_switch(ui, t, app);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    rotation_status(ui, t, app)
                });
            },
        );
    }
}

/// Shows whether `backdrop --daemon` runs. Without it the image changes only on --apply.
fn rotation_status(ui: &mut Ui, t: &Theme, app: &mut App) {
    if app.settings.mode == Mode::Picture {
        return;
    }
    if app.rotating {
        let (r, _) = ui.allocate_exact_size(vec2(92.0, 29.0), Sense::hover());
        let tag = parts::tag(ui.painter(), t, r.left_center(), "Rotating", t.pine);
        parts::icon(
            ui.painter(),
            tag.right_center() + vec2(10.0, 0.0),
            Icon::Clock,
            13.0,
            t.muted,
        );
        return;
    }
    if parts::button(ui, t, "Start rotation", Btn::Secondary, Some(Icon::Play))
        .on_hover_text("Runs backdrop --daemon, which changes the image on time")
        .clicked()
    {
        app.start_rotation();
    }
}

/// One picture or a set that changes with the time. The selected side gets a brighter fill.
fn mode_switch(ui: &mut Ui, t: &Theme, app: &mut App) {
    let modes = [
        (Mode::Picture, "Picture"),
        (Mode::Timed, "Changes with time"),
    ];
    let widths: Vec<f32> = modes
        .iter()
        .map(|(_, l)| parts::text_size(ui.painter(), l, W::SemiBold, 12.0).x + 26.0)
        .collect();
    let (r, _) =
        ui.allocate_exact_size(vec2(widths.iter().sum::<f32>() + 6.0, 32.0), Sense::hover());
    ui.painter()
        .rect_filled(r, CornerRadius::same(9), t.surface);
    let mut x = r.min.x + 3.0;
    for ((mode, label), w) in modes.into_iter().zip(widths) {
        let seg = Rect::from_min_size(eframe::egui::pos2(x, r.min.y + 3.0), vec2(w, 26.0));
        x += w;
        let resp = ui
            .interact(seg, Id::unique(("mode", label)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let on = app.settings.mode == mode;
        let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
        let fill = if on {
            t.overlay
        } else {
            t.surface.lerp_to_gamma(t.overlay, hover * 0.5)
        };
        ui.painter().rect_filled(seg, CornerRadius::same(7), fill);
        let c = if on { t.text } else { t.subtle };
        parts::text(
            ui.painter(),
            seg.center(),
            Align2::CENTER_CENTER,
            label,
            W::SemiBold,
            12.0,
            c,
        );
        if resp.clicked() {
            app.set_mode(mode);
        }
    }
}
