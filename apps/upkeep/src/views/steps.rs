//! What the person must do by hand, one line each: before an upgrade only when it cannot run without them,
//! after it the restart, the login or the files that finish it.

use eframe::egui::{Align, Frame, Layout, Margin, Rect, Sense, Ui, UiBuilder, pos2, vec2};

use super::level_color;
use crate::check::{After, Level, Report};
use crate::format;
use crate::risk::list;
use crate::theme::parts::{self, Btn};
use crate::theme::{Theme, W, font};

pub struct Step {
    level: Level,
    pub text: String,
    /// The packages or files it is about.
    items: Vec<String>,
    button: Option<(&'static str, Act)>,
}

#[derive(Clone)]
pub enum Act {
    Open(String),
    Merge,
}

pub fn before(r: &Report) -> Vec<Step> {
    r.notes
        .iter()
        .filter(|n| n.level == Level::Attention)
        .map(|n| Step {
            level: n.level,
            text: n.text.clone(),
            items: n.items.clone(),
            button: n.link.clone().map(|url| ("Read the post", Act::Open(url))),
        })
        .collect()
}

pub fn after(a: &After) -> Vec<Step> {
    let step = |text: String, items: &[String], button| Step { level: Level::Caution, text, items: items.to_vec(), button };
    let mut v = Vec::new();
    if let Some(pkgs) = &a.reboot {
        v.push(step("Reboot to finish the update".into(), pkgs, None));
    } else if !a.relog.is_empty() {
        v.push(step("Log out and in to finish the update".into(), &a.relog, None));
    }
    if !a.rebuild.is_empty() {
        let it = if a.rebuild.len() == 1 { "it" } else { "they" };
        v.push(step(format!("Rebuild {}, or {it} can fail to start", list(&a.rebuild, 3)), &a.rebuild, None));
    }
    if !a.pacnew.is_empty() {
        let text = format!("Merge {}", format::count(a.pacnew.len(), "new config file", "new config files"));
        v.push(step(text, &a.pacnew, Some(("Merge", Act::Merge))));
    }
    v
}

/// One box with a row per step. The hover lists the packages or files.
pub fn show(ui: &mut Ui, t: &Theme, steps: &[Step]) -> Option<Act> {
    let level = steps.iter().map(|s| s.level).max()?;
    let mut act = None;
    let frame = Frame::NONE.fill(Theme::tint(level_color(t, level), 0.12)).corner_radius(super::card::RADIUS).inner_margin(Margin { left: 16, right: 8, top: 4, bottom: 4 });
    frame.show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for s in steps {
            if row(ui, t, s) {
                act = s.button.as_ref().map(|b| b.1.clone());
            }
        }
    });
    act
}

/// True when the button is clicked.
fn row(ui: &mut Ui, t: &Theme, s: &Step) -> bool {
    let w = ui.available_width();
    let p = ui.painter().clone();
    let button_w = s.button.as_ref().map_or(0.0, |(label, _)| parts::text_size(&p, label, W::SemiBold, 12.0).x + 40.0);
    let g = p.layout(s.text.clone(), font(W::SemiBold, 13.0), t.text, w - 20.0 - button_w);
    let (r, resp) = ui.allocate_exact_size(vec2(w, (g.size().y + 16.0).max(36.0)), Sense::hover());
    p.circle_filled(pos2(r.min.x + 4.0, r.center().y), 4.0, level_color(t, s.level));
    p.galley(pos2(r.min.x + 20.0, r.center().y - g.size().y / 2.0), g, t.text);
    if !s.items.is_empty() {
        let mut shown: Vec<&str> = s.items.iter().take(12).map(String::as_str).collect();
        if s.items.len() > 12 {
            shown.push("…");
        }
        resp.on_hover_text(shown.join("\n"));
    }
    let Some((label, _)) = &s.button else { return false };
    let area = Rect::from_min_max(pos2(r.max.x - button_w, r.min.y), r.max);
    let mut child = ui.new_child(UiBuilder::new().max_rect(area).layout(Layout::right_to_left(Align::Center)));
    parts::button(&mut child, t, label, Btn::Secondary, None, None).clicked()
}
