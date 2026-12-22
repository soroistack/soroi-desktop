//! The Packages page: search the repos and the AUR, then install or remove a package.

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Id, Label, Layout, Rect, RichText, ScrollArea, Sense, Stroke, Ui,
    UiBuilder, pos2,
    text::{LayoutJob, TextFormat, TextWrapping},
    vec2,
};

use super::packages::{self, ROW_H, empty};
use super::side::{fact, heading, section};
use super::{note_card, repo_color, search_field, table_and_side};
use crate::app::{App, FIND_ID, Job};
use crate::browse::{Details, Found, Scope};
use crate::check::{Helper, Level, Note};
use crate::format;
use crate::pm;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font};

const HEAD_H: f32 = 38.0;
const GAP: f32 = 16.0;
const PAD: f32 = 16.0;

enum Act {
    Open(String),
    Copy(String),
    Close,
    Run(Job),
    Update(Found),
    Mark(Found),
    MarkAll,
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    packages::topbar(ui, t, app);
    ui.add_space(16.0);
    toolbar(ui, t, app);
    ui.add_space(6.0);
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    let (table_r, side_r) = table_and_side(rect, app.browse.table.selected.is_some());
    let mut acts = Vec::new();
    if let Some(r) = table_r {
        table(ui, t, app, r, &mut acts);
    }
    if let Some(r) = side_r {
        side(ui, t, app, r, &mut acts);
    }
    for a in acts {
        match a {
            Act::Open(url) => app.open(&url),
            Act::Copy(s) => app.copied(ui.ctx(), &s),
            Act::Close => app.browse.table.selected = None,
            Act::Mark(f) => app.toggle_found(&f),
            Act::MarkAll => app.toggle_matches(),
            Act::Run(job) => app.ask(job),
            Act::Update(f) => app.ask_update_found(&f),
        }
    }
}

fn toolbar(ui: &mut Ui, t: &Theme, app: &mut App) {
    let narrow = ui.available_width() < 560.0;
    let row = if narrow { Layout::left_to_right(Align::Center) } else { Layout::right_to_left(Align::Center) };
    if narrow {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
        find(ui, t, app, r);
        ui.add_space(4.0);
    }
    let mut search_rect = Rect::NOTHING;
    ui.allocate_ui_with_layout(vec2(ui.available_width(), if narrow { 32.0 } else { 48.0 }), row, |ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let scopes = Scope::tabs();
        let labels: Vec<String> = scopes
            .iter()
            .map(|s| match app.browse.count(*s) {
                Some(n) => format!("{}  {n}", s.label()),
                None => s.label().to_string(),
            })
            .collect();
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        let on = scopes.iter().position(|s| *s == app.browse.scope).unwrap_or(0);
        if let Some(i) = parts::segmented(ui, t, "scopes", &refs, on) {
            app.browse.set_scope(scopes[i]);
        }
        if !narrow {
            ui.add_space(6.0);
            search_rect = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover()).0;
        }
    });
    if !narrow {
        find(ui, t, app, search_rect);
    }
}

fn find(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    let b = &mut app.browse;
    let hint = if b.scope == Scope::Installed { "Filter installed packages" } else { search_what() };
    if search_field(ui, t, rect, Id::unique(FIND_ID), &mut b.query, hint, &mut b.table.focus_search, b.searching) {
        b.edited();
    }
}

fn search_what() -> &'static str {
    match pm::get() {
        pm::Backend::Brew => "Search Homebrew",
        pm::Backend::Apt => "Search the repos",
        pm::Backend::Pacman => "Search the repos and the AUR",
    }
}

/// Left x and width of each column: dot, package, repo, version, votes or size, description.
/// A narrow table leaves out the last two. They get no width.
fn layout(rect: Rect) -> ([f32; 6], [f32; 6]) {
    let mut ws = [10.0, 200.0, super::repo_width(), 0.0, 56.0, 0.0];
    let fixed: f32 = ws.iter().sum::<f32>() + GAP * 5.0 + PAD * 2.0;
    let rest = rect.width() - fixed;
    if rest >= 170.0 {
        ws[3] = (rest * 0.3).clamp(130.0, 220.0);
        ws[5] = rest - ws[3];
    } else {
        ws[4] = 0.0;
        let rest = rect.width() - 10.0 - ws[2] - GAP * 3.0 - PAD * 2.0;
        ws[1] = rest * 0.55;
        ws[3] = rest * 0.45;
    }
    let mut xs = [0.0; 6];
    let mut x = rect.left() + PAD;
    for i in 0..6 {
        xs[i] = x;
        x += ws[i] + GAP;
    }
    (xs, ws)
}

