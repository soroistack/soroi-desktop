use eframe::egui::{Align2, CornerRadius, CursorIcon, Id, Pos2, Rect, Sense, Ui, pos2, vec2};

use super::GAP;
use crate::app::App;
use crate::review::{Shows, Side};
use crate::theme::parts::{kbd, kbd_size, text, text_size};
use crate::theme::{Theme, W, motion};

#[derive(Clone, Copy, PartialEq)]
enum Act {
    Flip,
    Boxes,
    Scroll,
    Both,
    Width,
    Design,
    Reload,
}

/// The switches of the panes, with their keys. What does not matter for this change is left out.
pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, r: Rect) {
    let has = |wanted: fn(&Shows) -> bool| {
        Side::BOTH.into_iter().any(|s| app.view_of(app.at, s).is_some_and(|v| wanted(&v.shows)))
    };
    let page = has(|s| matches!(s, Shows::Page(_)));
    let live = page || has(|s| matches!(s, Shows::Program(_)));
    let one_width = app.change().and_then(|c| c.width);
    let width = one_width.or(app.settings.width).map_or("Pane width".into(), |w| format!("{w} px wide"));
    let flip = match app.flip {
        None => "Side by side".to_string(),
        Some(_) => "One pane, Space flips".into(),
    };
    let design = app.change().is_some_and(|c| c.design.is_some());
    let items = [
        (true, Act::Flip, "F", flip, app.flip.is_some()),
        (true, Act::Boxes, "H", "Highlights".into(), app.settings.boxes),
        (page, Act::Scroll, "S", "Scroll together".into(), app.settings.scroll_together),
        (live, Act::Both, "M", "Act on both".into(), app.on_both()),
        (page && one_width.is_none(), Act::Width, "W", width, false),
        (design, Act::Design, "D", "Design".into(), app.design),
        (true, Act::Reload, "R", "Reload".into(), false),
    ];
    let end = feedback_link(ui, t, app, r);
    let mut act = None;
    let mut x = r.min.x + GAP - 2.0;
    for (_, what, key, label, on) in items.into_iter().filter(|i| i.0) {
        let place = item_size(ui, key, &label);
        if x + place > end {
            break;
        }
        x = item(ui, t, pos2(x, r.center().y), what, key, &label, on, &mut act).max.x + 2.0;
    }
    match act {
        Some(Act::Flip) => app.flip = if app.flip.is_some() { None } else { Some(Side::After) },
        Some(Act::Boxes) => app.set_boxes(!app.settings.boxes),
        Some(Act::Scroll) => {
            app.settings.scroll_together = !app.settings.scroll_together;
            app.settings.save();
        }
        Some(Act::Both) => app.both = Some(!app.on_both()),
        Some(Act::Width) => app.next_width(),
        Some(Act::Design) => app.design = !app.design,
        Some(Act::Reload) => app.reload(),
        None => {}
    }
}

fn feedback_link(ui: &mut Ui, t: &Theme, app: &mut App, r: Rect) -> f32 {
    let label = "Send feedback";
    let size = vec2(text_size(ui.painter(), label, W::Medium, 12.5).x + 16.0, 28.0);
    let place = Align2::RIGHT_CENTER.anchor_size(pos2(r.max.x - GAP, r.center().y), size);
    let response =
        ui.interact(place, Id::unique("feedback"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), response.id.with("hover"), response.hovered());
    let p = ui.painter();
    p.rect_filled(place, CornerRadius::same(7), t.hl_med.gamma_multiply(0.45 * hover));
    text(p, place.center(), Align2::CENTER_CENTER, label, W::Medium, 12.5, t.muted.lerp_to_gamma(t.text, hover));
    if response.clicked() {
        app.bug.open();
    }
    place.min.x
}

fn item_size(ui: &Ui, key: &str, label: &str) -> f32 {
    kbd_size(ui.painter(), key).x + text_size(ui.painter(), label, W::Medium, 12.5).x + 22.0
}

#[allow(clippy::too_many_arguments)]
fn item(
    ui: &mut Ui,
    t: &Theme,
    left: Pos2,
    what: Act,
    key: &str,
    label: &str,
    on: bool,
    act: &mut Option<Act>,
) -> Rect {
    let width = item_size(ui, key, label);
    let place = Rect::from_min_size(left - vec2(0.0, 14.0), vec2(width, 28.0));
    let response = ui
        .interact(place, Id::unique(("footer", what as u8)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), response.id.with("hover"), response.hovered());
    let lit = motion::toggle(ui.ctx(), response.id.with("on"), on);
    let p = ui.painter();
    p.rect_filled(place, CornerRadius::same(7), t.hl_med.gamma_multiply((0.55 * lit + 0.45 * hover).min(1.0)));
    let k = kbd(p, t, left + vec2(8.0, 0.0), key);
    text(
        p,
        pos2(k.max.x + 6.0, place.center().y),
        Align2::LEFT_CENTER,
        label,
        W::Medium,
        12.5,
        t.muted.lerp_to_gamma(t.text, lit.max(hover)),
    );
    if response.clicked() {
        *act = Some(what);
    }
    place
}
