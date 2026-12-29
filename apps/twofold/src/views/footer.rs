use eframe::egui::{Align2, CornerRadius, CursorIcon, Id, Rect, Sense, Ui, pos2, vec2};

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
    Differences,
    Design,
    Reload,
    Copy,
}

/// The switches of the panes, with their keys. What does not matter for this change is left out.
pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, r: Rect) {
    let has = |wanted: fn(&Shows) -> bool| {
        Side::BOTH.into_iter().any(|s| app.view_of(app.at, s).is_some_and(|v| wanted(&v.shows)))
    };
    let (page, picture) = (has(|s| matches!(s, Shows::Page(_))), has(|s| matches!(s, Shows::Picture(_))));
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
        (live || picture, Act::Differences, "X", "Find differences".into(), false),
        (design, Act::Design, "D", "Design".into(), app.design),
        (true, Act::Reload, "R", "Reload".into(), false),
    ];
    let mut act = None;
    let copy = item(ui, t, r, None, Act::Copy, "Y", "Copy notes", false, &mut act);
    let mut x = r.min.x + GAP - 2.0;
    for (_, what, key, label, on) in items.into_iter().filter(|i| i.0) {
        let place = item_size(ui, key, &label);
        if x + place > copy.min.x - 8.0 {
            break;
        }
        x = item(ui, t, r, Some(x), what, key, &label, on, &mut act).max.x + 2.0;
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
        Some(Act::Differences) => app.want_compare = true,
        Some(Act::Design) => app.design = !app.design,
        Some(Act::Reload) => app.reload(),
        Some(Act::Copy) => app.copy_notes(&ui.ctx().clone()),
        None => {}
    }
}

fn item_size(ui: &Ui, key: &str, label: &str) -> f32 {
    kbd_size(ui.painter(), key).x + text_size(ui.painter(), label, W::Medium, 12.5).x + 22.0
}

/// Without `x`, it is at the right end.
#[allow(clippy::too_many_arguments)]
fn item(
    ui: &mut Ui,
    t: &Theme,
    r: Rect,
    x: Option<f32>,
    what: Act,
    key: &str,
    label: &str,
    on: bool,
    act: &mut Option<Act>,
) -> Rect {
    let width = item_size(ui, key, label);
    let x = x.unwrap_or(r.max.x - GAP + 2.0 - width);
    let place = Rect::from_min_size(pos2(x, r.center().y - 14.0), vec2(width, 28.0));
    let response = ui
        .interact(place, Id::unique(("footer", what as u8)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), response.id.with("hover"), response.hovered());
    let lit = motion::toggle(ui.ctx(), response.id.with("on"), on);
    let p = ui.painter();
    p.rect_filled(place, CornerRadius::same(7), t.hl_med.gamma_multiply((0.55 * lit + 0.45 * hover).min(1.0)));
    let k = kbd(p, t, pos2(x + 8.0, place.center().y), key);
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