fn table(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect, acts: &mut Vec<Act>) {
    let p = ui.painter().clone();
    p.rect_filled(rect, CornerRadius::same(10), t.surface);
    let head = Rect::from_min_size(rect.min, vec2(rect.width(), HEAD_H));
    let (xs, ws) = layout(rect);
    let installed_scope = app.browse.scope == Scope::Installed;
    let num_title = match (installed_scope, !pm::aur()) {
        (true, _) => "Size",
        (false, true) => "",
        (false, false) => "Votes",
    };
    let titles = ["", "Package", "Repo", "Version", num_title, "Description"];
    for (i, title) in titles.iter().enumerate().filter(|(i, _)| ws[*i] > 0.0) {
        let y = head.center().y;
        if i == 4 {
            parts::text(&p, pos2(xs[i] + ws[i], y), Align2::RIGHT_CENTER, title, W::Medium, 12.0, t.subtle);
        } else {
            parts::text(&p, pos2(xs[i], y), Align2::LEFT_CENTER, title, W::Medium, 12.0, t.subtle);
        }
    }
    p.hline(rect.x_range().shrink(8.0), head.max.y, Stroke::new(1.0, t.hl_low.lerp_to_gamma(t.hl_med, 0.5)));

    let body = Rect::from_min_max(pos2(rect.min.x, head.max.y + 4.0), pos2(rect.max.x, rect.max.y - 6.0));
    let b = &mut app.browse;
    b.table.view_h = body.height();
    let q = b.query.trim().to_string();
    if installed_scope {
        match (&b.installed, &b.installed_error) {
            (None, Some(e)) => {
                empty(ui, t, body, "Cannot read the installed packages", e);
                return;
            }
            (None, None) => {
                let from = match pm::get() {
                    pm::Backend::Brew => "From Homebrew.",
                    pm::Backend::Apt => "From the dpkg database.",
                    pm::Backend::Pacman => "From the pacman database.",
                };
                empty(ui, t, body, "Reading the installed packages…", from);
                return;
            }
            _ => {}
        }
    } else if q.is_empty() && b.searched.is_empty() {
        empty(ui, t, body, search_what(), "Type a name, or a word from the description.");
        return;
    }
    if b.table.rows.is_empty() {
        if b.searching {
            let what = match pm::get() {
                pm::Backend::Brew => "Homebrew's formulae and casks.",
                pm::Backend::Apt => "The package lists.",
                pm::Backend::Pacman => "The package database and the AUR.",
            };
            empty(ui, t, body, "Searching…", what);
            return;
        }
        let head = if installed_scope {
            format!("No installed package matches \u{201c}{q}\u{201d}")
        } else if b.scope == Scope::All {
            format!("Nothing matches \u{201c}{}\u{201d}", b.searched)
        } else {
            format!("Nothing in {} matches \u{201c}{}\u{201d}", b.scope.label(), b.searched)
        };
        let aur_problem = b.problems.iter().find(|p| p.contains("AUR")).filter(|_| b.scope == Scope::Aur);
        let sub = aur_problem.map_or("Try fewer words, or another list.", String::as_str);
        empty(ui, t, body, &head, sub);
        return;
    }

    let selected = b.table.selected.clone();
    let list = b.list();
    let mut scroll = ScrollArea::vertical().id_salt(("found", b.scope.label())).auto_shrink([false, false]);
    if b.table.scroll_to_selected
        && let Some(i) = selected.as_ref().and_then(|k| b.table.rows.iter().position(|&i| &list[i].key() == k))
    {
        let top = i as f32 * ROW_H;
        let off = b.table.offset;
        if top < off {
            scroll = scroll.vertical_scroll_offset(top);
        } else if top + ROW_H > off + body.height() {
            scroll = scroll.vertical_scroll_offset(top + ROW_H - body.height());
        }
    }
    let rows = &b.table.rows;
    let mut picked = None;
    let out = ui
        .scope_builder(UiBuilder::new().max_rect(body), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            scroll.show_rows(ui, ROW_H, rows.len(), |ui, range| {
                for &i in &rows[range] {
                    let f = &list[i];
                    let key = f.key();
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                    let on = selected.as_deref() == Some(key.as_str());
                    let marked = b.marked.contains_key(&key);
                    paint_row(ui, t, r, f, on, marked, resp.hovered(), installed_scope);
                    if resp.clicked() && ui.input(|i| i.modifiers.command) {
                        acts.push(Act::Mark(f.clone()));
                    } else if resp.clicked() || resp.secondary_clicked() {
                        picked = Some(if on && resp.clicked() { None } else { Some(key) });
                    }
                    resp.context_menu(|ui| {
                        let w = 220.0;
                        if f.installed.is_none() && f.repo != "local" && parts::menu_item(ui, t, Icon::Down, "Install", Some("Ctrl I"), false, w).clicked() {
                            acts.push(Act::Run(Job::Install(vec![f.clone()])));
                            ui.close();
                        }
                        if f.outdated() && f.repo != "local" && parts::menu_item(ui, t, Icon::Up, "Update", Some("Ctrl Shift U"), false, w).clicked() {
                            acts.push(Act::Update(f.clone()));
                            ui.close();
                        }
                        if f.installed.is_some() && parts::menu_item(ui, t, Icon::Trash, "Remove", Some("Del"), true, w).clicked() {
                            acts.push(Act::Run(Job::Remove(f.clone())));
                            ui.close();
                        }
                        if parts::menu_item(ui, t, Icon::Copy, "Copy name", None, false, w).clicked() {
                            acts.push(Act::Copy(f.name.clone()));
                            ui.close();
                        }
                    });
                }
            })
        })
        .inner;
    b.table.scroll_to_selected = false;
    b.table.offset = out.state.clamped_offset().y;
    if let Some(s) = picked {
        b.table.selected = s;
    }
}

