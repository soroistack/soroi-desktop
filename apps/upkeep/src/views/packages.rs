use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, Id, Layout, Rect, ScrollArea, Sense, Stroke,
    Ui, UiBuilder, pos2,
    text::{LayoutJob, TextWrapping},
    vec2,
};

use super::{card, change_color, level_color, repo_color, side, table_and_side, tag_color, version_job};
use crate::app::{App, Page, Run, SEARCH_ID};
use crate::check::{Level, Pkg};
use crate::date;
use crate::format;
use crate::list::{SortKey, Tab};
use crate::pm;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font, layout as rows};

pub const ROW_H: f32 = 30.0;
const HEAD_H: f32 = 38.0;
const GAP: f32 = 16.0;
const PAD: f32 = 16.0;


struct Col {
    key: Option<SortKey>,
    title: &'static str,
    width: f32,
    right: bool,
}

/// Version and notes widths are 0 here: they share what is left, see `layout`.
const COLS: [Col; 7] = [
    Col { key: Some(SortKey::Risk), title: "", width: 10.0, right: false },
    Col { key: Some(SortKey::Name), title: "Package", width: 180.0, right: false },
    Col { key: Some(SortKey::Repo), title: "Repo", width: 64.0, right: false },
    Col { key: None, title: "Version", width: 0.0, right: false },
    Col { key: Some(SortKey::Change), title: "Change", width: 58.0, right: false },
    Col { key: Some(SortKey::Size), title: "Download", width: 66.0, right: true },
    Col { key: Some(SortKey::Risk), title: "Notes", width: 0.0, right: false },
];

/// Left x and width of each column. Version gets up to 250 px, notes the rest.
/// A narrow table leaves out download, repo and change, in that order. They get no width.
fn layout(rect: Rect) -> ([f32; 7], [f32; 7]) {
    let mut ws = COLS.map(|c| c.width);
    ws[2] = super::repo_width();
    let room = |ws: &[f32; 7]| {
        let gaps = ws.iter().filter(|w| **w > 0.0).count() + 1;
        rect.width() - ws.iter().sum::<f32>() - GAP * gaps as f32 - PAD * 2.0
    };
    for i in [5, 2, 4] {
        if room(&ws) < 250.0 {
            ws[i] = 0.0;
        }
    }
    if room(&ws) < 250.0 {
        ws[1] = 130.0;
    }
    let rest = room(&ws).max(0.0);
    let version = (rest - 140.0).clamp(150.0, 250.0);
    ws[3] = version;
    ws[6] = (rest - version).max(40.0);
    let mut xs = [0.0; 7];
    let mut x = rect.left() + PAD;
    for i in 0..7 {
        xs[i] = x;
        if ws[i] > 0.0 {
            x += ws[i] + GAP;
        }
    }
    (xs, ws)
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    topbar(ui, t, app);
    ui.add_space(16.0);
    cards(ui, t, app);
    ui.add_space(8.0);
    toolbar(ui, t, app);
    ui.add_space(6.0);
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    let (table_r, side_r) = table_and_side(rect, app.table.selected.is_some());
    if let Some(r) = table_r {
        table(ui, t, app, r);
    }
    if let Some(r) = side_r {
        side::show(ui, t, app, r);
    }
}

pub fn topbar(ui: &mut Ui, t: &Theme, app: &mut App) {
    let mut sub = vec![pm::os().name.clone()];
    if let Some(when) = app.report.as_ref().and_then(|r| r.last_upgrade) {
        sub.push(format!("last full upgrade {}", date::ago(when, date::now())));
    }
    let sub = sub.join(" · ");
    let one_row = ui.available_width() >= 900.0;
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 40.0), Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (mark, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
        parts::brand(ui.painter(), t, mark);
        ui.add_space(12.0);
        rows::title(ui, t, &app.host, &sub, if one_row { 440.0 } else { 90.0 });
        if one_row {
            ui.add_space(24.0);
            pages(ui, t, app);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let theme = parts::icon_button(ui, t, Icon::Gear, app.theme_menu).on_hover_text("Settings");
            app.theme_button = theme.rect;
            if theme.clicked() {
                app.theme_menu = !app.theme_menu;
            }
            let busy = app.busy();
            let refresh = parts::icon_button(ui, t, Icon::Refresh, busy).on_hover_text("Check again (F5)");
            if refresh.clicked() {
                app.check(ui.ctx());
            }
            if one_row {
                status(ui, t, app);
            }
        });
    });
    if !one_row {
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 32.0), Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            pages(ui, t, app);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| status(ui, t, app));
        });
    }
}

