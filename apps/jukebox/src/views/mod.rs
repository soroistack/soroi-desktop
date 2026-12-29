mod artist;
mod bar;
mod connect;
mod home;
mod keys;
mod list;
mod menu;
mod mixes;
mod now;
mod picker;
mod search;
mod settings;

use eframe::egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, Id, Image, Layout, Margin, Rect, Response, ScrollArea, Sense,
    TextEdit, Ui, UiBuilder, pos2, vec2,
};

use crate::app::{App, Page, PickKind};
use crate::fresh;
use crate::mixes::number;
use crate::model::{LIKED, Track, time};
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, font, motion};

const RAIL_W: f32 = 212.0;
/// The rail shows only icons in a narrow window.
const RAIL_NARROW: f32 = 60.0;
const BAR_H: f32 = 72.0;
/// The foot of the rail: Spotify's logo and the free space above it.
const LOGO_H: f32 = 33.0;
const ROW_H: f32 = 52.0;
const ROW_GAP: f32 = 2.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    if app.page == Page::Connect {
        at(ui, rect, "connect", Layout::top_down(Align::Min), |ui| connect::show(ui, t, app));
        return keys::overlay(ui.ctx(), t, app);
    }
    let narrow = rect.width() < 780.0;
    // The Now page has the controls itself.
    let bar_h = if app.page == Page::Now || app.now.track.is_none() { 0.0 } else { BAR_H };
    let body = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.max.y - bar_h));
    let rail = Rect::from_min_size(body.min, vec2(if narrow { RAIL_NARROW } else { RAIL_W }, body.height()));
    let main = Rect::from_min_max(pos2(rail.max.x, body.min.y), body.max);
    ui.painter().rect_filled(rail, CornerRadius::ZERO, t.surface);
    let pad = if narrow { 8.0 } else { 14.0 };
    at(ui, rail.shrink2(vec2(pad, 18.0)), "rail", Layout::top_down(Align::Min), |ui| rail_ui(ui, t, app, narrow));
    let side = if narrow { 18.0 } else { 28.0 };
    let bottom = if bar_h > 0.0 { 0.0 } else { 18.0 };
    let inner = Rect::from_min_max(main.min + vec2(side, 20.0), main.max - vec2(side - 4.0, bottom));
    if app.page == Page::Now && now::beside(inner.size()) {
        now::backdrop(ui, t, app, main);
    }
    at(ui, inner, "main", Layout::top_down(Align::Min), |ui| match app.page.clone() {
        Page::Home => home::show(ui, t, app),
        Page::Now => now::show(ui, t, app),
        Page::Search => search::show(ui, t, app),
        Page::List(key) => list::show(ui, t, app, &key),
        Page::Artist(uri) => artist::show(ui, t, app, &uri),
        Page::Mixes => mixes::show(ui, t, app),
        Page::Settings => settings::show(ui, t, app),
        Page::Connect => {}
    });
    if bar_h > 0.0 {
        let r = Rect::from_min_max(pos2(rect.min.x, body.max.y), rect.max);
        at(ui, r, "bar", Layout::left_to_right(Align::Center), |ui| bar::show(ui, t, app));
    }
    picker::show(ui.ctx(), t, app);
    keys::overlay(ui.ctx(), t, app);
}