/// The installed packages, read only. The Updates page shows them until the first check ends.
pub fn installed_preview(ui: &mut Ui, t: &Theme, app: &App, rect: Rect) {
    let p = ui.painter().clone();
    p.rect_filled(rect, CornerRadius::same(10), t.surface);
    let head = Rect::from_min_size(rect.min, vec2(rect.width(), HEAD_H));
    let (xs, ws) = layout(rect);
    let titles = ["", "Installed", "Repo", "Version", "Size", "Description"];
    for (i, title) in titles.iter().enumerate().filter(|(i, _)| ws[*i] > 0.0) {
        let y = head.center().y;
        if i == 4 {
            parts::text(&p, pos2(xs[i] + ws[i], y), Align2::RIGHT_CENTER, title, W::Medium, 12.0, t.subtle);
        } else {
            parts::text(&p, pos2(xs[i], y), Align2::LEFT_CENTER, title, W::Medium, 12.0, t.subtle);
        }
    }
    p.hline(rect.x_range().shrink(8.0), head.max.y, Stroke::new(1.0, t.hl_low.lerp_to_gamma(t.hl_med, 0.5)));
    let body = Rect::from_min_max(pos2(rect.min.x, head.max.y + 4.0), pos2(rect.max.x, rect.max.y - 6.0));
    let list = app.browse.installed.as_deref().unwrap_or_default();
    ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical().id_salt("installed-preview").auto_shrink([false, false]).show_rows(ui, ROW_H, list.len(), |ui, range| {
            for f in &list[range] {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
                paint_row(ui, t, r, f, false, false, resp.hovered(), true);
            }
        });
    });
}

fn status_color(t: &Theme, f: &Found) -> Option<Color32> {
    match (&f.installed, f.outdated()) {
        (Some(_), true) => Some(t.gold),
        (Some(_), false) => Some(t.foam),
        (None, _) => None,
    }
}

