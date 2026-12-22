use std::path::PathBuf;

use eframe::egui::{
    Align2, CornerRadius, CursorIcon, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

use crate::app::App;
use crate::backend::Effect;
use crate::builtin::{self, STILLS};
use crate::settings::Picture;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, font, layout};

struct Tile {
    picture: Picture,
    path: PathBuf,
    label: String,
}

/// One still picture: the one on the desktop, the built-in ones and the user's own.
pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let current = app.settings.picture.clone();
    let path = current.path();
    super::hero(ui, t, app, &path, "On your desktop");
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let mut row = ui.new_child(eframe::egui::UiBuilder::new().max_rect(r));
    let hint = "Click a picture to change it";
    layout::title(&mut row, t, &current.label(), hint, 0.0);
    if cfg!(not(target_os = "macos")) {
        let choices: Vec<(String, bool)> = Effect::ALL
            .iter()
            .map(|e| (e.label().to_string(), *e == app.settings.effect))
            .collect();
        if let Some(i) = super::chips(ui, t, Icon::Layers, "Effect", &choices) {
            app.set_effect(Effect::ALL[i]);
        }
    }
    ui.add_space(4.0);

    super::heading(ui, t, "Built-in", &STILLS.len().to_string());
    let built: Vec<Tile> = STILLS
        .iter()
        .map(|s| Tile {
            picture: Picture::Builtin(s.key.to_string()),
            path: builtin::still_path(s.key),
            label: s.label.to_string(),
        })
        .collect();
    grid(ui, t, app, &built, &current);

    ui.add_space(4.0);
    let mut own: Vec<Tile> = app
        .pictures
        .iter()
        .map(|i| Tile {
            picture: Picture::File(i.path.clone()),
            path: i.path.clone(),
            label: i.name.clone(),
        })
        .collect();
    // A picture from elsewhere, like one from a set, shows here so the selection stays visible.
    if let Picture::File(p) = &current
        && !own.iter().any(|tile| &tile.path == p)
    {
        own.insert(
            0,
            Tile {
                picture: current.clone(),
                path: p.clone(),
                label: current.label(),
            },
        );
    }
    let lib = app.settings.library.display().to_string();
    super::heading(ui, t, "Your pictures", &lib);
    if own.is_empty() {
        empty(ui, t);
    } else {
        grid(ui, t, app, &own, &current);
    }
}

fn grid(ui: &mut Ui, t: &Theme, app: &mut App, tiles: &[Tile], current: &Picture) {
    let w = ui.available_width();
    let gap = 12.0;
    let cols = ((w + gap) / (240.0 + gap)).floor().max(2.0);
    let cw = ((w - gap * (cols - 1.0)) / cols).floor();
    let ch = (cw * 9.0 / 16.0).round();
    let row_h = ch + 26.0;
    let rows = tiles.len().div_ceil(cols as usize);
    let (area, _) = ui.allocate_exact_size(vec2(w, rows as f32 * (row_h + gap)), Sense::hover());
    let mut picked = None;
    for (i, tile) in tiles.iter().enumerate() {
        let (r, c) = (i / cols as usize, i % cols as usize);
        let min = area.min + vec2(c as f32 * (cw + gap), r as f32 * (row_h + gap));
        let rect = Rect::from_min_size(min, vec2(cw, ch));
        let resp = ui
            .interact(rect, Id::unique(("picture", &tile.path)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        super::picture(ui, t, &mut app.thumbs, &tile.path, rect, false, 8);
        let on = &tile.picture == current;
        let p = ui.painter();
        if on {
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
        let label = parts::fit(p, &tile.label, W::SemiBold, 12.0, cw - 20.0);
        let lc = if on { t.iris } else { t.subtle };
        let lp = pos2(rect.min.x + 2.0, rect.max.y + 13.0);
        let lr = parts::text(p, lp, Align2::LEFT_CENTER, &label, W::SemiBold, 12.0, lc);
        if on {
            p.circle_filled(pos2(lr.max.x + 8.0, lr.center().y), 3.0, t.iris);
        }
        if resp.clicked() {
            picked = Some(tile.picture.clone());
        }
    }
    if let Some(p) = picked {
        app.set_picture(p);
    }
}

fn empty(ui: &mut Ui, t: &Theme) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, CornerRadius::same(10), t.surface);
    parts::icon(
        p,
        r.left_center() + vec2(24.0, 0.0),
        Icon::Folder,
        16.0,
        t.muted,
    );
    let g = p.layout(
        "Put images in this folder to see them here. Open folder is at the top.".into(),
        font(W::Medium, 12.0),
        t.muted,
        r.width() - 56.0,
    );
    let at = Align2::LEFT_CENTER.anchor_size(r.left_center() + vec2(44.0, 0.0), g.size());
    p.galley(at.min, g, t.muted);
}
