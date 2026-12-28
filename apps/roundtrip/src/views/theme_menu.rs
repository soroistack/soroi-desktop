use eframe::egui::{
    self, Align2, CornerRadius, CursorIcon, Id, Margin, Order, Rect, ScrollArea, Sense, Stroke, Ui, pos2, vec2,
};

use crate::app::App;
use crate::theme::parts::{self, Icon};
use crate::theme::{Choice, Palette, Theme, W};

pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let anchor = app.theme_button;
    if anchor == Rect::NOTHING {
        return;
    }
    let system = app.system_palette(ctx);
    let detected = app.system_detected();
    let current = app.settings.theme;
    let mut pick = None;
    let mut crash = app.settings.crash_reports;
    let mut reports = soroi_desktop_report::Rows::default();
    let area = egui::Area::new(Id::unique("theme-menu"))
        .order(Order::Foreground)
        .pivot(Align2::RIGHT_TOP)
        .constrain_to(ctx.content_rect().shrink(8.0))
        .fixed_pos(pos2(anchor.right(), anchor.bottom() + 8.0))
        .show(ctx, |ui| {
            parts::float_frame(t).inner_margin(Margin::same(6)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let room = ctx.content_rect().bottom() - anchor.bottom() - 32.0;
                ui.set_max_height(room);
                ScrollArea::vertical().max_height(room).show(ui, |ui| {
                    let p = ui.painter().clone();
                    let (head, _) = ui.allocate_exact_size(vec2(300.0, 30.0), Sense::hover());
                    parts::text(
                        &p,
                        head.left_center() + vec2(10.0, 0.0),
                        Align2::LEFT_CENTER,
                        "Theme",
                        W::SemiBold,
                        13.0,
                        t.text,
                    );
                    let note = if detected {
                        format!("{}, from GTK", system.label())
                    } else {
                        format!("{} for {} mode", system.label(), if system.theme().dark { "dark" } else { "light" })
                    };
                    if row(ui, t, &system.theme(), "System", &note, current == Choice::System).clicked() {
                        pick = Some(Choice::System);
                    }
                    let (sep, _) = ui.allocate_exact_size(vec2(300.0, 9.0), Sense::hover());
                    p.hline(sep.x_range().shrink(8.0), sep.center().y, Stroke::new(1.0, t.hl_med));
                    for palette in Palette::ALL {
                        let note = if palette.theme().dark { "Dark" } else { "Light" };
                        if row(ui, t, &palette.theme(), palette.label(), note, current == Choice::Fixed(palette))
                            .clicked()
                        {
                            pick = Some(Choice::Fixed(palette));
                        }
                    }
                    let (sep, _) = ui.allocate_exact_size(vec2(300.0, 9.0), Sense::hover());
                    p.hline(sep.x_range().shrink(8.0), sep.center().y, Stroke::new(1.0, t.hl_med));
                    reports = soroi_desktop_report::rows(ui, t, &mut crash, 300.0);
                });
            });
        });
    if let Some(c) = pick {
        app.set_theme(c);
    }
    if reports.toggled {
        app.set_crash_reports(crash);
    }
    if reports.report {
        app.bug.open();
        app.theme_menu = false;
    }
    // A click outside the menu and its button closes it.
    let clicked_outside = ctx.input(|i| i.pointer.any_click())
        && ctx
            .input(|i| i.pointer.interact_pos())
            .is_some_and(|pos| !area.response.rect.contains(pos) && !anchor.contains(pos));
    if clicked_outside {
        app.theme_menu = false;
    }
}

fn row(ui: &mut Ui, t: &Theme, swatch: &Theme, label: &str, note: &str, on: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(300.0, 40.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    if on {
        p.rect_filled(rect, CornerRadius::same(6), Theme::tint(t.iris, 0.12));
    } else if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(6), t.hl_med.gamma_multiply(0.7));
    }
    let chip = Rect::from_min_size(pos2(rect.min.x + 10.0, rect.center().y - 11.0), vec2(40.0, 22.0));
    parts::swatch(p, t, swatch, chip);
    let x = chip.max.x + 12.0;
    let name_c = if on { t.iris } else { t.text };
    let r = parts::text(p, pos2(x, rect.center().y), Align2::LEFT_CENTER, label, W::SemiBold, 13.0, name_c);
    parts::text(p, pos2(r.max.x + 8.0, rect.center().y + 0.5), Align2::LEFT_CENTER, note, W::Medium, 11.0, t.muted);
    if on {
        parts::icon(p, pos2(rect.max.x - 16.0, rect.center().y), Icon::Check, 14.0, t.iris);
    }
    resp
}