fn pages(ui: &mut Ui, t: &Theme, app: &mut App) {
    let labels: Vec<String> = Page::ALL
        .iter()
        .map(|p| match (p, &app.report) {
            (Page::Updates, Some(r)) if !r.pkgs.is_empty() => format!("{}  {}", p.label(), r.pkgs.len()),
            _ => p.label().to_string(),
        })
        .collect();
    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    let on = Page::ALL.iter().position(|p| *p == app.page).unwrap_or(0);
    if let Some(i) = parts::segmented(ui, t, "pages", &refs, on) {
        app.set_page(Page::ALL[i]);
    }
    ui.add_space(10.0);
    let p = ui.painter().clone();
    let (r, _) = ui.allocate_exact_size(parts::kbd_size(&p, "Tab"), Sense::hover());
    parts::kbd(&p, t, r.left_center(), "Tab");
}

fn status(ui: &mut Ui, t: &Theme, app: &App) {
    let (dot, label) = match &app.run {
        // A search does not need the check.
        Run::Checking { .. } if app.page == Page::Packages => return,
        Run::Checking { step, since, .. } => {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
            (None, format!("{step} · {} s", since.elapsed().as_secs()))
        }
        Run::Terminal { terminal, job, .. } => (Some(t.gold), format!("{} in {terminal}", job.doing())),
        Run::Background { job, since, .. } => {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
            (None, format!("{} · {} s", job.doing(), since.elapsed().as_secs()))
        }
        Run::Idle => match (&app.report, &app.error) {
            (_, Some(_)) => (Some(t.love), "Check failed".to_string()),
            (Some(r), None) => (Some(t.foam), format!("Checked at {}", date::clock(r.checked))),
            _ => (Some(t.muted), String::new()),
        },
    };
    let p = ui.painter().clone();
    let g = rows::cut(&p, &label, W::Medium, 12.0, t.muted, ui.available_width() - 32.0);
    let (rect, _) = ui.allocate_exact_size(vec2(g.size().x + 20.0, 20.0), Sense::hover());
    let r = Align2::RIGHT_CENTER.anchor_size(rect.right_center(), g.size());
    p.galley(r.min, g, t.muted);
    match dot {
        Some(c) => {
            p.circle_filled(pos2(r.min.x - 11.5, r.center().y), 3.5, c);
        }
        None => spinner(&p, ui.input(|i| i.time), pos2(r.min.x - 12.0, r.center().y), 6.0, t.iris),
    }
}

/// A turning arc. Drawn by hand so it matches the 1.5 px icon strokes.
pub fn spinner(p: &egui::Painter, time: f64, c: egui::Pos2, radius: f32, color: Color32) {
    let start = (time * 5.0) as f32;
    let pts: Vec<_> = (0..=16).map(|i| {
        let a = start + i as f32 / 16.0 * 4.2;
        c + vec2(a.cos(), a.sin()) * radius
    }).collect();
    p.add(egui::Shape::line(pts, Stroke::new(1.6, color)));
}

