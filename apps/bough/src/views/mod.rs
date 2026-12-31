mod detail;
mod diff;
mod graph;
pub mod modal;
mod sidebar;
pub mod theme_menu;
mod toolbar;
mod work;

use eframe::egui::{
    Align2, Color32, CornerRadius, Id, Margin, Rect, Response, RichText, ScrollArea, Sense, TextEdit, Ui, UiBuilder,
    pos2, vec2,
};

use crate::app::{App, Sel};
use crate::repo::Kind;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font, motion};

const TOOLS_H: f32 = 54.0;
const HINTS_H: f32 = 32.0;
const HEAD_H: f32 = 68.0;
/// Below this width there is no room for the branches, the graph and the detail side by side.
const WIDE: f32 = 1000.0;
/// Below this width the branch list takes turns with the graph, and the detail goes under it.
const NARROW: f32 = 720.0;
/// Below this height a detail under the graph leaves too few commits.
const TALL: f32 = 700.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    if app.repo.is_none() {
        return welcome(ui, t, app, rect);
    }
    let (wide, tall) = (rect.width() >= WIDE, rect.height() >= TALL);
    // A low window of middle width keeps the detail at the side, and the branch list gives up its place.
    let stacked = !wide && (tall || rect.width() < NARROW);
    let narrow = !wide && (!tall || rect.width() < NARROW);
    // The keys for the search and the message lead back to the graph.
    app.refs_open &= !app.focus_search && !app.focus_message;
    let (side_w, detail_w) = if rect.width() < 1340.0 { (204.0, 308.0) } else { (232.0, 364.0) };
    let side = if !narrow {
        Rect::from_min_size(rect.min, vec2(side_w, rect.height()))
    } else if app.refs_open {
        rect
    } else {
        Rect::from_min_size(rect.min, vec2(rect.width(), HEAD_H))
    };
    ui.painter().rect_filled(side, CornerRadius::ZERO, t.surface);
    at(ui, side, "side", |ui| sidebar::show(ui, t, app, narrow));
    if narrow && app.refs_open {
        return;
    }
    let main = Rect::from_min_max(if narrow { side.left_bottom() } else { side.right_top() }, rect.max);
    let (mid, detail) = if stacked {
        main.split_top_bottom_at_fraction(0.56)
    } else {
        main.split_left_right_at_x(main.max.x - detail_w)
    };
    ui.painter().rect_filled(detail, CornerRadius::ZERO, t.surface);
    let tools = Rect::from_min_size(mid.min, vec2(mid.width(), TOOLS_H));
    at(ui, tools.shrink2(vec2(12.0, 0.0)), "tools", |ui| toolbar::show(ui, t, app));
    let hints_h = if narrow { 0.0 } else { HINTS_H };
    let body = Rect::from_min_max(pos2(mid.min.x, tools.max.y), pos2(mid.max.x, mid.max.y - hints_h));
    at(ui, body, "body", |ui| {
        ui.set_clip_rect(body);
        if app.open.is_some() { diff::show(ui, t, app) } else { graph::show(ui, t, app) }
    });
    if !narrow {
        let hints = Rect::from_min_max(pos2(mid.min.x + 14.0, body.max.y), mid.max);
        parts::hints(&ui.painter().with_clip_rect(hints), t, hints.left_center(), &app.key_hints());
    }
    at(ui, detail, "detail", |ui| match app.sel {
        Some(Sel::Wip) => work::show(ui, t, app),
        _ => detail::show(ui, t, app),
    });
}

/// The start page, when no repository is open.
fn welcome(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    let p = ui.painter().clone();
    let c = pos2(rect.center().x, (rect.center().y - 120.0).max(rect.min.y + 56.0));
    parts::brand(&p, t, Rect::from_center_size(c, vec2(64.0, 64.0)));
    let head = "Open a git repository";
    parts::text(&p, c + vec2(0.0, 62.0), Align2::CENTER_CENTER, head, W::Bold, 18.0, t.text);
    let line = "Drop a folder here, or start bough in one";
    parts::text(&p, c + vec2(0.0, 88.0), Align2::CENTER_CENTER, line, W::Medium, 13.0, t.muted);
    let w = (rect.width() - 32.0).min(440.0);
    let list = Rect::from_min_size(c + vec2(-w / 2.0, 118.0), vec2(w, rect.max.y - c.y - 130.0));
    at(ui, list, "recent", |ui| {
        ui.vertical_centered(|ui| {
            if parts::button(ui, t, "Pick a folder", Btn::Primary, Some(Icon::Folder), None).clicked() {
                app.pick_folder();
            }
        });
        ui.add_space(12.0);
        let hit = ScrollArea::vertical().show(ui, |ui| modal::recent(ui, t, app, "")).inner;
        if let Some(path) = hit {
            app.open_repo(&path);
        }
    });
}