fn rail_ui(ui: &mut Ui, t: &Theme, app: &mut App, narrow: bool) {
    ui.spacing_mut().item_spacing.y = 2.0;
    let p = ui.painter().clone();
    let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let x = if narrow { head.center().x - 13.0 } else { head.min.x + 4.0 };
    let mark = Rect::from_min_size(pos2(x, head.center().y - 13.0), vec2(26.0, 26.0));
    parts::brand(&p, t, mark);
    if !narrow {
        let at = pos2(mark.max.x + 10.0, head.center().y);
        parts::text(&p, at, Align2::LEFT_CENTER, "Jukebox", W::Bold, 16.0, t.text);
    }
    ui.add_space(16.0);
    let items = [
        (Page::Home, Icon::Home, "Home", "Ctrl 1"),
        (Page::Now, Icon::Note, "Now playing", "Ctrl 2"),
        (Page::Search, Icon::Search, "Search", "/"),
        (Page::List(LIKED.into()), Icon::Saved, "Liked songs", "Ctrl 4"),
        (Page::Mixes, Icon::Bars, "Mixes", "Ctrl 5"),
        (Page::Settings, Icon::Gear, "Settings", "Ctrl 6"),
    ];
    // An album or an artist lights up the page it was opened from.
    let here = app.back.iter().chain([&app.page]).rev().find(|p| items.iter().any(|i| i.0 == **p)).cloned();
    for (page, ic, label, key) in items {
        let on = here.as_ref() == Some(&page);
        let tip = if narrow { format!("{label}  {key}") } else { key.to_string() };
        if nav(ui, t, ic, label, on, narrow).on_hover_text(tip).clicked() {
            app.open(page);
        }
    }
    let area = ui.available_rect_before_wrap();
    spotify(ui, t, app, area, narrow);
    let foot = Rect::from_min_size(pos2(area.min.x, area.max.y - LOGO_H - 32.0), vec2(area.width(), 32.0));
    if narrow {
        let r = Rect::from_min_size(area.min, vec2(area.width(), 36.0));
        let lists = at(ui, r, "lists", Layout::top_down(Align::Min), |ui| nav(ui, t, Icon::List, "", false, true));
        if lists.on_hover_text("Playlists  P").clicked() {
            app.open_picker(PickKind::Playlists);
        }
    } else {
        let mid = Rect::from_min_max(area.min + vec2(0.0, 14.0), pos2(area.max.x, foot.min.y - 8.0));
        if mid.height() > 60.0 {
            at(ui, mid, "playlists", Layout::top_down(Align::Min), |ui| playlists(ui, t, app));
        }
    }
    // The logo has to stay in a low window. The ? key still works there.
    if foot.min.y < area.min.y + if narrow { 36.0 } else { 0.0 } {
        return;
    }
    let resp = ui.interact(foot, ui.scope_id().with("keys"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    parts::focus_ring(&p, t, foot, 8, &resp);
    let c = if resp.hovered() { t.text } else { t.muted };
    if narrow {
        parts::text(&p, foot.center(), Align2::CENTER_CENTER, "?", W::MonoMedium, 13.0, c);
    } else {
        let y = foot.center().y;
        parts::text(&p, pos2(foot.min.x + 8.0, y), Align2::LEFT_CENTER, "Shortcuts", W::Medium, 12.0, c);
        parts::text(&p, pos2(foot.max.x - 8.0, y), Align2::RIGHT_CENTER, "?", W::MonoMedium, 11.5, t.muted);
    }
    if resp.on_hover_text("All keyboard shortcuts").clicked() {
        app.show_keys = true;
    }
}

/// Spotify's rules: its logo stands with its songs and covers, in white on dark and black on light colors,
/// at least 70 px wide, or 21 px for the icon.
fn spotify(ui: &Ui, t: &Theme, app: &App, area: Rect, narrow: bool) {
    let logo = &app.logo[narrow as usize];
    let size = logo.size_vec2() / 2.0;
    let x = if narrow { area.center().x - size.x / 2.0 } else { area.min.x + 8.0 };
    let tint = if t.dark { Color32::WHITE } else { Color32::BLACK };
    let rect = Rect::from_min_size(pos2(x, area.max.y - size.y), size);
    Image::new((logo.id(), size)).tint(tint).paint_at(ui, rect);
}

fn playlists(ui: &mut Ui, t: &Theme, app: &mut App) {
    let lists = app.sidebar();
    if !app.connected || lists.is_empty() {
        return;
    }
    ui.spacing_mut().item_spacing.y = 2.0;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    parts::text(
        ui.painter(),
        pos2(r.min.x + 8.0, r.center().y),
        Align2::LEFT_CENTER,
        "Playlists",
        W::Bold,
        12.0,
        t.subtle,
    );
    parts::text(
        ui.painter(),
        pos2(r.max.x - 8.0, r.center().y),
        Align2::RIGHT_CENTER,
        "P",
        W::MonoMedium,
        11.5,
        t.muted,
    );
    ScrollArea::vertical().id_salt("playlists").auto_shrink([false, false]).show_rows(
        ui,
        34.0,
        lists.len(),
        |ui, range| {
            for l in &lists[range] {
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                let on = app.page == Page::List(l.uri.clone());
                let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
                let p = ui.painter().clone();
                let fill = if on { t.overlay } else { t.hl_low.gamma_multiply(hover) };
                p.rect_filled(rect, CornerRadius::same(8), fill);
                parts::focus_ring(&p, t, rect, 8, &resp);
                let c = Rect::from_min_size(rect.min + vec2(7.0, 6.0), vec2(22.0, 22.0));
                cover(ui, t, app, &l.art.small, c);
                let playing = app.now.context == l.uri;
                let tc = if playing {
                    t.readable(t.iris, t.surface)
                } else if on {
                    t.text
                } else {
                    t.subtle.lerp_to_gamma(t.text, hover)
                };
                let name = parts::fit(&p, &l.name, W::Medium, 12.5, rect.width() - 46.0);
                parts::text(&p, pos2(c.max.x + 9.0, rect.center().y), Align2::LEFT_CENTER, &name, W::Medium, 12.5, tc);
                let resp = if name == l.name { resp } else { resp.on_hover_text(&l.name) };
                if resp.clicked() {
                    app.open(Page::List(l.uri.clone()));
                }
            }
        },
    );
}

fn nav(ui: &mut Ui, t: &Theme, ic: Icon, label: &str, on: bool, narrow: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let sel = motion::toggle(ui.ctx(), resp.id.with("on"), on);
    let p = ui.painter();
    let fill = t.hl_low.gamma_multiply(hover).lerp_to_gamma(t.overlay, sel);
    p.rect_filled(rect, CornerRadius::same(8), fill);
    parts::focus_ring(p, t, rect, 8, &resp);
    let c = if on { t.text } else { t.subtle.lerp_to_gamma(t.text, hover) };
    let x = if narrow { rect.center().x } else { rect.min.x + 18.0 };
    parts::icon(p, pos2(x, rect.center().y), ic, 15.0, if on { t.iris } else { c });
    if !narrow {
        parts::text(p, pos2(rect.min.x + 36.0, rect.center().y), Align2::LEFT_CENTER, label, W::SemiBold, 13.0, c);
    }
    resp
}

/// A cover with Spotify's 4 px corners. Nothing goes on top of it, and it is never cropped.
fn cover(ui: &Ui, t: &Theme, app: &mut App, url: &str, rect: Rect) {
    if let Some(tex) = app.covers.get(url) {
        Image::new((tex, rect.size())).corner_radius(CornerRadius::same(4)).paint_at(ui, rect);
    } else {
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(4), t.hl_med);
        parts::icon(p, rect.center(), Icon::Note, (rect.width() * 0.4).min(48.0), t.muted);
    }
}

/// A scrolling list of rows with one height. It keeps the selected row in view after a key press.
fn scroll_rows(
    ui: &mut Ui,
    app: &mut App,
    salt: &str,
    row_h: f32,
    rows: usize,
    mut row: impl FnMut(&mut Ui, &mut App, usize),
) -> usize {
    ui.spacing_mut().item_spacing.y = ROW_GAP;
    let mut area = ScrollArea::vertical().id_salt(salt).auto_shrink([false, false]);
    if std::mem::take(&mut app.reveal)
        && let Some(i) = app.pick
    {
        let (top, view) = app.scroll;
        let y = i as f32 * (row_h + ROW_GAP);
        if y < top {
            area = area.vertical_scroll_offset(y);
        } else if y + row_h > top + view {
            area = area.vertical_scroll_offset(y + row_h - view);
        }
    }
    let mut last = 0;
    let out = area.show_rows(ui, row_h, rows, |ui, range| {
        last = range.end;
        for i in range {
            row(ui, app, i);
        }
    });
    app.scroll = (out.state.clamped_offset().y, out.inner_rect.height());
    last
}

/// One song: click selects, double click plays. `compact` is for the queue next to the cover.
fn track_row(ui: &mut Ui, t: &Theme, app: &mut App, i: usize, x: &Track, compact: bool) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width() - 4.0, ROW_H), Sense::click());
    let on = app.pick == Some(i);
    let over = ui.rect_contains_pointer(rect);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), over);
    let p = ui.painter().clone();
    let lift = if compact { t.hl_low } else { t.surface };
    p.rect_filled(rect, CornerRadius::same(8), if on { t.overlay } else { lift.gamma_multiply(hover) });
    parts::focus_ring(&p, t, rect, 8, &resp);
    let playing = !compact && !x.uri.is_empty() && app.now.track.as_ref().is_some_and(|n| n.uri == x.uri);
    let cy = rect.center().y;
    let mut left = rect.min.x + 8.0;
    if !compact {
        let num = pos2(left + 12.0, cy);
        let scored = matches!(&app.page, Page::List(k) if number(k).is_some());
        if scored {
            // The mix puts the score here.
        } else if playing {
            parts::icon(&p, num, Icon::Volume, 14.0, t.iris);
        } else {
            parts::text(&p, num, Align2::CENTER_CENTER, &(i + 1).to_string(), W::MonoMedium, 11.0, t.muted);
        }
        left += 32.0;
    }
    let c = Rect::from_center_size(pos2(left + 18.0, cy), vec2(36.0, 36.0));
    cover(ui, t, app, &x.art.small, c);
    left = c.max.x + 12.0;

    let saved = app.saved.contains(&x.uri);
    let live = (over || on) && !x.uri.is_empty();
    let mut right = rect.max.x - 12.0;
    if x.ms > 0 {
        parts::text(&p, pos2(right, cy), Align2::RIGHT_CENTER, &time(x.ms), W::MonoMedium, 11.5, t.muted);
        right -= 48.0;
    }
    let action = |ui: &mut Ui, right: f32, ic: Icon, tip: &str, color| {
        let r = Rect::from_center_size(pos2(right - 15.0, cy), vec2(30.0, 30.0));
        at(ui, r, (i, tip), Layout::left_to_right(Align::Center), |ui| parts::icon_button(ui, t, ic, color))
            .on_hover_text(tip)
            .clicked()
    };
    if live || saved && !compact {
        let (ic, tip) = if saved { (Icon::Saved, "Remove from liked songs  L") } else { (Icon::Save, "Save  L") };
        if action(ui, right, ic, tip, saved.then_some(t.foam)) {
            app.toggle_saved(&x.uri);
        }
    }
    if live && !compact && action(ui, right - 32.0, Icon::AddQueue, "Add to the queue  Q", None) {
        app.enqueue(x.clone());
    }
    right -= match (compact, live) {
        (false, _) => 64.0,
        (true, true) => 32.0,
        (true, false) => 0.0,
    };

    let room = right - left - 12.0;
    let wide = room > 460.0;
    let name_w = if wide { room * 0.58 } else { room };
    let name = parts::fit(&p, &x.name, W::SemiBold, 13.0, name_w);
    let by = parts::fit(&p, &x.artists, W::Medium, 12.0, name_w);
    let nc = if playing { t.readable(t.iris, t.overlay) } else { t.text };
    if by.is_empty() {
        parts::text(&p, pos2(left, cy), Align2::LEFT_CENTER, &name, W::SemiBold, 13.0, t.muted);
    } else {
        parts::text(&p, pos2(left, cy - 9.0), Align2::LEFT_CENTER, &name, W::SemiBold, 13.0, nc);
        parts::text(&p, pos2(left, cy + 9.0), Align2::LEFT_CENTER, &by, W::Medium, 12.0, t.muted);
    }
    let mut cut = name != x.name || by != x.artists;
    if wide {
        let new = !compact && app.page == Page::List(fresh::KEY.into());
        let full = if new { app.fresh.why(&x.uri) } else { &x.album };
        let album = parts::fit(&p, full, W::Medium, 12.0, room * 0.42 - 16.0);
        cut |= album != full;
        let ax = left + name_w + 16.0;
        parts::text(&p, pos2(ax, cy), Align2::LEFT_CENTER, &album, W::Medium, 12.0, t.subtle);
    }
    let resp = if cut { resp.on_hover_text(format!("{}\n{}\n{}", x.name, x.artists, x.album)) } else { resp };
    menu::song(&resp, t, app, x);
    if resp.double_clicked() {
        app.activate(i);
    } else if resp.clicked() {
        app.pick = Some(i);
    }
}

