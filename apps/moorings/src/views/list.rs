use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Id, Image, Painter, Rect, ScrollArea, Sense, TextureHandle, Ui,
    UiBuilder, pos2,
    text::{LayoutJob, TextFormat, TextWrapping},
    vec2,
};

use super::field;
use crate::app::{App, SEARCH_ID};
use crate::format;
use crate::model::{Health, Kind, Server};
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, font};

const ROW_H: f32 = 58.0;
const HEAD_H: f32 = 34.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    toolbar(ui, t, app);
    ui.add_space(10.0);
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(rect, CornerRadius::same(10), t.surface);
    let body = rect.shrink2(vec2(0.0, 6.0));
    if app.snap.is_none() {
        parts::text(&p, body.center(), Align2::CENTER_CENTER, "Looking for servers", W::Medium, 13.0, t.muted);
        return;
    }
    let rows: Vec<Server> = app.visible().into_iter().cloned().collect();
    let grouped = rows.iter().any(|s| rows.iter().filter(|x| same_repo(x, s)).count() > 1);
    if rows.is_empty() {
        empty(&p, t, body, app);
        return;
    }
    let selected = app.selected.clone();
    let mut scroll_to = std::mem::take(&mut app.scroll_to_selected);
    let now = format::now();
    let (mut pick, mut open) = (None, false);

    ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical().id_salt("servers").auto_shrink([false, false]).show(ui, |ui| {
            let mut group = String::new();
            for s in &rows {
                let many = rows.iter().filter(|x| same_repo(x, s)).count() > 1;
                let g = heading(s, many, grouped);
                if g != group {
                    if !group.is_empty() {
                        ui.add_space(6.0);
                    }
                    section_head(ui, t, &g);
                    group = g;
                }
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                let on = selected.as_deref() == Some(s.key.as_str());
                if on && scroll_to {
                    resp.scroll_to_me(None);
                    scroll_to = false;
                }
                if ui.is_rect_visible(r) {
                    let icon = app.icon(ui.ctx(), s);
                    let look = Look { on, hover: resp.hovered(), many };
                    paint_row(ui, t, r, s, look, now, icon);
                }
                if resp.clicked() {
                    pick = Some(s.key.clone());
                }
                open |= resp.double_clicked();
            }
            ui.add_space(6.0);
        });
    });
    if let Some(k) = pick {
        app.selected = Some(k);
    }
    if open {
        app.open_selected(ui.ctx());
    }
}

fn same_repo(a: &Server, b: &Server) -> bool {
    a.kind != Kind::Other && b.kind != Kind::Other && a.repo == b.repo
}

/// Servers of one repository share a heading. The other projects follow in one list.
fn heading(s: &Server, many: bool, grouped: bool) -> String {
    match s.kind {
        Kind::Other => "Other listening ports".into(),
        _ if many => s.repo.clone(),
        _ if grouped => "Other projects".into(),
        _ => String::new(),
    }
}

struct Look {
    on: bool,
    hover: bool,
    /// Its repository has more servers, so a heading names the repository.
    many: bool,
}

fn empty(p: &Painter, t: &Theme, body: Rect, app: &App) {
    let (head, sub) = if !app.filter.trim().is_empty() {
        (format!("Nothing matches \u{201c}{}\u{201d}", app.filter.trim()), "Press Esc to clear the filter")
    } else {
        ("No dev servers run".into(), "Start one and it shows here within two seconds")
    };
    let c = body.center();
    parts::icon(p, c - vec2(0.0, 34.0), Icon::Server, 28.0, t.muted);
    parts::text(p, c, Align2::CENTER_CENTER, &head, W::SemiBold, 14.0, t.subtle);
    parts::text(p, c + vec2(0.0, 22.0), Align2::CENTER_CENTER, sub, W::Medium, 12.0, t.muted);
}

