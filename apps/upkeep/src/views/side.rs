//! The panel right of the table: the selected package.

use eframe::egui::{
    self, Align, Align2, CornerRadius, Label, Layout, Rect, RichText, ScrollArea, Sense, Ui, UiBuilder, pos2,
    text::TextWrapping,
    vec2,
};

use super::packages::reason;
use super::{level_color, level_label, note_card, repo_color, change_color, version_job};
use crate::app::App;
use crate::check::{Level, Pkg};
use crate::date;
use crate::format;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font};

enum Act {
    Open(String),
    Copy(String),
    Close,
    Update,
    Mark(String),
    MarkAll,
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    let Some(pkg) = app.selected_pkg().cloned() else { return };
    ui.painter().rect_filled(rect, CornerRadius::same(10), t.surface);
    let inner = rect.shrink2(vec2(6.0, 6.0));
    let mut acts = Vec::new();
    let all = (!app.filter.trim().is_empty()).then(|| app.match_marks());
    ui.scope_builder(UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)), |ui| {
        ScrollArea::vertical().id_salt(("side", &pkg.name)).auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin::same(12)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 8.0;
                detail(ui, t, &pkg, app.marked.contains(&pkg.name), all, &mut acts);
            });
        });
    });
    for a in acts {
        match a {
            Act::Open(url) => app.open(&url),
            Act::Copy(s) => app.copied(ui.ctx(), &s),
            Act::Close => app.table.selected = None,
            Act::Update => app.ask_update_selected(),
            Act::Mark(n) => app.toggle_update(&n),
            Act::MarkAll => app.toggle_matches(),
        }
    }
}

pub(super) fn heading(ui: &mut Ui, t: &Theme, name: &str, sub: &str) {
    ui.label(RichText::new(name).font(font(W::Bold, 16.0)).color(t.text));
    if !sub.is_empty() {
        ui.add(Label::new(RichText::new(sub).font(font(W::Medium, 12.0)).color(t.muted)).wrap());
    }
}

pub(super) fn section(ui: &mut Ui, t: &Theme, name: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(name).font(font(W::SemiBold, 13.0)).color(t.subtle));
}

/// Marks the package for one install or update with others. The hint teaches Space.
pub(super) fn mark_button(ui: &mut Ui, t: &Theme, marked: bool) -> egui::Response {
    let label = if marked { "Unmark" } else { "Mark" };
    parts::button(ui, t, label, Btn::Secondary, Some(Icon::Check), Some("Space")).on_hover_text("Mark several, then install or update them at once")
}

/// Marks every package the search shows. `all` is the count that can be marked and how many are marked.
pub(super) fn mark_all_button(ui: &mut Ui, t: &Theme, all: Option<(usize, usize)>) -> bool {
    let Some((n, on)) = all.filter(|a| a.0 > 1) else { return false };
    let label = if on == n { format!("Unmark all {n}") } else { format!("Mark all {n}") };
    parts::button(ui, t, &label, Btn::Secondary, Some(Icon::Check), Some(&parts::key_hint("Ctrl A"))).on_hover_text("Every package the search shows").clicked()
}

pub(super) fn fact(ui: &mut Ui, t: &Theme, key: &str, value: &str) {
    let w = ui.available_width();
    let p = ui.painter().clone();
    let vw = w - 110.0;
    let g = p.layout(value.to_string(), font(W::Medium, 12.5), t.text, vw);
    let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y.max(18.0)), Sense::hover());
    parts::text(&p, pos2(r.min.x, r.min.y + 9.0), Align2::LEFT_CENTER, key, W::Medium, 12.0, t.muted);
    p.galley(pos2(r.min.x + 110.0, r.min.y), g, t.text);
}