/// A line of text in the middle of an empty page, with a quieter one under it.
fn hint(ui: &mut Ui, t: &Theme, line: &str, more: &str) {
    ui.add_space(40.0);
    for (s, w, size, c) in [(line, W::SemiBold, 14.0, t.subtle), (more, W::Medium, 12.5, t.muted)] {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
        let s = parts::fit(ui.painter(), s, w, size, r.width());
        parts::text(ui.painter(), r.center(), Align2::CENTER_CENTER, &s, w, size, c);
    }
    ui.add_space(12.0);
}

/// What a page shows before the sign-in, with the way to it.
fn connect_hint(ui: &mut Ui, t: &Theme, app: &mut App, what: &str) {
    hint(ui, t, what, "The Spotify client on this computer also works");
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let b = Rect::from_center_size(r.center(), vec2(130.0, 30.0));
    let go = at(ui, b, "connect", Layout::left_to_right(Align::Center), |ui| {
        parts::button(ui, t, "Connect", parts::Btn::Primary, None, None)
    });
    if go.clicked() {
        app.open(Page::Connect);
    }
}

/// Runs `f` in a child Ui at `rect`. Unlike `scope_builder`, it leaves the parent's cursor where it was.
pub fn at<R>(
    ui: &mut Ui,
    rect: Rect,
    salt: impl std::hash::Hash + std::fmt::Debug,
    layout: Layout,
    f: impl FnOnce(&mut Ui) -> R,
) -> R {
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(layout).id_salt(salt));
    f(&mut child)
}