/// The verdict takes two parts of the row, packages, download and last upgrade one part each.
/// In a narrow window the verdict gets its own row. When that window is low too, only the verdict stays.
fn cards(ui: &mut Ui, t: &Theme, app: &mut App) {
    let w = ui.available_width();
    let gap = 12.0;
    let narrow = w < 900.0;
    let low = narrow && ui.available_height() < 560.0;
    let rects = if narrow {
        let (h, unit) = (card::NARROW_HEIGHT, (w - 2.0 * gap) / 3.0);
        let (row, _) = ui.allocate_exact_size(vec2(w, if low { h } else { 2.0 * h + gap }), Sense::hover());
        let stat = |i: f32| Rect::from_min_size(row.min + vec2(i * (unit + gap), h + gap), vec2(unit, h));
        [Rect::from_min_size(row.min, vec2(w, h)), stat(0.0), stat(1.0), stat(2.0)]
    } else {
        let unit = (w - 3.0 * gap) / 5.0;
        let (row, _) = ui.allocate_exact_size(vec2(w, card::HEIGHT), Sense::hover());
        [
            Rect::from_min_size(row.min, vec2(2.0 * unit, row.height())),
            Rect::from_min_size(row.min + vec2(2.0 * unit + gap, 0.0), vec2(unit, row.height())),
            Rect::from_min_size(row.min + vec2(3.0 * unit + 2.0 * gap, 0.0), vec2(unit, row.height())),
            Rect::from_min_size(row.min + vec2(4.0 * unit + 3.0 * gap, 0.0), vec2(unit, row.height())),
        ]
    };
    verdict(ui, t, app, rects[0]);
    if low {
        return;
    }
    let Some(r) = &app.report else {
        for rect in &rects[1..] {
            ui.painter().rect_filled(*rect, CornerRadius::same(card::RADIUS), t.surface);
        }
        return;
    };
    let p = ui.painter();
    let aur = r.count(Pkg::is_aur);
    let new = r.count(|p| p.old.is_none());
    let repo = r.pkgs.len() - aur;
    let attention = r.count(|p| p.level == Level::Attention);
    card::stat(
        p,
        t,
        rects[1],
        &card::Stat {
            head: "Packages",
            corner: if attention > 0 { format!("{attention} flagged") } else { String::new() },
            value: r.pkgs.len().to_string(),
            value_color: t.text,
            sub: match (pm::aur(), narrow) {
                (false, _) => format!("{} updates · {new} new", r.pkgs.len() - new),
                (true, true) => format!("{repo} repo · {aur} AUR"),
                (true, false) => format!("{repo} repo · {aur} AUR · {new} new"),
            },
            level: 0.0,
            level_color: t.foam,
        },
    );
    let need = r.download() + r.size_delta().max(0) as u64;
    let (free_frac, corner) = match r.disk {
        // A sliver of fill reads as a glitch, so small downloads leave the card empty.
        Some(d) if d.free > 0 => {
            let f = need as f32 / d.free as f32;
            (if f < 0.1 { 0.0 } else { f }, format!("{} free", format::size(d.free)))
        }
        _ => (0.0, String::new()),
    };
    card::stat(
        p,
        t,
        rects[2],
        &card::Stat {
            head: "Download",
            corner,
            value: if r.download() == 0 { "none".into() } else { format::size(r.download()) },
            value_color: if free_frac > 0.6 { t.load(free_frac) } else { t.text },
            sub: format!("{} on disk", format::delta(r.size_delta())),
            level: free_frac,
            level_color: t.load(free_frac),
        },
    );
    let (value, sub, days) = match r.last_upgrade {
        Some(when) => {
            let days = ((r.checked - when) / 86_400).max(0);
            let v = match days {
                0 => "today".to_string(),
                1 => "1 day".to_string(),
                d => format!("{d} days"),
            };
            (v, date::day(when), days)
        }
        None if pm::brew() => ("unknown".into(), "Homebrew keeps no upgrade history".into(), 0),
        None if pm::apt() => ("unknown".into(), "No full upgrade in apt's history".into(), 0),
        None => ("unknown".into(), "No full upgrade in pacman.log".into(), 0),
    };
    let age_c = match days {
        0..14 => t.foam,
        14..45 => t.gold,
        _ => t.love,
    };
    card::stat(
        p,
        t,
        rects[3],
        &card::Stat {
            head: "Last upgrade",
            corner: String::new(),
            value,
            value_color: if r.last_upgrade.is_some() { age_c } else { t.muted },
            sub,
            level: 0.0,
            level_color: age_c,
        },
    );
    let hover = if pm::brew() {
        "Homebrew keeps no history of upgrades, so Upkeep cannot tell when the last one ran."
    } else if pm::apt() {
        "The last full system upgrade that changed packages, from /var/log/apt/history.log.\n\
         The longer the gap, the more changes come at once."
    } else {
        "The last full system upgrade that changed packages, from /var/log/pacman.log.\n\
         The longer the gap, the more changes come at once, and the more news posts can apply."
    };
    ui.interact(rects[3], Id::unique("last-card"), Sense::hover()).on_hover_text(hover);
}