/// Orphan and out-of-date flags for AUR packages. The installed list also marks what the person installed.
fn flags(f: &Found, installed_scope: bool) -> Vec<(&'static str, Level)> {
    let mut v = Vec::new();
    if let Some(a) = &f.aur {
        if a.out_of_date.is_some() {
            v.push(("out of date", Level::Caution));
        }
        if a.maintainer.is_none() {
            v.push(("orphan", Level::Attention));
        }
    }
    if installed_scope && f.explicit {
        v.push(("by you", Level::Routine));
    }
    v
}

#[allow(clippy::too_many_arguments)]
fn paint_row(ui: &Ui, t: &Theme, r: Rect, f: &Found, on: bool, marked: bool, hover: bool, installed_scope: bool) {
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
    let dot = pos2(xs[0] + 4.0, mid);
    match status_color(t, f) {
        _ if marked => packages::mark(p, t, dot),
        Some(c) => {
            p.circle_filled(dot, 4.0, c);
        }
        None => {
            p.circle_stroke(dot, 3.5, Stroke::new(1.5, t.hl_high));
        }
    }

    let line = |s: &str, x: f32, w: f32, wt: W, size: f32, c: Color32| {
        let mut job = LayoutJob::single_section(s.to_string(), TextFormat { font_id: font(wt, size), color: c, ..Default::default() });
        job.wrap = TextWrapping::truncate_at_width(w.max(10.0));
        let g = p.layout_job(job);
        p.galley(pos2(x, mid - g.size().y / 2.0), g, c);
    };
    line(&f.name, xs[1], ws[1], W::SemiBold, 13.0, if on { t.iris } else { t.text });
    parts::tag(p, t, pos2(xs[2], mid), pm::short_repo(&f.repo), repo_color(t, &f.repo), true);

    let mut job = LayoutJob::default();
    let fmt = |wt, c| TextFormat { font_id: font(wt, 12.0), color: c, valign: Align::Center, ..Default::default() };
    match &f.installed {
        Some(i) if i != &f.version => {
            job.append(i, 0.0, fmt(W::Mono, t.muted));
            job.append("→", 6.0, fmt(W::Mono, t.muted));
            job.append(&f.version, 6.0, fmt(W::MonoMedium, t.readable(t.gold, t.surface)));
        }
        _ => job.append(&f.version, 0.0, fmt(W::Mono, t.subtle)),
    }
    job.wrap = TextWrapping::truncate_at_width(ws[3]);
    let g = p.layout_job(job);
    p.galley(pos2(xs[3], mid - g.size().y / 2.0), g, t.text);

    if ws[5] == 0.0 {
        return;
    }
    let num = if installed_scope { format::size_short(f.size) } else { f.aur.as_ref().map(|a| a.votes.to_string()).unwrap_or_default() };
    parts::text(p, pos2(xs[4] + ws[4], mid), Align2::RIGHT_CENTER, &num, W::Mono, 12.0, t.subtle);

    // Tags that do not fit are left out. The side panel shows them all.
    let end = xs[5] + ws[5];
    let mut x = xs[5];
    for (label, level) in flags(f, installed_scope) {
        if x + parts::text_size(p, label, W::SemiBold, 11.0).x + 16.0 > end {
            break;
        }
        x = parts::tag(p, t, pos2(x, mid), label, super::tag_color(t, level), false).max.x + 8.0;
    }
    if end - x > 24.0 {
        line(&f.desc, x, end - x, W::Regular, 12.5, t.subtle);
    }
}

fn side(ui: &mut Ui, t: &Theme, app: &App, rect: Rect, acts: &mut Vec<Act>) {
    ui.painter().rect_filled(rect, CornerRadius::same(10), t.surface);
    let inner = rect.shrink2(vec2(6.0, 6.0));
    let found = app.browse.selected().cloned();
    ui.scope_builder(UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)), |ui| {
        let salt = ("browse-side", found.as_ref().map(Found::key));
        ScrollArea::vertical().id_salt(salt).auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin::same(12)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 8.0;
                match &found {
                    Some(f) => detail(ui, t, app, f, acts),
                    None => overview(ui, t, app),
                }
            });
        });
    });
}

fn helper_name(h: Helper) -> &'static str {
    match h {
        Helper::Yay => "yay",
        Helper::Paru => "paru",
        Helper::Pacman => "makepkg",
        Helper::Apt { .. } => "apt",
        Helper::Brew => "brew",
    }
}