/// Page name in Bold 22 with a muted line under it.
pub fn title(ui: &mut Ui, t: &Theme, name: &str, sub: &str) {
    let p = ui.painter().clone();
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width().min(520.0), 48.0), Sense::hover());
    parts::text(&p, r.min, Align2::LEFT_TOP, name, W::Bold, 22.0, t.text);
    parts::text(&p, pos2(r.min.x, r.min.y + 31.0), Align2::LEFT_TOP, sub, W::Medium, 12.5, t.muted);
}

/// A one-line text field on a tone fill. Focus makes the fill brighter, no outline.
#[allow(clippy::too_many_arguments)]
pub fn field(
    ui: &mut Ui,
    t: &Theme,
    rect: Rect,
    id: Id,
    text: &mut String,
    hint: &str,
    ic: Option<Icon>,
    bg: Color32,
    secret: bool,
) -> Response {
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    let k = motion::toggle(ui.ctx(), id.with("focus"), focused);
    let p = ui.painter().clone();
    let fill = bg.lerp_to_gamma(t.overlay, 0.55 + 0.45 * k);
    p.rect_filled(rect, CornerRadius::same(9), fill);
    let left = if let Some(ic) = ic {
        let c = t.muted.lerp_to_gamma(t.iris, k);
        parts::icon(&p, pos2(rect.min.x + 18.0, rect.center().y), ic, 14.0, c);
        34.0
    } else {
        12.0
    };
    let inner =
        Rect::from_min_max(pos2(rect.min.x + left, rect.min.y + 1.0), pos2(rect.max.x - 12.0, rect.max.y - 1.0));
    let size = if rect.height() > 40.0 { 14.5 } else { 13.0 };
    let edit = TextEdit::singleline(text)
        .id(id)
        .password(secret)
        .frame(eframe::egui::Frame::NONE)
        .margin(Margin::ZERO)
        .hint_text(eframe::egui::RichText::new(hint).font(font(W::Medium, size)).color(t.muted))
        .font(font(W::Medium, size))
        .text_color(t.text)
        .align(Align2::LEFT_CENTER)
        .desired_width(inner.width());
    ui.put(inner, edit)
}