fn detail(ui: &mut Ui, t: &Theme, pkg: &Pkg, marked: bool, all: Option<(usize, usize)>, acts: &mut Vec<Act>) {
    ui.horizontal(|ui| {
        let w = ui.available_width() - 40.0;
        let mut job = egui::text::LayoutJob::single_section(
            pkg.name.clone(),
            egui::TextFormat { font_id: font(W::Bold, 18.0), color: t.text, ..Default::default() },
        );
        job.wrap = TextWrapping::truncate_at_width(w);
        ui.add(Label::new(job));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if parts::icon_button(ui, t, Icon::X, false).on_hover_text("Close (Esc)").clicked() {
                acts.push(Act::Close);
            }
        });
    });
    if !pkg.desc.is_empty() {
        ui.add(Label::new(RichText::new(&pkg.desc).font(font(W::Regular, 13.0)).color(t.subtle)).wrap());
    }
    ui.horizontal(|ui| {
        let p = ui.painter().clone();
        let tag = |ui: &mut Ui, s: &str, c, mono| {
            let w = parts::text_size(&p, s, if mono { W::MonoMedium } else { W::SemiBold }, 11.0).x + 16.0;
            let (r, _) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
            parts::tag(&p, t, r.left_center(), s, c, mono);
        };
        tag(ui, &pkg.repo, repo_color(t, &pkg.repo), true);
        tag(ui, pkg.kind.label(), change_color(t, pkg.kind), true);
        let lc = match pkg.level {
            Level::Routine => t.subtle,
            l => level_color(t, l),
        };
        tag(ui, level_label(pkg.level), lc, false);
    });
    ui.add(Label::new(version_job(t, pkg, 13.0)).wrap());

    section(ui, t, "Details");
    if pkg.download > 0 {
        fact(ui, t, "Download", &format::size(pkg.download));
    }
    if pkg.size_new > 0 {
        let v = if pkg.old.is_some() {
            format!("{} ({})", format::size(pkg.size_new), format::delta(pkg.size_delta()))
        } else {
            format::size(pkg.size_new)
        };
        fact(ui, t, "Installed size", &v);
    }
    fact(ui, t, "Reason", reason(pkg));
    if !pkg.required_by.is_empty() {
        let names: Vec<&str> = pkg.required_by.iter().take(8).map(String::as_str).collect();
        let more = pkg.required_by.len().saturating_sub(8);
        let mut v = format!("{}: {}", pkg.required_by.len(), names.join(", "));
        if more > 0 {
            v.push_str(&format!(" and {more} more"));
        }
        fact(ui, t, "Required by", &v);
    }
    if let Some(a) = &pkg.aur {
        fact(ui, t, "Maintainer", a.maintainer.as_deref().unwrap_or("none (orphan)"));
        fact(ui, t, "Votes", &format!("{} · popularity {:.2}", a.votes, a.popularity));
        if a.last_modified > 0 {
            fact(ui, t, "AUR update", &format!("{} ({})", date::day(a.last_modified), date::ago(a.last_modified, date::now())));
        }
        if let Some(o) = a.out_of_date {
            fact(ui, t, "Out of date", &format!("flagged {}", date::day(o)));
        }
    }

    if !pkg.notes.is_empty() {
        section(ui, t, "Notes");
        let mut notes: Vec<_> = pkg.notes.iter().collect();
        notes.sort_by_key(|n| std::cmp::Reverse(n.level));
        for n in notes {
            if let Some(url) = note_card(ui, t, n) {
                acts.push(Act::Open(url));
            }
        }
    }

    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        if pkg.old.is_some() && parts::button(ui, t, "Update", Btn::Primary, Some(Icon::Up), Some(&parts::key_hint("Ctrl Shift U"))).clicked() {
            acts.push(Act::Update);
        }
        if pkg.old.is_some() && mark_button(ui, t, marked).clicked() {
            acts.push(Act::Mark(pkg.name.clone()));
        }
        if mark_all_button(ui, t, all) {
            acts.push(Act::MarkAll);
        }
        if parts::button(ui, t, "Package page", Btn::Secondary, Some(Icon::Link), Some("Enter")).clicked() {
            acts.push(Act::Open(pkg.page()));
        }
        if let Some(a) = &pkg.aur {
            let base = if a.base.is_empty() { &pkg.name } else { &a.base };
            if parts::button(ui, t, "PKGBUILD changes", Btn::Secondary, Some(Icon::Link), None).clicked() {
                acts.push(Act::Open(format!("https://aur.archlinux.org/cgit/aur.git/log/?h={base}")));
            }
        }
        if parts::button(ui, t, "Copy name", Btn::Ghost, Some(Icon::Copy), None).clicked() {
            acts.push(Act::Copy(pkg.name.clone()));
        }
    });
}