fn toolbar(ui: &mut Ui, t: &Theme, app: &mut App) {
    let w = ui.available_width();
    let (search, _) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
    let id = Id::unique(SEARCH_ID);
    let resp = field(ui, t, search, id, &mut app.filter, "Filter by project, port, title or branch", Icon::Search);
    if app.focus_search {
        resp.request_focus();
        app.focus_search = false;
    }
    let p = ui.painter().clone();
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    let slot = Rect::from_center_size(pos2(search.max.x - 19.0, search.center().y), vec2(22.0, 22.0));
    if !app.filter.is_empty() {
        let clear = ui.interact(slot, id.with("clear"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if clear.hovered() {
            p.rect_filled(slot, CornerRadius::same(5), t.overlay);
        }
        parts::icon(&p, slot.center(), Icon::X, 11.0, if clear.hovered() { t.text } else { t.subtle });
        if clear.clicked() {
            app.filter.clear();
        }
    } else if !focused {
        let ks = parts::kbd_size(&p, "/");
        parts::kbd(&p, t, pos2(slot.center().x - ks.x / 2.0, slot.center().y), "/");
    }
}

fn section_head(ui: &mut Ui, t: &Theme, title: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEAD_H), Sense::hover());
    let p = ui.painter();
    let y = r.center().y + 2.0;
    parts::text(p, pos2(r.min.x + 18.0, y), Align2::LEFT_CENTER, title, W::SemiBold, 12.0, t.subtle);
}

/// The color and word for a server's state.
pub fn state(t: &Theme, s: &Server) -> (Color32, String) {
    let Some(p) = s.probe() else {
        return (t.muted, if s.kind == Kind::Other { String::new() } else { "Checking".into() });
    };
    match p.health {
        Health::Up => (t.foam, p.status.to_string()),
        Health::Tls => (t.foam, "HTTPS".into()),
        Health::Error if p.status >= 500 => (t.love, p.status.to_string()),
        Health::Error => (t.gold, p.status.to_string()),
        Health::NotHttp => (t.iris, "Not HTTP".into()),
        Health::Silent => (t.love, "No answer".into()),
    }
}

/// The favicon, or a tile with the first letter.
pub fn tile(ui: &Ui, t: &Theme, rect: Rect, s: &Server, icon: Option<TextureHandle>) {
    let p = ui.painter();
    match icon {
        Some(tex) => {
            p.rect_filled(rect, CornerRadius::same((rect.width() * 0.28) as u8), t.overlay);
            let size = tex.size_vec2();
            let k = rect.width() * 0.625 / size.x.max(size.y);
            Image::from_texture(&tex).paint_at(ui, Rect::from_center_size(rect.center(), size * k));
        }
        None => parts::app_tile(p, t, rect, &s.repo, s.kind == Kind::Other),
    }
}

fn second_line(s: &Server) -> String {
    if let Some(title) = s.probe().map(|p| p.title.as_str()).filter(|x| !x.is_empty()) {
        return title.to_string();
    }
    if s.probe().is_some_and(|p| p.incomplete) {
        return "The page is slow to answer".into();
    }
    if let Some(to) = s.probe().map(|p| p.redirect.as_str()).filter(|r| r.contains("://")) {
        let to = to.split_once("://").map_or(to, |(_, r)| r);
        return format!("Redirects to {}", to.split('/').next().unwrap_or(to));
    }
    match s.kind {
        Kind::Other if s.user.is_empty() => "System".into(),
        Kind::Other => format!("Runs as {}", s.user),
        _ if !s.sub.is_empty() && s.sub != s.name() => format!("{}, no page title", s.sub),
        _ => "No page title".into(),
    }
}

