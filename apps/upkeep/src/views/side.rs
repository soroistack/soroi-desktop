//! The panel right of the table: what to do by hand, or the selected package.

use eframe::egui::{
    self, Align, Align2, CornerRadius, CursorIcon, Label, Layout, Rect, RichText, ScrollArea, Sense, Ui, UiBuilder, pos2,
    text::TextWrapping,
    vec2,
};

use super::packages::reason;
use super::{level_color, level_label, note_card, repo_color, change_color, version_job};
use crate::app::App;
use crate::check::{Level, Note, Pkg};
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
    Pacdiff,
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    ui.painter().rect_filled(rect, CornerRadius::same(10), t.surface);
    let inner = rect.shrink2(vec2(6.0, 6.0));
    let mut acts = Vec::new();
    let pkg = app.selected_pkg().cloned();
    let all = (!app.filter.trim().is_empty()).then(|| app.match_marks());
    ui.scope_builder(UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)), |ui| {
        ScrollArea::vertical().id_salt(("side", pkg.as_ref().map(|p| p.name.clone()))).auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin::same(12)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 8.0;
                match &pkg {
                    Some(p) => detail(ui, t, p, app.marked.contains(&p.name), all, &mut acts),
                    None => overview(ui, t, app, &mut acts),
                }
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
            Act::Pacdiff => app.merge_pacnew(ui.ctx()),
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

fn overview(ui: &mut Ui, t: &Theme, app: &App, acts: &mut Vec<Act>) {
    let Some(r) = &app.report else {
        heading(ui, t, "Before you upgrade", "The list fills in when the check is done.");
        return;
    };
    let hand: Vec<_> = r.notes.iter().filter(|n| n.level != Level::Routine).collect();
    let sub = if r.pkgs.is_empty() {
        "Nothing to upgrade."
    } else if hand.is_empty() {
        &format!("Nothing to do by hand. {} handles this upgrade.", crate::pm::title())
    } else {
        &format!("What {} cannot do for you. Select a package for its details.", crate::pm::name())
    };
    heading(ui, t, "Before you upgrade", sub);
    // Restart, log out and .pacnew get one short line each below. The news list shows unread posts.
    let after = |n: &&Note| n.level == Level::Caution && matches!(n.tag.as_str(), "reboot" | "log out" | "pacnew");
    let unread_news = |n: &&Note| n.level == Level::Caution && n.tag == "news";
    for n in r.notes.iter().filter(|n| !after(n) && !unread_news(n)) {
        if let Some(url) = note_card(ui, t, n) {
            acts.push(Act::Open(url));
        }
    }
    let tags: Vec<&str> = r.notes.iter().filter(after).map(|n| n.tag.as_str()).collect();
    if !tags.is_empty() {
        section(ui, t, "After the upgrade");
        let items = |tag: &str| r.notes.iter().filter(|n| n.tag == tag).flat_map(|n| n.items.iter().cloned()).collect::<Vec<_>>();
        if tags.contains(&"reboot") {
            after_line(ui, t, "Reboot to finish the update.", &items("reboot"), false);
        }
        if tags.contains(&"log out") {
            after_line(ui, t, "Log out and in to finish the update.", &items("log out"), false);
        }
        if tags.contains(&"pacnew") {
            let text = if r.pacnew.is_empty() {
                "Merge new .pacnew files with pacdiff.".to_string()
            } else {
                format!("Merge {} with pacdiff.", format::count(r.pacnew.len(), ".pacnew file", ".pacnew files"))
            };
            if after_line(ui, t, &text, &items("pacnew"), !r.pacnew.is_empty()) {
                acts.push(Act::Pacdiff);
            }
        }
    }
    let news: Vec<_> = r.news.iter().filter(|n| n.unread).collect();
    if !news.is_empty() {
        section(ui, t, "Arch news since the last upgrade");
        for n in news.into_iter().take(6) {
            if news_row(ui, t, n).clicked() {
                acts.push(Act::Open(n.link.clone()));
            }
        }
    }
}

/// One short line about a step after the upgrade. The hover lists the packages or files. True when Merge is clicked.
fn after_line(ui: &mut Ui, t: &Theme, text: &str, items: &[String], merge: bool) -> bool {
    let mut clicked = false;
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(10.0, 18.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 3.0, t.gold);
        let w = ui.available_width() - if merge { 90.0 } else { 0.0 };
        let label = ui
            .allocate_ui_with_layout(vec2(w, 18.0), Layout::left_to_right(Align::Center), |ui| {
                ui.set_width(w);
                ui.add(Label::new(RichText::new(text).font(font(W::Medium, 12.5)).color(t.text)).truncate())
            })
            .inner;
        if !items.is_empty() {
            let shown: Vec<&str> = items.iter().take(12).map(String::as_str).collect();
            label.on_hover_text(shown.join("\n"));
        }
        if merge {
            clicked = parts::button(ui, t, "Merge", Btn::Secondary, None, None).on_hover_text("Opens pacdiff in the terminal").clicked();
        }
    });
    clicked
}

fn news_row(ui: &mut Ui, t: &Theme, n: &crate::check::News) -> egui::Response {
    let w = ui.available_width();
    let title_font = font(W::Medium, 12.5);
    let g = ui.painter().layout(n.title.clone(), title_font.clone(), t.text, w - 16.0);
    let h = 22.0 + g.size().y + 8.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(6), t.overlay);
    }
    let top = pos2(rect.min.x + 8.0, rect.min.y + 13.0);
    let d = parts::text(p, top, Align2::LEFT_CENTER, &date::day(n.date), W::Mono, 11.0, t.muted);
    let x = d.max.x + 8.0;
    if !n.pkgs.is_empty() {
        parts::tag(p, t, pos2(x, top.y), &format!("about {}", n.pkgs.join(", ")), t.love, false);
    }
    let c = if resp.hovered() { t.iris } else { t.text };
    let g = p.layout(n.title.clone(), title_font, c, w - 16.0);
    p.galley(pos2(rect.min.x + 8.0, rect.min.y + 24.0), g, c);
    resp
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
            if parts::icon_button(ui, t, Icon::X, false).on_hover_text("Back to the overview (Esc)").clicked() {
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
