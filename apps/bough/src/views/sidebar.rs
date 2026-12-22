use eframe::egui::{Align2, Color32, CursorIcon, Rect, Response, ScrollArea, Sense, Ui, pos2, vec2};

use super::{at, row_fill};
use crate::actions::Act;
use crate::app::{App, Repo, Sel};
use crate::ask::Modal;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, motion};

const ROW_H: f32 = 28.0;

enum Do {
    Select(String),
    Checkout(String),
    Merge(String),
    Rebase(String),
    Apply(String, bool),
    Drop(String),
    Copy(String),
    Worktree(std::path::PathBuf),
}

/// In a narrow window a button next to the repository opens and closes the list.
pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, narrow: bool) {
    let area = ui.max_rect();
    header(ui, t, app, if narrow { 48.0 } else { 0.0 });
    if narrow {
        let r = Rect::from_center_size(pos2(area.max.x - 32.0, area.min.y + 34.0), vec2(32.0, 32.0));
        let ic = if app.refs_open { Icon::X } else { Icon::Branch };
        let tip = if app.refs_open { "Back to the graph" } else { "Branches, tags and stashes" };
        if at(ui, r, "refs-button", |ui| parts::icon_button(ui, t, ic, 32.0)).on_hover_text(tip).clicked() {
            app.refs_open = !app.refs_open;
        }
        if !app.refs_open {
            return;
        }
    }
    let body = Rect::from_min_max(pos2(area.min.x, area.min.y + 76.0), area.max);
    let mut todo = None;
    let mut fold = None;
    if let Some(r) = &app.repo {
        at(ui, body, "refs", |ui| {
            ScrollArea::vertical().id_salt("refs").auto_shrink([false, false]).show(ui, |ui| {
                todo = sections(ui, t, app, r, &mut fold);
                ui.add_space(12.0);
            });
        });
    }
    if let Some(i) = fold {
        app.folded[i] = !app.folded[i];
    }
    match todo {
        Some(Do::Select(sha)) => {
            app.refs_open = false;
            app.go_to(&sha);
        }
        Some(Do::Checkout(b)) => app.ask_checkout(&b),
        Some(Do::Merge(b)) => app.ask_merge(&b),
        Some(Do::Rebase(b)) => app.picked(crate::ask::PickFor::Rebase, &b),
        Some(Do::Apply(sha, drop)) => app.run(Act::Apply { sha, drop }),
        Some(Do::Drop(sha)) => app.ask_drop(&sha),
        Some(Do::Worktree(p)) => app.open_repo(&p),
        Some(Do::Copy(s)) => {
            ui.ctx().copy_text(s.clone());
            app.toast(true, &format!("Copied {s}"), "");
        }
        None => {}
    }
}

/// The app mark with the repository and its branch. A click opens the list of repositories.
fn header(ui: &mut Ui, t: &Theme, app: &mut App, right: f32) {
    let Some(repo) = &app.repo else { return };
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width() - right, 68.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Open another repository (Ctrl O)");
    let p = ui.painter().clone();
    row_fill(ui, t, r.shrink2(vec2(8.0, 8.0)), &resp, false);
    let mark = Rect::from_center_size(pos2(r.min.x + 32.0, r.center().y), vec2(30.0, 30.0));
    parts::brand(&p, t, mark);
    let x = mark.max.x + 11.0;
    let room = r.max.x - x - 34.0;
    parts::cut(&p, pos2(x, r.center().y - 9.0), &repo.name, W::Bold, 15.0, t.text, room);
    let on = repo.state.branch.as_deref().unwrap_or("no branch");
    parts::cut(&p, pos2(x, r.center().y + 10.0), on, W::Medium, 12.0, t.muted, room);
    parts::icon(&p, pos2(r.max.x - 24.0, r.center().y), Icon::Chevron, 13.0, t.muted);
    if resp.clicked() {
        app.modal = Some(Modal::Open { path: String::new() });
    }
}