/// Runs `f` in a child Ui at `rect`. The parent's cursor stays where it was.
pub fn at<R>(ui: &mut Ui, rect: Rect, salt: impl std::hash::Hash + std::fmt::Debug, f: impl FnOnce(&mut Ui) -> R) -> R {
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).id_salt(salt));
    child.spacing_mut().item_spacing = vec2(0.0, 0.0);
    f(&mut child)
}

/// The color of a lane in the graph.
pub fn lane_color(t: &Theme, i: u8) -> Color32 {
    let sea = t.pine.lerp_to_gamma(t.foam, 0.35);
    let c = [t.iris, t.foam, t.gold, t.rose, sea, t.love][i as usize % crate::graph::COLORS as usize];
    t.readable(c, t.base)
}

pub fn kind_color(t: &Theme, k: Kind) -> (Color32, &'static str) {
    match k {
        Kind::Added | Kind::Untracked => (t.foam, "A"),
        Kind::Modified => (t.gold, "M"),
        Kind::Deleted => (t.love, "D"),
        Kind::Renamed => (t.iris, "R"),
        Kind::Conflict => (t.love, "!"),
    }
}

/// A row that lights up under the pointer. `on` is the selected one.
pub fn row_fill(ui: &Ui, t: &Theme, r: Rect, resp: &Response, on: bool) {
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let fill = if on { Theme::tint(t.iris, 0.16) } else { t.hl_med.gamma_multiply(0.55 * hover) };
    if on || hover > 0.0 {
        ui.painter().rect_filled(r, CornerRadius::same(7), fill);
    }
}

/// One changed file: its state, name, folder and line counts. `right` keeps room for a button.
#[allow(clippy::too_many_arguments)]
pub fn file_row(
    ui: &Ui,
    t: &Theme,
    r: Rect,
    path: &str,
    orig: Option<&str>,
    kind: Kind,
    lines: Option<(u32, u32)>,
    right: f32,
) {
    let p = ui.painter();
    let y = r.center().y;
    let (c, letter) = kind_color(t, kind);
    let c = t.readable(c, t.surface);
    parts::text(p, pos2(r.min.x + 16.0, y), Align2::CENTER_CENTER, letter, W::MonoMedium, 11.5, c);
    let mut end = r.max.x - 10.0 - right;
    if let Some((add, del)) = lines {
        for (n, sign, c) in [(del, "-", t.love), (add, "+", t.foam)] {
            if n > 0 {
                let c = t.readable(c, t.surface);
                let s = format!("{sign}{n}");
                end = parts::text(p, pos2(end, y), Align2::RIGHT_CENTER, &s, W::MonoMedium, 11.0, c).min.x - 6.0;
            }
        }
    }
    let (name, dir) = crate::format::split_path(path);
    let x = r.min.x + 30.0;
    let nr = parts::cut(p, pos2(x, y), name, W::Medium, 13.0, t.text, end - x - 6.0);
    let dir = match orig {
        Some(o) => format!("from {o}"),
        None => dir.to_string(),
    };
    if !dir.is_empty() && end - nr.max.x > 40.0 {
        parts::cut(p, pos2(nr.max.x + 8.0, y + 0.5), &dir, W::Medium, 11.5, t.muted, end - nr.max.x - 14.0);
    }
}

/// The tone behind the text field `id`. Focus makes it brighter, no outline.
pub fn field_fill(ui: &Ui, t: &Theme, id: Id) -> Color32 {
    let k = motion::toggle(ui.ctx(), id.with("focus"), ui.memory(|m| m.has_focus(id)));
    t.hl_low.lerp_to_gamma(t.hl_med, 0.45 + 0.55 * k)
}

/// A one-line text field.
pub fn field(ui: &mut Ui, t: &Theme, rect: Rect, id: Id, text: &mut String, hint: &str, ic: Option<Icon>) -> Response {
    let p = ui.painter().clone();
    p.rect_filled(rect, CornerRadius::same(8), field_fill(ui, t, id));
    let mut left = 12.0;
    if let Some(ic) = ic {
        let c = if ui.memory(|m| m.has_focus(id)) { t.iris } else { t.muted };
        parts::icon(&p, pos2(rect.min.x + 17.0, rect.center().y), ic, 14.0, c);
        left = 32.0;
    }
    let inner =
        Rect::from_min_max(pos2(rect.min.x + left, rect.min.y + 1.0), pos2(rect.max.x - 12.0, rect.max.y - 1.0));
    let edit = TextEdit::singleline(text)
        .id(id)
        .frame(eframe::egui::Frame::NONE)
        .margin(Margin::ZERO)
        .hint_text(RichText::new(hint).font(font(W::Medium, 13.0)).color(t.muted))
        .font(font(W::Medium, 13.0))
        .text_color(t.text)
        .align(Align2::LEFT_CENTER)
        .desired_width(inner.width());
    ui.put(inner, edit)
}
