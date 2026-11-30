use eframe::egui::{Align2, Color32, CornerRadius, CursorIcon, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use super::{chosen, grid, page_head, para, row, section};
use crate::app::App;
use crate::theme::parts;
use crate::theme::{Theme, W, motion};
use crate::worker::Change;

const SIZES: [u32; 5] = [16, 24, 32, 48, 64];

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    page_head(ui, t, "Cursor", "The pointer in apps and in Hyprland. It changes at once; some apps need a restart.");
    let Some(s) = app.snap.clone() else { return };
    let themes: Vec<_> = s.cursors.iter().filter(|c| c.xcursor).cloned().collect();

    section(ui, t, "Theme", Some(&format!("{} installed", themes.len())));
    grid(ui, themes.len(), 220.0, 104.0, |ui, i, r| {
        let th = &themes[i];
        let on = th.name == s.gtk.cursor;
        let resp = ui.interact(r, ui.scope_id().with(("cursor", &th.name)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
        let shapes = app.cursor_previews(ui.ctx(), &th.name, &th.dir);
        let p = ui.painter().clone();
        p.rect_filled(r, CornerRadius::same(10), t.overlay);
        let well = Rect::from_min_max(r.min + vec2(10.0, 10.0), pos2(r.max.x - 10.0, r.max.y - 36.0));
        p.rect_filled(well, CornerRadius::same(7), t.base);
        let step = well.width() / shapes.len() as f32;
        for (k, tex) in shapes.iter().enumerate() {
            let c = pos2(well.min.x + step * (k as f32 + 0.5), well.center().y);
            if let Some(tex) = tex {
                p.image(tex.id(), Rect::from_center_size(c, vec2(32.0, 32.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
        }
        parts::text(&p, pos2(r.min.x + 12.0, r.max.y - 18.0), Align2::LEFT_CENTER, &th.label, W::SemiBold, 12.5, t.text);
        if th.hyprcursor && !on {
            parts::text(&p, pos2(r.max.x - 12.0, r.max.y - 18.0), Align2::RIGHT_CENTER, "Hyprcursor too", W::Medium, 10.5, t.muted);
        }
        chosen(ui, t, r, on, hover);
        if resp.clicked() && !on {
            let (name, size) = (th.name.clone(), s.gtk.cursor_size);
            app.change(|x| x.gtk.cursor = name.clone(), Change::Cursor { theme: name.clone(), size });
        }
    });

    section(ui, t, "Size", None);
    row(ui, t, "Size", "In pixels at 100% scale. 24 is the usual size.", |ui| {
        let mut sizes = SIZES.to_vec();
        if !sizes.contains(&s.gtk.cursor_size) {
            sizes.push(s.gtk.cursor_size);
            sizes.sort();
        }
        for z in sizes {
            if parts::chip(ui, t, &z.to_string(), s.gtk.cursor_size == z).clicked() && s.gtk.cursor_size != z {
                let name = s.gtk.cursor.clone();
                app.change(|x| x.gtk.cursor_size = z, Change::Cursor { theme: name, size: z });
            }
        }
    });

    if s.has_hyprcursor() {
        section(ui, t, "In Hyprland", None);
        row(ui, t, "Hyprcursor theme", "Hyprland can draw its own cursor from a sharper hyprcursor theme. Apps keep the theme above.", |ui| {
            if parts::chip(ui, t, "Same as apps", s.hyprcursor.is_empty()).clicked() && !s.hyprcursor.is_empty() {
                let (name, size) = (s.gtk.cursor.clone(), s.gtk.cursor_size);
                app.change(|x| x.hyprcursor.clear(), Change::Cursor { theme: name, size });
            }
            for th in s.cursors.iter().filter(|c| c.hyprcursor && c.name != s.gtk.cursor) {
                let on = s.hyprcursor == th.name;
                if parts::chip(ui, t, &th.label, on).clicked() && !on {
                    let (name, size, hc) = (s.gtk.cursor.clone(), s.gtk.cursor_size, th.name.clone());
                    app.change(|x| x.hyprcursor = hc, Change::Cursor { theme: name, size });
                }
            }
        });
    }

    section(ui, t, "Try it", None);
    para(ui, t, "Point at each box to see that shape.");
    let w = ui.available_width();
    let (area, _) = ui.allocate_exact_size(vec2(w, 64.0), Sense::hover());
    let shapes = [
        ("Default", CursorIcon::Default),
        ("Link", CursorIcon::PointingHand),
        ("Text", CursorIcon::Text),
        ("Busy", CursorIcon::Wait),
        ("Move", CursorIcon::Move),
        ("Resize", CursorIcon::ResizeNwSe),
    ];
    let gap = 10.0;
    let bw = (w - gap * (shapes.len() - 1) as f32) / shapes.len() as f32;
    for (k, (label, icon)) in shapes.iter().enumerate() {
        let r = Rect::from_min_size(area.min + vec2(k as f32 * (bw + gap), 0.0), vec2(bw, 64.0));
        let resp = ui.interact(r, ui.scope_id().with(("try", k)), Sense::hover()).on_hover_cursor(*icon);
        let p = ui.painter();
        let stroke = if resp.hovered() { Stroke::new(1.5, t.iris) } else { Stroke::new(1.0, t.hl_med) };
        p.rect(r, CornerRadius::same(8), t.overlay, stroke, StrokeKind::Inside);
        parts::text(p, r.center(), Align2::CENTER_CENTER, label, W::SemiBold, 12.0, if resp.hovered() { t.text } else { t.subtle });
    }
}