struct Item<'a> {
    icon: Icon,
    name: &'a str,
    /// Small text on the right, like "2 up".
    note: String,
    current: bool,
    on: bool,
}

fn sections(ui: &mut Ui, t: &Theme, app: &App, r: &Repo, fold: &mut Option<usize>) -> Option<Do> {
    let s = &r.state;
    let sel = match &app.sel {
        Some(Sel::Commit(sha)) => sha.as_str(),
        _ => "",
    };
    let mut todo = None;
    let on = s.branch.as_deref();
    let into = on.map(|b| format!("Merge into {b}\u{2026}"));
    let onto = |name: &str| on.map(|b| format!("Rebase {b} onto {name}\u{2026}"));

    if heading(ui, t, "Branches", s.locals.len(), app.folded[0]) {
        *fold = Some(0);
    }
    for b in s.locals.iter().filter(|_| !app.folded[0]) {
        let mut note = Vec::new();
        for (n, arrow) in [(b.ahead, "\u{2191}"), (b.behind, "\u{2193}")] {
            if n > 0 {
                note.push(format!("{arrow}{n}"));
            }
        }
        if b.worktree.is_some() {
            note.push("worktree".into());
        }
        let current = on == Some(&b.name);
        let item = Item { icon: Icon::Branch, name: &b.name, note: note.join(" "), current, on: b.sha == sel };
        let resp = row(ui, t, ("local", &b.name), &item);
        if resp.double_clicked() {
            todo = Some(Do::Checkout(b.name.clone()));
        } else if resp.clicked() {
            todo = Some(Do::Select(b.sha.clone()));
        }
        resp.context_menu(|ui| {
            if let Some(w) = &b.worktree
                && entry(ui, "Open its worktree")
            {
                todo = Some(Do::Worktree(w.clone()));
            }
            if !current {
                if b.worktree.is_none() && entry(ui, "Check out") {
                    todo = Some(Do::Checkout(b.name.clone()));
                }
                branch_menu(ui, &b.name, into.as_deref(), onto(&b.name).as_deref(), &mut todo);
            }
            if entry(ui, "Copy the name") {
                todo = Some(Do::Copy(b.name.clone()));
            }
        });
    }

    if !s.remotes.is_empty() && heading(ui, t, "Remote branches", s.remotes.len(), app.folded[1]) {
        *fold = Some(1);
    }
    for b in s.remotes.iter().filter(|_| !app.folded[1]) {
        let item = Item { icon: Icon::Cloud, name: &b.name, note: String::new(), current: false, on: b.sha == sel };
        let resp = row(ui, t, ("remote", &b.name), &item);
        if resp.double_clicked() {
            todo = Some(Do::Checkout(b.name.clone()));
        } else if resp.clicked() {
            todo = Some(Do::Select(b.sha.clone()));
        }
        resp.context_menu(|ui| {
            if entry(ui, "Check out") {
                todo = Some(Do::Checkout(b.name.clone()));
            }
            branch_menu(ui, &b.name, into.as_deref(), onto(&b.name).as_deref(), &mut todo);
            if entry(ui, "Copy the name") {
                todo = Some(Do::Copy(b.name.clone()));
            }
        });
    }

    if !s.tags.is_empty() && heading(ui, t, "Tags", s.tags.len(), app.folded[2]) {
        *fold = Some(2);
    }
    // Newest version first, as names sort.
    for x in s.tags.iter().rev().filter(|_| !app.folded[2]) {
        let item = Item { icon: Icon::Tag, name: &x.name, note: String::new(), current: false, on: x.sha == sel };
        let resp = row(ui, t, ("tag", &x.name), &item);
        if resp.clicked() {
            todo = Some(Do::Select(x.sha.clone()));
        }
        resp.context_menu(|ui| {
            if entry(ui, "Copy the name") {
                todo = Some(Do::Copy(x.name.clone()));
            }
        });
    }

    if !s.stashes.is_empty() && heading(ui, t, "Stashes", s.stashes.len(), app.folded[3]) {
        *fold = Some(3);
    }
    for x in s.stashes.iter().filter(|_| !app.folded[3]) {
        let name = stash_name(&x.message);
        let item = Item { icon: Icon::Stash, name, note: String::new(), current: false, on: x.sha == sel };
        let resp = row(ui, t, ("stash", &x.sha), &item).on_hover_text(&x.message);
        if resp.clicked() {
            todo = Some(Do::Select(x.sha.clone()));
        }
        resp.context_menu(|ui| {
            if entry(ui, "Apply and drop") {
                todo = Some(Do::Apply(x.sha.clone(), true));
            }
            if entry(ui, "Apply and keep") {
                todo = Some(Do::Apply(x.sha.clone(), false));
            }
            if entry(ui, "Drop\u{2026}") {
                todo = Some(Do::Drop(x.sha.clone()));
            }
        });
    }
    todo
}