fn overview(ui: &mut Ui, t: &Theme, app: &App) {
    let b = &app.browse;
    let sub = if b.scope == Scope::Installed {
        let by = match pm::get() {
            pm::Backend::Brew => "Homebrew",
            pm::Backend::Apt => "dpkg",
            pm::Backend::Pacman => "pacman",
        };
        format!("Everything {by} installed. Select a package to remove it.")
    } else {
        format!("{}. Select a package to install or remove it.", search_what())
    };
    heading(ui, t, "Packages", &sub);
    for p in b.problems.iter().chain(&b.installed_error) {
        note_card(ui, t, &Note::new(Level::Caution, "problem", p.as_str()));
    }
    if let Some(list) = &b.installed {
        section(ui, t, "This machine");
        let by_you = list.iter().filter(|f| f.explicit).count();
        let foreign = list.iter().filter(|f| if pm::brew() { f.repo == "cask" } else { f.is_aur() }).count();
        fact(ui, t, "Installed", &format::count(list.len(), "package", "packages"));
        fact(ui, t, "By you", &by_you.to_string());
        let label = match pm::get() {
            pm::Backend::Brew => "Apps (casks)",
            pm::Backend::Apt => "From no repo",
            pm::Backend::Pacman => "AUR and local",
        };
        fact(ui, t, label, &foreign.to_string());
    }
    section(ui, t, "How it works");
    let term = app.terminal.as_ref().map_or("a terminal", |x| x.name.as_str());
    let text = if pm::brew() {
        "Install, Update and Remove run Homebrew in the background, and the log shows what it does. \
         Apps are casks, everything else is a formula. Search uses the lists from the last check."
            .to_string()
    } else if pm::apt() {
        format!(
            "Install, Update and Remove open {term}. apt shows every change there and asks before it starts. \
             Search uses the package lists from the last apt update. Install updates them first."
        )
    } else {
        format!(
            "Install, Update and Remove open {term}. Pacman shows every change there and asks before it starts. \
             AUR packages build with {}. Search uses the package database from the last sync.",
            helper_name(app.helper())
        )
    };
    ui.add(Label::new(RichText::new(text).font(font(W::Regular, 12.5)).color(t.subtle)).wrap());
    section(ui, t, "Keys");
    for (k, v) in [
        ("/", "Search. Arrows pick a row while you type"),
        ("Space", "Mark for one install or update"),
        ("Ctrl A", "Mark every package the search shows"),
        ("Ctrl I", "Install the selected package"),
        ("Ctrl Shift U", "Update the selected package"),
        ("Del", "Remove the selected package"),
        ("Enter", "Package page"),
        ("Tab", "Updates or Packages"),
    ] {
        fact(ui, t, &parts::key_hint(k), v);
    }
}

fn list_fact(ui: &mut Ui, t: &Theme, key: &str, v: &[String]) {
    if v.is_empty() {
        return;
    }
    let shown: Vec<&str> = v.iter().take(8).map(String::as_str).collect();
    let mut s = format!("{}: {}", v.len(), shown.join(", "));
    if v.len() > 8 {
        s.push_str(&format!(" and {} more", v.len() - 8));
    }
    fact(ui, t, key, &s);
}

