use eframe::egui::{
    Align2, CornerRadius, CursorIcon, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

use super::page::every_label;
use crate::app::App;
use crate::library::Kind;
use crate::settings::Mode;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, motion};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    super::heading(ui, t, "Sets", &app.sets.len().to_string());
    if app.sets.is_empty() {
        empty(ui, t, app);
        return;
    }
    let now = app.now();
    let every = app.settings.every;
    for i in 0..app.sets.len() {
        let set = app.sets[i].clone();
        let active = set.name == app.settings.set && app.settings.mode == Mode::Timed;
        let viewed = set.name == app.view;
        let w = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(vec2(w, 76.0), Sense::click());
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
        let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
        let fill = if viewed {
            t.overlay
        } else {
            t.surface.lerp_to_gamma(t.overlay, hover * 0.6)
        };
        let stroke = if viewed {
            Stroke::new(1.0, t.hl_high)
        } else {
            Stroke::NONE
        };
        ui.painter().rect(
            rect,
            CornerRadius::same(10),
            fill,
            stroke,
            StrokeKind::Inside,
        );
        let thumb = Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(107.0, 60.0));
        let shown = &set.images[set.index_at(now, every)].path;
        super::picture(ui, t, &mut app.thumbs, shown, thumb, false, 6);
        let p = ui.painter();
        let x = thumb.max.x + 12.0;
        let name = parts::fit(p, &set.name, W::SemiBold, 13.0, rect.max.x - x - 12.0);
        parts::text(
            p,
            pos2(x, rect.min.y + 22.0),
            Align2::LEFT_CENTER,
            &name,
            W::SemiBold,
            13.0,
            t.text,
        );
        let kind = match set.kind {
            Kind::ByHour => "By hour".to_string(),
            Kind::Cycle => format!("Every {}", every_label(every)),
        };
        let mut note = format!("{} · {}", set.images.len(), kind);
        if set.builtin {
            note.push_str(" · Built-in");
        }
        parts::text(
            p,
            pos2(x, rect.min.y + 40.0),
            Align2::LEFT_CENTER,
            &note,
            W::Medium,
            11.0,
            t.muted,
        );
        if active {
            parts::tag(p, t, pos2(x, rect.min.y + 59.0), "On now", t.pine);
        }
        if resp.clicked() {
            app.view = set.name.clone();
            app.preview = None;
        }
    }
    ui.add_space(6.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
    let p = ui.painter();
    let lib = app.settings.library.display().to_string();
    let lib = parts::fit(p, &lib, W::Medium, 11.0, r.width() - 22.0);
    parts::icon(
        p,
        r.left_center() + vec2(7.0, 0.0),
        Icon::Folder,
        13.0,
        t.muted,
    );
    parts::text(
        p,
        r.left_center() + vec2(22.0, 0.0),
        Align2::LEFT_CENTER,
        &lib,
        W::Medium,
        11.0,
        t.muted,
    );
}

fn empty(ui: &mut Ui, t: &Theme, app: &App) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 150.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, CornerRadius::same(10), t.surface);
    parts::icon(p, r.center() - vec2(0.0, 34.0), Icon::Layers, 22.0, t.muted);
    parts::text(
        p,
        r.center() - vec2(0.0, 6.0),
        Align2::CENTER_CENTER,
        "No sets yet",
        W::SemiBold,
        13.0,
        t.text,
    );
    let lib = parts::fit(
        p,
        &app.settings.library.display().to_string(),
        W::Medium,
        11.0,
        r.width() - 24.0,
    );
    parts::text(
        p,
        r.center() + vec2(0.0, 16.0),
        Align2::CENTER_CENTER,
        "Add a folder of images to",
        W::Medium,
        11.0,
        t.muted,
    );
    parts::text(
        p,
        r.center() + vec2(0.0, 32.0),
        Align2::CENTER_CENTER,
        &lib,
        W::Medium,
        11.0,
        t.subtle,
    );
}