struct Verdict {
    title: String,
    sub: String,
    color: Color32,
}

fn verdict_text(t: &Theme, app: &App) -> Verdict {
    let v = |title: &str, sub: String, color| Verdict { title: title.into(), sub, color };
    let Some(r) = &app.report else {
        return match (&app.run, &app.error) {
            (_, Some(e)) => v("Check failed", e.lines().next().unwrap_or_default().to_string(), t.love),
            (Run::Checking { step, .. }, _) => v("Checking", format!("{step}…"), t.muted),
            _ => v("Not checked", String::new(), t.muted),
        };
    };
    if r.pkgs.is_empty() {
        return v("Up to date", "Nothing to upgrade.".into(), t.foam);
    }
    let count = |l: Level| r.notes.iter().filter(|n| n.level == l).count();
    match r.verdict {
        Level::Attention => {
            let n = count(Level::Attention).max(1);
            v("Needs attention", format!("{} to read or decide before you upgrade", format::count(n, "thing", "things")), t.love)
        }
        Level::Caution => {
            let mut tags: Vec<&str> = r.notes.iter().filter(|n| n.level == Level::Caution).map(|n| n.tag.as_str()).collect();
            tags.dedup();
            let title = if tags.contains(&"reboot") { "Restart after" } else { "Check after" };
            v(title, format!("Safe to start. Then: {}", tags.join(" · ")), t.gold)
        }
        Level::Routine => v("Routine upgrade", format!("{} handles everything. No manual steps.", pm::title()), t.foam),
    }
}

fn verdict(ui: &mut Ui, t: &Theme, app: &mut App, r: Rect) {
    let v = verdict_text(t, app);
    let p = ui.painter().clone();
    p.rect_filled(r, CornerRadius::same(card::RADIUS), t.surface);
    p.rect_filled(r, CornerRadius::same(card::RADIUS), Theme::tint(v.color, 0.07));
    card::head(&p, t, r, "Upgrade", app.command());
    let value = parts::text(&p, pos2(r.min.x + card::PAD, r.min.y + 52.0), Align2::LEFT_CENTER, &v.title, W::Bold, 22.0, t.readable(v.color, t.surface));
    card::line(&p, pos2(r.min.x + card::PAD, value.max.y + 4.0), &v.sub, W::Medium, 12.0, t.subtle, r.width() - 2.0 * card::PAD);

    let area = Rect::from_min_max(pos2(value.max.x + 12.0, r.min.y + 36.0), pos2(r.max.x - card::PAD, r.min.y + 68.0));
    let ready = app.report.as_ref().is_some_and(|r| !r.pkgs.is_empty()) && !app.busy();
    let label = match &app.run {
        Run::Terminal { job, .. } | Run::Background { job, .. } if matches!(**job, crate::app::Job::Upgrade) => "Upgrading",
        _ => "Upgrade",
    };
    // A child UI, so the button does not move the layout cursor of the page.
    let mut child = ui.new_child(UiBuilder::new().max_rect(area).layout(Layout::right_to_left(Align::Center)));
    let kind = if ready { Btn::Primary } else { Btn::Secondary };
    let resp = parts::button(&mut child, t, label, kind, Some(Icon::Up), Some(&parts::key_hint("Ctrl U")));
    if resp.clicked() && ready {
        app.ask_upgrade();
    }
}

