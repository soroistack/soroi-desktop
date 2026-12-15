use eframe::egui::{Align2, CornerRadius, CursorIcon, Id, Rect, Sense, Stroke, Ui, pos2, vec2};

use crate::app::App;
use crate::folder;
use crate::info;
use crate::settings::SLIDE_CHOICES;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, motion};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    let ctx = ui.ctx().clone();
    let p = ui.painter().clone();
    p.hline(rect.x_range(), rect.max.y - 0.5, Stroke::new(1.0, t.hl_low));
    let cy = rect.center().y;

    // Right side, from the edge inwards.
    let mut x = rect.max.x - 16.0;
    let theme_r = slot(&mut x, cy, 30.0);
    app.theme_button = theme_r;
    if parts::icon_button(
        ui,
        t,
        Id::unique("theme"),
        theme_r,
        Icon::Gear,
        app.theme_menu,
    )
    .on_hover_text("Settings")
    .clicked()
    {
        app.theme_menu = !app.theme_menu;
    }
    let has = app.current().is_some();
    let r = slot(&mut x, cy, 30.0);
    if parts::icon_button(ui, t, Id::unique("full"), r, Icon::Expand, false)
        .on_hover_text("Fullscreen (F)")
        .clicked()
    {
        app.toggle_fullscreen(&ctx);
    }
    let r = slot(&mut x, cy, 30.0);
    if parts::icon_button(
        ui,
        t,
        Id::unique("details"),
        r,
        Icon::Info,
        app.settings.details,
    )
    .on_hover_text("Details (I)")
    .clicked()
    {
        app.toggle_details();
    }
    let r = slot(&mut x, cy, 30.0);
    if parts::icon_button(
        ui,
        t,
        Id::unique("strip"),
        r,
        Icon::Strip,
        app.settings.strip,
    )
    .on_hover_text("Filmstrip (T)")
    .clicked()
    {
        app.toggle_strip();
    }
    let r = slot(&mut x, cy, 30.0);
    if parts::icon_button(ui, t, Id::unique("grid"), r, Icon::Grid, app.grid)
        .on_hover_text("Grid (G)")
        .clicked()
    {
        app.toggle_grid();
    }
    let playing = app.slideshow.is_some();
    let r = slot(&mut x, cy, 30.0);
    let ic = if playing { Icon::Pause } else { Icon::Play };
    if parts::icon_button(ui, t, Id::unique("play"), r, ic, playing)
        .on_hover_text("Slideshow (S)")
        .clicked()
    {
        app.toggle_slideshow();
    }
    let r = slot(&mut x, cy, 30.0);
    if parts::icon_button(ui, t, Id::unique("rotate"), r, Icon::Rotate, false)
        .on_hover_text("Rotate (R, Shift+R)")
        .clicked()
    {
        app.view.turn(true);
    }
    if has {
        let r = slot(&mut x, cy, 30.0);
        let open = app.export.is_some();
        if parts::icon_button(ui, t, Id::unique("export"), r, Icon::Export, open)
            .on_hover_text("Optimize or convert (E)")
            .clicked()
        {
            app.open_export();
        }
        let r = slot(&mut x, cy, 30.0);
        if parts::icon_button(ui, t, Id::unique("copy"), r, Icon::Copy, false)
            .on_hover_text("Copy image (Ctrl+C)")
            .clicked()
        {
            app.copy(&ctx);
        }
    }
    x -= 10.0;

    if has && let Some(f) = app.frame {
        let r = slot(&mut x, cy, 30.0);
        if parts::icon_button(ui, t, Id::unique("zin"), r, Icon::ZoomIn, false)
            .on_hover_text("Zoom in (+)")
            .clicked()
        {
            app.view.zoom_by(&f, 1.25, f.area.center());
        }
        let zoom = app.view.zoom(&f);
        let label = if app.view.zoom.is_none() {
            format!("Fit {:.0}%", zoom * 100.0)
        } else {
            format!("{:.0}%", zoom * 100.0)
        };
        let w = parts::text_size(&p, "Fit 100%", W::SemiBold, 12.0).x + 18.0;
        let r = slot(&mut x, cy, w);
        let resp = ui
            .interact(r, Id::unique("zoom"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("Fit (0) or real size (1)");
        let hover = motion::toggle(&ctx, resp.id.with("hover"), resp.hovered());
        p.rect_filled(r, CornerRadius::same(8), t.hl_low.gamma_multiply(hover));
        parts::text(
            &p,
            r.center(),
            Align2::CENTER_CENTER,
            &label,
            W::SemiBold,
            12.0,
            t.subtle,
        );
        if resp.clicked() {
            if app.view.zoom.is_none() && zoom < 1.0 {
                app.view.set_zoom(&f, 1.0, f.area.center());
            } else {
                app.view.reset();
            }
        }
        let r = slot(&mut x, cy, 30.0);
        if parts::icon_button(ui, t, Id::unique("zout"), r, Icon::ZoomOut, false)
            .on_hover_text("Zoom out (-)")
            .clicked()
        {
            app.view.zoom_by(&f, 0.8, f.area.center());
        }
    }
    if playing {
        x -= 6.0;
        let label = format!("Every {} s", app.settings.slide);
        let w = parts::text_size(&p, &label, W::SemiBold, 11.0).x + 16.0;
        let r = slot(&mut x, cy, w);
        let tag = parts::tag(&p, t, r.left_center(), &label, t.iris);
        let resp = ui
            .interact(tag, Id::unique("slide"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("Change the slide time");
        if resp.clicked() {
            let i = SLIDE_CHOICES
                .iter()
                .position(|s| *s == app.settings.slide)
                .map_or(0, |i| (i + 1) % SLIDE_CHOICES.len());
            app.set_slide(SLIDE_CHOICES[i]);
        }
    }
    let right_edge = x - 12.0;

    // Left side: brand, file name and a line of facts.
    let brand = Rect::from_min_size(pos2(rect.min.x + 18.0, cy - 13.0), vec2(26.0, 26.0));
    parts::brand(&p, t, brand);
    let left = brand.max.x + 12.0;
    let max = (right_edge - left).max(40.0);
    let Some(path) = app.current().cloned() else {
        parts::text(
            &p,
            pos2(left, cy),
            Align2::LEFT_CENTER,
            "Pinhole",
            W::SemiBold,
            14.0,
            t.text,
        );
        return;
    };
    let name = parts::fit(&p, &folder::name(&path), W::SemiBold, 14.0, max);
    parts::text(
        &p,
        pos2(left, cy - 8.0),
        Align2::LEFT_CENTER,
        &name,
        W::SemiBold,
        14.0,
        t.text,
    );
    let mut facts = vec![format!("{} of {}", app.index + 1, app.folder.images.len())];
    if let Some(pic) = app.loader.get(&path) {
        facts.push(format!("{} × {}", pic.info.width, pic.info.height));
        facts.push(info::bytes(pic.info.bytes));
    }
    let line = parts::fit(&p, &facts.join("  ·  "), W::Medium, 11.5, max);
    parts::text(
        &p,
        pos2(left, cy + 10.0),
        Align2::LEFT_CENTER,
        &line,
        W::Medium,
        11.5,
        t.muted,
    );
}

/// Takes the next `w` wide slot to the left of `x`.
fn slot(x: &mut f32, cy: f32, w: f32) -> Rect {
    *x -= w;
    let r = Rect::from_min_size(pos2(*x, cy - 15.0), vec2(w, 30.0));
    *x -= 4.0;
    r
}