fn paint_row(ui: &Ui, t: &Theme, r: Rect, s: &Server, look: Look, now: i64, icon: Option<TextureHandle>) {
    let p = ui.painter();
    let fill = r.shrink2(vec2(6.0, 1.0));
    if look.on {
        p.rect_filled(fill, CornerRadius::same(7), Theme::tint(t.iris, 0.14));
        let bar = Rect::from_min_size(pos2(fill.min.x, r.center().y - 10.0), vec2(3.0, 20.0));
        p.rect_filled(bar, CornerRadius::same(2), t.iris);
    } else if look.hover {
        p.rect_filled(fill, CornerRadius::same(7), t.overlay);
    }
    let rect = Rect::from_center_size(pos2(r.min.x + 32.0, r.center().y), vec2(32.0, 32.0));
    tile(ui, t, rect, s, icon);
    let (c, word) = state(t, s);
    if !word.is_empty() {
        let at = rect.right_bottom() - vec2(3.0, 3.0);
        p.circle_filled(at, 6.5, t.surface);
        p.circle_filled(at, 4.0, c);
    }

    let mid = r.center().y;
    let rx = r.max.x - 20.0;
    // The right end draws first, so the text gets the room that is left.
    let port =
        s.main_port().map(|p| if p.label().starts_with("localhost:") { format!(":{}", p.port) } else { p.label() });
    let more = s.ports.iter().skip(1).filter(|p| !p.ephemeral()).count();
    let port = port.unwrap_or_default();
    let pr = parts::text(p, pos2(rx, mid - 9.0), Align2::RIGHT_CENTER, &port, W::MonoMedium, 13.5, t.text);
    let mut left1 = pr.min.x;
    if more > 0 {
        let at = pos2(pr.min.x - 8.0, mid - 8.5);
        left1 = parts::text(p, at, Align2::RIGHT_CENTER, &format!("+{more}"), W::MonoMedium, 11.0, t.muted).min.x;
    }
    let mut info: Vec<String> = Vec::new();
    if s.kind != Kind::Other && !s.framework.is_empty() {
        info.push(s.framework.clone());
    }
    if s.started > 0 {
        info.push(format::short_age(s.started, now));
    }
    let info_at = pos2(rx, mid + 10.0);
    let info = info.join(" \u{00b7} ");
    let ir = parts::text(p, info_at, Align2::RIGHT_CENTER, &info, W::Medium, 11.0, t.muted);

    let x = rect.max.x + 14.0;
    let line = |s: &str, w: W, size: f32, c, room: f32| {
        let mut job = LayoutJob::single_section(
            s.to_string(),
            TextFormat { font_id: font(w, size), color: c, ..Default::default() },
        );
        job.wrap = TextWrapping::truncate_at_width(room.max(30.0));
        p.layout_job(job)
    };
    // Under a heading the folder or the worktree names the row, else the repository.
    let folder = if s.name() == s.repo { "" } else { s.name() };
    let (head, extra) = match (look.many, &s.worktree) {
        (false, _) => (s.repo.as_str(), folder),
        (true, _) if !folder.is_empty() => (folder, ""),
        (true, None) => ("Main checkout", ""),
        (true, Some(_)) => ("", ""),
    };
    let mut x2 = x;
    let parts_of = [
        (head, W::SemiBold, 13.0, if look.on { t.iris } else { t.text }),
        (extra, W::Medium, 12.0, if look.on { t.iris } else { t.subtle }),
    ];
    for (text, w, size, c) in parts_of.into_iter().filter(|p| !p.0.is_empty()) {
        let g = line(text, w, size, c, left1 - x2 - 14.0);
        let gw = g.size().x;
        p.galley(pos2(x2, mid - 9.0 - g.size().y / 2.0), g, c);
        x2 += gw + 10.0;
    }
    if let Some(w) = &s.worktree
        && left1 - x2 > 70.0
    {
        parts::icon(p, pos2(x2 + 5.0, mid - 9.0), Icon::Branch, 11.5, t.gold);
        let c = t.readable(t.gold, t.surface);
        let (face, size) = if head.is_empty() { (W::SemiBold, 13.0) } else { (W::Medium, 12.0) };
        let short = elide_middle(p, w, face, size, left1 - x2 - 30.0);
        let g = line(&short, face, size, c, left1 - x2 - 29.0);
        p.galley(pos2(x2 + 15.0, mid - 9.0 - g.size().y / 2.0), g, c);
    }
    let g = line(&second_line(s), W::Medium, 11.5, t.muted, ir.min.x - x - 14.0);
    p.galley(pos2(x, mid + 10.0 - g.size().y / 2.0), g, t.muted);
}

/// Cuts the middle out. Worktree names often differ only at the end.
fn elide_middle(p: &Painter, s: &str, w: W, size: f32, room: f32) -> String {
    if parts::text_size(p, s, w, size).x <= room {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    for keep in (4..chars.len()).rev() {
        let tail = keep * 2 / 5;
        let head: String = chars[..keep - tail].iter().collect();
        let end: String = chars[chars.len() - tail..].iter().collect();
        let out = format!("{head}\u{2026}{end}");
        if parts::text_size(p, &out, w, size).x <= room {
            return out;
        }
    }
    s.to_string()
}