fn toolbar(ui: &mut Ui, t: &Theme, app: &mut App) {
    let mut search_rect = Rect::NOTHING;
    let narrow = ui.available_width() < 720.0;
    ui.allocate_ui_with_layout(vec2(ui.available_width(), if narrow { 32.0 } else { 48.0 }), Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let tabs = Tab::tabs();
        let labels: Vec<String> = tabs
            .iter()
            .map(|tab| match &app.report {
                Some(r) => format!("{}  {}", tab.label(), r.count(|p| tab.shows(p))),
                None => tab.label().to_string(),
            })
            .collect();
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        let on = tabs.iter().position(|x| *x == app.tab).unwrap_or(0);
        if let Some(i) = parts::segmented(ui, t, "tabs", &refs, on) {
            app.set_tab(tabs[i]);
        }
        if !narrow {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (r, _) = ui.allocate_exact_size(vec2(300.0, 32.0), Sense::hover());
                search_rect = r;
            });
        }
    });
    if narrow {
        search_rect = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover()).0;
    }
    search(ui, t, app, search_rect);
}

fn search(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    let hint = "Filter name, description, note";
    if super::search_field(ui, t, rect, Id::unique(SEARCH_ID), &mut app.filter, hint, &mut app.table.focus_search, false) {
        app.table.dirty = true;
    }
}

/// A heading and a line under it in the middle of an empty table. Returns the bottom of the text.
pub fn empty(ui: &mut Ui, t: &Theme, body: Rect, head: &str, sub: &str) -> f32 {
    let p = ui.painter();
    let w = body.width() - 32.0;
    let g = rows::cut(p, head, W::SemiBold, 14.0, t.text, w);
    p.galley(Align2::CENTER_CENTER.anchor_size(body.center() - vec2(0.0, 12.0), g.size()).min, g, t.text);
    rows::centered(p, body.center() + vec2(0.0, 12.0), sub, W::Medium, 12.0, t.muted, w)
}