/// Segmented choice. Returns the picked index on click.
pub fn segmented(ui: &mut Ui, t: &Theme, labels: &[&str], on: usize, bg: Color32) -> Option<usize> {
    let p = ui.painter().clone();
    let widths: Vec<f32> = labels.iter().map(|l| parts::text_size(&p, l, W::SemiBold, 12.0).x + 24.0).collect();
    let (rect, _) = ui.allocate_exact_size(vec2(widths.iter().sum::<f32>() + 6.0, 32.0), Sense::hover());
    p.rect_filled(rect, CornerRadius::same(9), bg);
    let mut x = rect.min.x + 3.0;
    let mut picked = None;
    for (i, (label, w)) in labels.iter().zip(&widths).enumerate() {
        let r = Rect::from_min_size(pos2(x, rect.min.y + 3.0), vec2(*w, rect.height() - 6.0));
        let resp = ui
            .interact(r, ui.scope_id().with(("seg", label)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let sel = motion::toggle(ui.ctx(), resp.id.with("on"), i == on);
        let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
        if sel > 0.0 || hover > 0.0 {
            let fill = t.hl_low.gamma_multiply(hover * (1.0 - sel)).lerp_to_gamma(t.overlay, sel);
            p.rect_filled(r, CornerRadius::same(7), fill);
        }
        let c = t.subtle.lerp_to_gamma(t.text, sel.max(hover));
        parts::text(&p, r.center(), Align2::CENTER_CENTER, label, W::SemiBold, 12.0, c);
        if resp.clicked() {
            picked = Some(i);
        }
        x += w;
    }
    picked
}

/// A small heading over a group of rows.
pub fn heading(ui: &mut Ui, t: &Theme, s: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    parts::text(ui.painter(), r.left_bottom() - vec2(0.0, 4.0), Align2::LEFT_BOTTOM, s, W::Bold, 13.0, t.subtle);
}
