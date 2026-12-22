use eframe::egui::{Align2, Color32, CornerRadius, Rect, Sense, Ui, UiBuilder, pos2, vec2};

use super::{page_head, section, select};
use crate::app::{App, Popup};
use crate::theme::parts;
use crate::theme::{Theme, W, layout};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    page_head(ui, t, "Default apps", "Which app opens links, folders and files. Saved in ~/.config/mimeapps.list.");
    let Some(s) = app.snap.clone() else { return };
    section(ui, t, "Opens with", None);
    for c in &s.apps {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
        let p = ui.painter().clone();
        p.rect_filled(r, CornerRadius::same(8), t.overlay);
        let current = c.current.as_ref().and_then(|id| c.apps.iter().find(|a| a.id == *id));
        let icon_r = Rect::from_center_size(pos2(r.min.x + 30.0, r.center().y), vec2(30.0, 30.0));
        app_icon(ui, t, app, icon_r, current.map(|a| (a.icon.as_str(), a.name.as_str())));
        let label = match (current, &c.current) {
            (Some(a), _) => a.name.clone(),
            (None, Some(id)) => id.trim_end_matches(".desktop").to_string(),
            (None, None) if c.apps.is_empty() => "No app installed".into(),
            (None, None) => "Not set".into(),
        };
        let least = if r.width() < super::NARROW_ROW { 170.0 } else { 220.0 };
        let w = (r.width() * 0.42).clamp(least, 340.0);
        for (dy, s, face, size, c) in [(-9.0, c.cat.label(), W::SemiBold, 13.0, t.text), (9.0, c.cat.note(), W::Medium, 11.0, t.muted)] {
            let g = layout::cut(&p, s, face, size, c, r.width() - w - 80.0);
            p.galley(Align2::LEFT_CENTER.anchor_size(pos2(r.min.x + 56.0, r.center().y + dy), g.size()).min, g, c);
        }
        let sel = Rect::from_min_max(pos2(r.max.x - w - 12.0, r.min.y), pos2(r.max.x - 12.0, r.max.y));
        ui.scope_builder(UiBuilder::new().max_rect(sel).layout(eframe::egui::Layout::left_to_right(eframe::egui::Align::Center)), |ui| {
            let open = app.popup.as_ref().is_some_and(|(p, _)| *p == Popup::App(c.cat));
            let n = c.apps.len();
            let resp = select(ui, t, &format!("{label}  ·  {n} app{}", if n == 1 { "" } else { "s" }), w, open);
            if resp.clicked() && !c.apps.is_empty() {
                app.open_popup(Popup::App(c.cat), resp.rect);
            }
        });
        ui.add_space(8.0);
    }
}

/// The app's theme icon, or its first letter on a tile while it loads or when the theme has none.
pub fn app_icon(ui: &Ui, t: &Theme, app: &mut App, r: Rect, a: Option<(&str, &str)>) {
    let p = ui.painter();
    let tex = a.and_then(|(icon, _)| app.icons.as_mut().and_then(|ic| ic.get(ui.ctx(), "", icon, r.width())));
    match tex {
        Some(tex) => {
            p.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => {
            p.rect_filled(r, CornerRadius::same(8), t.hl_low);
            let letter = a.and_then(|(_, n)| n.chars().next()).map(|c| c.to_uppercase().to_string()).unwrap_or("?".into());
            parts::text(p, r.center(), Align2::CENTER_CENTER, &letter, W::Bold, r.width() * 0.45, t.subtle);
        }
    }
}