fn table(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    if app.report.is_none() && app.error.is_none() && app.checking() && app.browse.installed.is_some() {
        return super::browse::installed_preview(ui, t, app, rect);
    }
    let p = ui.painter().clone();
    p.rect_filled(rect, CornerRadius::same(10), t.surface);
    let head = Rect::from_min_size(rect.min, vec2(rect.width(), HEAD_H));
    let (xs, ws) = layout(rect);
    let mut sort = None;

    for (i, c) in COLS.iter().enumerate() {
        if c.title.is_empty() || ws[i] == 0.0 {
            continue;
        }
        let cell = Rect::from_min_size(pos2(xs[i], head.min.y), vec2(ws[i], HEAD_H));
        let on = c.key == Some(app.settings.sort) && !(i == 6 && app.settings.sort == SortKey::Risk);
        let resp = c.key.map(|_| ui.interact(cell, Id::unique(("head", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand));
        let hovered = resp.as_ref().is_some_and(|r| r.hovered());
        let color = if on { t.iris } else if hovered { t.text } else { t.subtle };
        let wt = if on { W::SemiBold } else { W::Medium };
        let ts = parts::text_size(&p, c.title, wt, 12.0);
        let arrow = if on { 12.0 } else { 0.0 };
        let left = if c.right { cell.max.x - ts.x - arrow } else { cell.min.x };
        let r = parts::text(&p, pos2(left, cell.center().y), Align2::LEFT_CENTER, c.title, wt, 12.0, color);
        if on {
            sort_arrow(&p, pos2(r.max.x + 7.0, cell.center().y), app.settings.desc, t.iris);
        }
        if resp.is_some_and(|r| r.clicked()) {
            sort = c.key;
        }
    }
    // The dot column sorts by risk. Its header is the dot itself.
    let dot_cell = Rect::from_min_size(pos2(xs[0] - 4.0, head.min.y), vec2(COLS[0].width + 8.0, HEAD_H));
    let dot = ui.interact(dot_cell, Id::unique("head-risk"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Sort by risk");
    let dot_on = app.settings.sort == SortKey::Risk;
    p.circle_stroke(pos2(xs[0] + 4.0, head.center().y), 4.0, Stroke::new(1.5, if dot_on { t.iris } else { t.subtle }));
    if dot.clicked() {
        sort = Some(SortKey::Risk);
    }
    if let Some(k) = sort {
        app.sort_by(k);
    }
    p.hline(rect.x_range().shrink(8.0), head.max.y, Stroke::new(1.0, t.hl_low.lerp_to_gamma(t.hl_med, 0.5)));

    let body = Rect::from_min_max(pos2(rect.min.x, head.max.y + 4.0), pos2(rect.max.x, rect.max.y - 6.0));
    app.table.view_h = body.height();
    let Some(report) = &app.report else {
        match (&app.run, &app.error) {
            (_, Some(e)) => {
                let e = e.clone();
                let bottom = empty(ui, t, body, "The check failed", e.lines().next().unwrap_or_default());
                let y = (bottom + 24.0).max(body.center().y + 52.0);
                let btn = Rect::from_center_size(pos2(body.center().x, y), vec2(120.0, 30.0));
                let mut child = ui.new_child(UiBuilder::new().max_rect(btn).layout(Layout::top_down(Align::Center)));
                if parts::button(&mut child, t, "Try again", Btn::Secondary, Some(Icon::Refresh), Some("F5")).clicked() {
                    app.check(ui.ctx());
                }
            }
            (Run::Checking { step, .. }, _) => {
                let s = format!("{step}…");
                let sub = if pm::brew() {
                    "Homebrew updates its lists. No package changes."
                } else if pm::apt() {
                    "Package lists are fetched into a private folder. The system stays as it is."
                } else {
                    "Pacman lists are fetched into a temporary folder. The system stays as it is."
                };
                empty(ui, t, body, &s, sub);
            }
            _ => {
                empty(ui, t, body, "Not checked yet", "Press F5 to check.");
            }
        }
        return;
    };
    if report.pkgs.is_empty() {
        let when = date::clock(report.checked);
        let what = match pm::get() {
            pm::Backend::Brew => "Homebrew",
            pm::Backend::Apt => "the repos",
            pm::Backend::Pacman => "the repos and the AUR",
        };
        empty(ui, t, body, "Everything is up to date", &format!("Checked {what} at {when}."));
        return;
    }
    if app.table.rows.is_empty() {
        let msg = if app.filter.trim().is_empty() {
            format!("Nothing in {}", app.tab.label())
        } else {
            format!("No packages match \u{201c}{}\u{201d}", app.filter.trim())
        };
        empty(ui, t, body, &msg, "Press Esc to clear the filter.");
        return;
    }

    let selected = app.table.selected.clone();
    let mut scroll = ScrollArea::vertical().id_salt("pkgs").auto_shrink([false, false]);
    if app.table.scroll_to_selected {
        app.table.scroll_to_selected = false;
        if let Some(i) = selected.as_ref().and_then(|n| app.table.rows.iter().position(|&i| &report.pkgs[i].name == n)) {
            let top = i as f32 * ROW_H;
            let off = app.table.offset;
            if top < off {
                scroll = scroll.vertical_scroll_offset(top);
            } else if top + ROW_H > off + body.height() {
                scroll = scroll.vertical_scroll_offset(top + ROW_H - body.height());
            }
        }
    }
    let rows = &app.table.rows;
    let mut picked = None;
    let mut copy = None;
    let mut mark = None;
    let out = ui
        .scope_builder(UiBuilder::new().max_rect(body), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            scroll.show_rows(ui, ROW_H, rows.len(), |ui, range| {
                for &i in &rows[range] {
                    let pkg = &report.pkgs[i];
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                    let on = selected.as_deref() == Some(pkg.name.as_str());
                    paint_row(ui, t, r, pkg, on, app.marked.contains(&pkg.name), resp.hovered());
                    if resp.clicked() && ui.input(|i| i.modifiers.command) {
                        mark = Some(pkg.name.clone());
                    } else if resp.clicked() || resp.secondary_clicked() {
                        picked = Some(if on && resp.clicked() { None } else { Some(pkg.name.clone()) });
                    }
                    resp.context_menu(|ui| {
                        let w = 220.0;
                        if parts::menu_item(ui, t, Icon::Copy, "Copy name", None, false, w).clicked() {
                            copy = Some(pkg.name.clone());
                            ui.close();
                        }
                        if parts::menu_item(ui, t, Icon::Copy, "Copy new version", None, false, w).clicked() {
                            copy = Some(pkg.new.clone());
                            ui.close();
                        }
                    });
                }
            })
        })
        .inner;
    app.table.offset = out.state.clamped_offset().y;
    if let Some(s) = picked {
        app.table.selected = s;
    }
    if let Some(s) = copy {
        app.copied(ui.ctx(), &s);
    }
    if let Some(n) = mark {
        app.toggle_update(&n);
    }
}

/// A marked row: a check in place of the dot.
pub fn mark(p: &egui::Painter, t: &Theme, c: egui::Pos2) {
    p.circle_filled(c, 7.0, t.iris);
    parts::icon(p, c, Icon::Check, 10.0, t.base);
}

fn sort_arrow(p: &egui::Painter, c: egui::Pos2, desc: bool, color: Color32) {
    let (a, b) = if desc { (-2.0, 2.5) } else { (2.0, -2.5) };
    let pts = vec![pos2(c.x - 4.0, c.y + a), pos2(c.x + 4.0, c.y + a), pos2(c.x, c.y + b)];
    p.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

fn paint_row(ui: &Ui, t: &Theme, r: Rect, pkg: &Pkg, on: bool, marked: bool, hover: bool) {
    let p = ui.painter();
    let fill_rect = r.shrink2(vec2(6.0, 1.0));
    if on {
        p.rect_filled(fill_rect, CornerRadius::same(6), Theme::tint(t.iris, 0.16));
        p.rect_filled(Rect::from_min_size(pos2(fill_rect.min.x, r.center().y - 8.0), vec2(3.0, 16.0)), CornerRadius::same(2), t.iris);
    } else if hover {
        p.rect_filled(fill_rect, CornerRadius::same(6), t.overlay);
    }
    let (xs, ws) = layout(r);
    let mid = r.center().y;
    let truncate = |job: &mut LayoutJob, w: f32| job.wrap = TextWrapping::truncate_at_width(w);

    let dot_c = match pkg.level {
        Level::Routine => t.hl_high,
        l => level_color(t, l),
    };
    if marked {
        mark(p, t, pos2(xs[0] + 4.0, mid));
    } else {
        p.circle_filled(pos2(xs[0] + 4.0, mid), 4.0, dot_c);
    }

    let name_c = if on { t.iris } else { t.text };
    let mut job = LayoutJob::single_section(pkg.name.clone(), egui::TextFormat { font_id: font(W::SemiBold, 13.0), color: name_c, ..Default::default() });
    truncate(&mut job, ws[1]);
    let g = p.layout_job(job);
    p.galley(pos2(xs[1], mid - g.size().y / 2.0), g, name_c);

    if ws[2] > 0.0 {
        parts::tag(p, t, pos2(xs[2], mid), pm::short_repo(&pkg.repo), repo_color(t, &pkg.repo), true);
    }

    let mut job = version_job(t, pkg, 12.0);
    truncate(&mut job, ws[3]);
    let g = p.layout_job(job);
    p.galley(pos2(xs[3], mid - g.size().y / 2.0), g, t.text);

    if ws[4] > 0.0 {
        parts::text(p, pos2(xs[4], mid), Align2::LEFT_CENTER, pkg.kind.label(), W::MonoMedium, 11.0, t.readable(change_color(t, pkg.kind), t.surface));
    }
    if ws[5] > 0.0 {
        parts::text(p, pos2(xs[5] + ws[5], mid), Align2::RIGHT_CENTER, &format::size_short(pkg.download), W::Mono, 12.0, t.subtle);
    }

    // Strongest notes first. Tags that do not fit are cut, the side panel shows them all.
    let mut notes: Vec<_> = pkg.notes.iter().collect();
    notes.sort_by_key(|n| std::cmp::Reverse(n.level));
    let mut x = xs[6];
    let end = xs[6] + ws[6];
    for n in notes {
        let w = parts::text_size(p, &n.tag, W::SemiBold, 11.0).x + 16.0;
        if x + w > end {
            break;
        }
        parts::tag(p, t, pos2(x, mid), &n.tag, tag_color(t, n.level), false);
        x += w + 6.0;
    }
}

/// Used by the side panel for package facts.
pub fn reason(pkg: &Pkg) -> &'static str {
    match (&pkg.old, pkg.explicit) {
        (None, _) => "New dependency",
        (_, true) => "Installed by you",
        _ => "Dependency",
    }
}