fn branch_menu(ui: &mut Ui, name: &str, into: Option<&str>, onto: Option<&str>, todo: &mut Option<Do>) {
    if into.is_some_and(|l| entry(ui, l)) {
        *todo = Some(Do::Merge(name.into()));
    }
    if onto.is_some_and(|l| entry(ui, l)) {
        *todo = Some(Do::Rebase(name.into()));
    }
}

/// A line of a right-click menu. Closes the menu on click.
pub fn entry(ui: &mut Ui, label: &str) -> bool {
    let hit = ui.button(label).clicked();
    if hit {
        ui.close();
    }
    hit
}

/// "try a dark page" for "On main: try a dark page". A stash without a message reads "WIP on main".
pub fn stash_name(message: &str) -> &str {
    match message.split_once(": ") {
        Some((wip, _)) if wip.starts_with("WIP on ") => wip,
        Some((_, name)) => name,
        None => message,
    }
}

/// A section head that folds its rows. Returns true on click.
fn heading(ui: &mut Ui, t: &Theme, name: &str, n: usize, folded: bool) -> bool {
    ui.add_space(8.0);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let k = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let p = ui.painter();
    let c = t.subtle.lerp_to_gamma(t.text, k);
    let left = pos2(r.min.x + 18.0, r.center().y);
    let nr = parts::text(p, left, Align2::LEFT_CENTER, name, W::SemiBold, 12.0, c);
    let count_at = pos2(nr.max.x + 7.0, left.y);
    parts::text(p, count_at, Align2::LEFT_CENTER, &n.to_string(), W::Medium, 11.5, t.muted);
    if folded || k > 0.0 {
        let c = if folded { t.muted } else { t.muted.gamma_multiply(k) };
        parts::icon(p, pos2(r.max.x - 24.0, left.y), if folded { Icon::Plus } else { Icon::Minus }, 10.0, c);
    }
    resp.clicked()
}

fn row(ui: &mut Ui, t: &Theme, salt: impl std::hash::Hash + std::fmt::Debug, x: &Item) -> Response {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
    let resp = ui.interact(r, ui.scope_id().with(salt), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    if !ui.is_rect_visible(r) {
        return resp;
    }
    row_fill(ui, t, r.shrink2(vec2(8.0, 1.0)), &resp, x.on);
    let p = ui.painter();
    let y = r.center().y;
    let c: Color32 = if x.current { t.readable(t.iris, t.surface) } else { t.muted };
    parts::icon(p, pos2(r.min.x + 25.0, y), x.icon, 13.0, c);
    let mut end = r.max.x - 18.0;
    if !x.note.is_empty() {
        let at = pos2(end, y);
        end = parts::text(p, at, Align2::RIGHT_CENTER, &x.note, W::MonoMedium, 11.0, t.muted).min.x - 6.0;
    }
    let left = pos2(r.min.x + 40.0, y);
    let (w, c) = if x.current { (W::SemiBold, t.text) } else { (W::Medium, t.subtle.lerp_to_gamma(t.text, 0.5)) };
    parts::cut(p, left, x.name, w, 13.0, c, end - left.x);
    resp
}