fn detail(ui: &mut Ui, t: &Theme, app: &App, f: &Found, acts: &mut Vec<Act>) {
    ui.horizontal(|ui| {
        let w = ui.available_width() - 40.0;
        let mut job = LayoutJob::single_section(f.name.clone(), TextFormat { font_id: font(W::Bold, 18.0), color: t.text, ..Default::default() });
        job.wrap = TextWrapping::truncate_at_width(w);
        ui.add(Label::new(job));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if parts::icon_button(ui, t, Icon::X, false).on_hover_text("Back to the overview (Esc)").clicked() {
                acts.push(Act::Close);
            }
        });
    });
    if !f.desc.is_empty() {
        ui.add(Label::new(RichText::new(&f.desc).font(font(W::Regular, 13.0)).color(t.subtle)).wrap());
    }
    ui.horizontal_wrapped(|ui| {
        let p = ui.painter().clone();
        let mut tag = |s: &str, c, mono| {
            let w = parts::text_size(&p, s, if mono { W::MonoMedium } else { W::SemiBold }, 11.0).x + 16.0;
            let (r, _) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
            parts::tag(&p, t, r.left_center(), s, c, mono);
        };
        tag(&f.repo, repo_color(t, &f.repo), true);
        let (label, c) = match status_color(t, f) {
            Some(c) if f.outdated() => ("update waits", c),
            Some(c) => ("installed", c),
            None => ("not installed", t.subtle),
        };
        tag(label, c, false);
        for (label, level) in flags(f, app.browse.scope == Scope::Installed) {
            tag(label, super::tag_color(t, level), false);
        }
    });

    section(ui, t, "Details");
    fact(ui, t, if f.repo == "local" || f.installed.as_ref() == Some(&f.version) { "Version" } else { "Available" }, &f.version);
    match app.browse.details.get(&f.key()) {
        Some(Some(d)) => details(ui, t, f, d),
        _ => {
            ui.label(RichText::new("Loading details…").font(font(W::Medium, 12.5)).color(t.muted));
        }
    }
    if f.outdated() {
        ui.add(Label::new(RichText::new("A newer version waits. Update it alone, or with everything on the Updates page.").font(font(W::Medium, 12.5)).color(t.readable(t.gold, t.surface))).wrap());
    }

    ui.add_space(6.0);
    let d = app.browse.details.get(&f.key()).and_then(Option::as_ref);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        if f.installed.is_none() && f.repo != "local" {
            if parts::button(ui, t, "Install", Btn::Primary, Some(Icon::Down), Some(&parts::key_hint("Ctrl I"))).clicked() {
                acts.push(Act::Run(Job::Install(vec![f.clone()])));
            }
        } else if f.installed.is_some() {
            if f.outdated() && f.repo != "local" && parts::button(ui, t, "Update", Btn::Primary, Some(Icon::Up), Some(&parts::key_hint("Ctrl Shift U"))).clicked() {
                acts.push(Act::Update(f.clone()));
            }
            if parts::button(ui, t, "Remove", Btn::Secondary, Some(Icon::Trash), Some("Del")).clicked() {
                acts.push(Act::Run(Job::Remove(f.clone())));
            }
        }
        if crate::app::can_mark(f) && super::side::mark_button(ui, t, app.browse.marked.contains_key(&f.key())).clicked() {
            acts.push(Act::Mark(f.clone()));
        }
        let all = (!app.browse.query.trim().is_empty()).then(|| app.match_marks());
        if super::side::mark_all_button(ui, t, all) {
            acts.push(Act::MarkAll);
        }
        if let Some(url) = f.page()
            && parts::button(ui, t, "Package page", Btn::Secondary, Some(Icon::Link), Some("Enter")).clicked()
        {
            acts.push(Act::Open(url));
        }
        if let Some(url) = f.pkgbuild()
            && parts::button(ui, t, "PKGBUILD", Btn::Secondary, Some(Icon::Link), None).clicked()
        {
            acts.push(Act::Open(url));
        }
        if let Some(url) = d.and_then(|d| d.url.clone())
            && parts::button(ui, t, "Website", Btn::Secondary, Some(Icon::Link), None).clicked()
        {
            acts.push(Act::Open(url));
        }
        if parts::button(ui, t, "Copy name", Btn::Ghost, Some(Icon::Copy), None).clicked() {
            acts.push(Act::Copy(f.name.clone()));
        }
    });
}

fn details(ui: &mut Ui, t: &Theme, f: &Found, d: &Details) {
    for (k, v) in &d.fields {
        if *k == "Installed" && v == &f.version {
            continue;
        }
        fact(ui, t, k, v);
    }
    list_fact(ui, t, "Depends on", &d.depends);
    list_fact(ui, t, "Build needs", &d.build_depends);
    list_fact(ui, t, "Required by", &d.required_by);
    list_fact(ui, t, "Optional for", &d.optional_for);
    if let Some(n) = &d.note {
        ui.add(Label::new(RichText::new(n).font(font(W::Medium, 12.5)).color(t.muted)).wrap());
    }
}
