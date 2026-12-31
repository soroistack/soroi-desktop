//! The dialogs: a shaded backdrop, a floating panel and its fields. Each one takes its own keys.

use std::path::PathBuf;

use eframe::egui::{
    self, Align, Align2, CornerRadius, CursorIcon, Id, Key, Layout, Margin, Modifiers, Order, RichText, ScrollArea,
    Sense, Ui, pos2, vec2,
};

use super::{field, row_fill};
use crate::actions::Act;
use crate::app::App;
use crate::ask::{Choice, Modal, PickFor};
use crate::format::split_path;
use crate::keys::GROUPS;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font};

pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    // The dialog is out of the app while it draws, so its buttons can change the app.
    let Some(mut modal) = app.modal.take() else { return };
    let press = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
    if press(Key::Escape) {
        return;
    }
    let mut keep = true;
    let width = match &modal {
        Modal::Keys => 760.0,
        Modal::Error { .. } => 560.0,
        _ => 460.0,
    };
    let outside = panel(ctx, t, width, |ui| {
        keep = match &mut modal {
            Modal::Confirm { title, text, choices } => confirm(ui, t, app, title, text, choices),
            Modal::Error { title, text } => error(ui, t, title, text) && !press(Key::Enter),
            Modal::NewBranch { name, at, at_label, switch } => new_branch(ui, t, app, name, at, at_label, switch),
            Modal::Stash { message, untracked } => stash(ui, t, app, message, untracked),
            Modal::Pick { what, query, at } => pick(ui, t, app, *what, query, at),
            Modal::Open { path } => open(ui, t, app, path),
            Modal::Keys => {
                keys(ui, t);
                !press(Key::Questionmark) && !press(Key::F1)
            }
        };
    });
    // A new dialog may have opened from this one.
    if keep && !outside && app.modal.is_none() {
        app.modal = Some(modal);
    }
}

/// Returns true when the person clicked next to the panel.
fn panel(ctx: &egui::Context, t: &Theme, width: f32, add: impl FnOnce(&mut Ui)) -> bool {
    let screen = ctx.content_rect();
    let shade = egui::Area::new(Id::unique("modal-shade")).order(Order::Middle).fixed_pos(screen.min);
    let outside = shade.show(ctx, |ui| {
        let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
        ui.painter().rect_filled(r, CornerRadius::ZERO, t.shade(120));
        resp.clicked()
    });
    let width = width.min(screen.width() - 80.0);
    egui::Area::new(Id::unique("modal")).order(Order::Foreground).anchor(Align2::CENTER_CENTER, vec2(0.0, -30.0)).show(
        ctx,
        |ui| {
            parts::float_frame(t).inner_margin(Margin::same(22)).show(ui, |ui| {
                ui.set_width(width);
                // Without it a list can only get as high as the last dialog was.
                ui.set_max_height(screen.height() - 140.0);
                ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                add(ui);
            });
        },
    );
    outside.inner
}

fn heading(ui: &mut Ui, t: &Theme, title: &str) {
    let g = parts::wrapped(ui.painter(), title, W::Bold, 16.0, t.text, ui.available_width(), 3);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y), Sense::hover());
    ui.painter().galley(r.min, g, t.text);
    ui.add_space(10.0);
}

fn words(ui: &mut Ui, t: &Theme, text: &str) {
    let c = t.subtle.lerp_to_gamma(t.text, 0.35);
    let g = parts::wrapped(ui.painter(), text, W::Medium, 13.0, c, ui.available_width(), 16);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y), Sense::hover());
    ui.painter().galley(r.min, g, c);
}

/// Buttons from the right edge, first one rightmost.
fn buttons(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.add_space(20.0);
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 30.0), Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        add(ui);
    });
}

fn confirm(ui: &mut Ui, t: &Theme, app: &mut App, title: &str, text: &str, choices: &[Choice]) -> bool {
    heading(ui, t, title);
    words(ui, t, text);
    let mut picked = choices.iter().find(|c| ui.input_mut(|i| i.consume_key(Modifiers::NONE, c.key)));
    let mut keep = true;
    buttons(ui, |ui| {
        for c in choices {
            let hint = if c.key == Key::Enter { "Enter" } else { c.key.name() };
            if parts::button(ui, t, &c.label, c.kind, None, Some(hint)).clicked() {
                picked = Some(c);
            }
        }
        keep = !parts::button(ui, t, "Cancel", Btn::Secondary, None, Some("Esc")).clicked();
    });
    if let Some(c) = picked {
        app.choose(c.then.clone());
        return false;
    }
    keep
}

fn error(ui: &mut Ui, t: &Theme, title: &str, text: &str) -> bool {
    heading(ui, t, title);
    let g = parts::wrapped(ui.painter(), text, W::Mono, 12.0, t.text, ui.available_width() - 28.0, 400);
    let h = (g.size().y + 24.0).min(320.0).min(ui.available_height() - 50.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    ui.painter().rect_filled(r, CornerRadius::same(8), t.base);
    super::at(ui, r.shrink2(vec2(14.0, 12.0)), "error", |ui| {
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
            ui.painter().galley(r.min, g, t.text);
        });
    });
    let mut keep = true;
    buttons(ui, |ui| {
        keep = !parts::button(ui, t, "Close", Btn::Primary, None, Some("Enter")).clicked();
        if parts::button(ui, t, "Copy", Btn::Secondary, None, None).clicked() {
            ui.ctx().copy_text(text.to_string());
        }
    });
    keep
}

/// A field that has the focus as long as the dialog is open.
fn input(ui: &mut Ui, t: &Theme, id: &str, text: &mut String, hint: &str, ic: Option<Icon>) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
    let resp = field(ui, t, r, Id::unique(id), text, hint, ic);
    if !resp.has_focus() {
        resp.request_focus();
    }
    resp.changed()
}

#[allow(clippy::too_many_arguments)]
fn new_branch(
    ui: &mut Ui,
    t: &Theme,
    app: &mut App,
    name: &mut String,
    at: &str,
    at_label: &str,
    switch: &mut bool,
) -> bool {
    let enter = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    heading(ui, t, &format!("New branch at {at_label}"));
    if input(ui, t, "new-branch", name, "Name", Some(Icon::Branch)) {
        // Git takes no spaces in a name.
        *name = name.replace(' ', "-");
    }
    ui.add_space(10.0);
    if parts::check(ui, t, *switch, "Check it out") {
        *switch = !*switch;
    }
    let taken = app.repo.as_ref().is_some_and(|r| r.state.locals.iter().any(|b| b.name == *name));
    if taken {
        ui.add_space(6.0);
        words(ui, t, "There is a branch with this name already.");
    }
    let ready = !name.is_empty() && !taken;
    let mut go = enter;
    let mut keep = true;
    buttons(ui, |ui| {
        ui.add_enabled_ui(ready, |ui| {
            go |= parts::button(ui, t, "Create", Btn::Primary, None, Some("Enter")).clicked();
        });
        keep = !parts::button(ui, t, "Cancel", Btn::Secondary, None, Some("Esc")).clicked();
    });
    if go && ready {
        app.run(Act::NewBranch { name: name.clone(), at: at.into(), switch: *switch });
        return false;
    }
    keep
}

fn stash(ui: &mut Ui, t: &Theme, app: &mut App, message: &mut String, untracked: &mut bool) -> bool {
    let enter = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    heading(ui, t, "Stash the changes");
    words(ui, t, "Puts the uncommitted changes aside. They wait in the sidebar until you apply them.");
    ui.add_space(12.0);
    input(ui, t, "stash", message, "What it is, if you like", Some(Icon::Stash));
    ui.add_space(10.0);
    if parts::check(ui, t, *untracked, "New files too") {
        *untracked = !*untracked;
    }
    let mut go = enter;
    let mut keep = true;
    buttons(ui, |ui| {
        go |= parts::button(ui, t, "Stash", Btn::Primary, None, Some("Enter")).clicked();
        keep = !parts::button(ui, t, "Cancel", Btn::Secondary, None, Some("Esc")).clicked();
    });
    if go {
        app.run(Act::Stash { message: message.clone(), untracked: *untracked });
        return false;
    }
    keep
}

/// Up and down keys for a list under a field.
fn list_keys(ui: &Ui, at: &mut usize, n: usize) -> bool {
    let press = |k: Key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
    let (down, up) = (press(Key::ArrowDown), press(Key::ArrowUp));
    if down {
        *at += 1;
    } else if up {
        *at = at.saturating_sub(1);
    }
    *at = (*at).min(n.saturating_sub(1));
    down || up
}

fn pick(ui: &mut Ui, t: &Theme, app: &mut App, what: PickFor, query: &mut String, sel: &mut usize) -> bool {
    let on = app.repo.as_ref().and_then(|r| r.state.branch.clone()).unwrap_or_default();
    let title = match what {
        PickFor::Checkout => "Check out a branch".to_string(),
        PickFor::Merge => format!("Merge into {on}"),
        PickFor::Rebase => format!("Rebase {on} onto"),
    };
    heading(ui, t, &title);
    let enter = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    let all = app.branch_choices(what);
    let low = query.to_lowercase();
    let list: Vec<&String> =
        all.iter().filter(|n| low.split_whitespace().all(|w| n.to_lowercase().contains(w))).collect();
    let mut moved = list_keys(ui, sel, list.len());
    if input(ui, t, "pick", query, "Find a branch", Some(Icon::Search)) {
        *sel = 0;
        moved = true;
    }
    ui.add_space(8.0);
    let mut hit = list.get(*sel).filter(|_| enter).map(|n| n.to_string());
    let w = ui.available_width();
    let remotes = app.repo.as_ref().map(|r| r.state.remotes.iter().map(|b| b.name.clone()).collect::<Vec<_>>());
    let remotes = remotes.unwrap_or_default();
    // Appears scrolled to the branch of the selected commit.
    let first = ui.data_mut(|d| !std::mem::replace(d.get_temp_mut_or_default::<bool>(Id::unique("pick-open")), true));
    ScrollArea::vertical().max_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
        for (i, name) in list.iter().enumerate() {
            let (r, resp) = ui.allocate_exact_size(vec2(w, 32.0), Sense::click());
            if i == *sel && (moved || first) {
                ui.scroll_to_rect(r, None);
            }
            row_fill(ui, t, r, &resp, i == *sel);
            let ic = if remotes.contains(name) { Icon::Cloud } else { Icon::Branch };
            let c = if i == *sel { t.iris } else { t.muted };
            parts::icon(ui.painter(), pos2(r.min.x + 17.0, r.center().y), ic, 13.0, c);
            let left = pos2(r.min.x + 33.0, r.center().y);
            parts::cut(ui.painter(), left, name, W::Medium, 13.0, t.text, w - 45.0);
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                hit = Some(name.to_string());
            }
        }
        if list.is_empty() {
            let (r, _) = ui.allocate_exact_size(vec2(w, 32.0), Sense::hover());
            let line = "No branch has this in its name";
            parts::text(ui.painter(), r.center(), Align2::CENTER_CENTER, line, W::Medium, 13.0, t.muted);
        }
    });
    if let Some(name) = hit {
        app.picked(what, &name);
        return false;
    }
    true
}

/// The repositories opened before that match `query`. Returns the one that was clicked.
pub fn recent(ui: &mut Ui, t: &Theme, app: &App, query: &str) -> Option<PathBuf> {
    let mut hit = None;
    let w = ui.available_width();
    for (i, p) in recent_paths(app, query).iter().enumerate() {
        let (r, resp) = ui.allocate_exact_size(vec2(w, 34.0), Sense::click());
        row_fill(ui, t, r, &resp, i == 0 && !query.is_empty());
        let s = p.display().to_string();
        let (name, dir) = split_path(&s);
        parts::icon(ui.painter(), pos2(r.min.x + 17.0, r.center().y), Icon::Folder, 14.0, t.muted);
        let left = pos2(r.min.x + 34.0, r.center().y);
        let nr = parts::cut(ui.painter(), left, name, W::SemiBold, 13.0, t.text, w * 0.5);
        let room = r.max.x - nr.max.x - 20.0;
        parts::cut(ui.painter(), pos2(nr.max.x + 9.0, left.y), dir, W::Medium, 12.0, t.muted, room);
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            hit = Some(p.clone());
        }
    }
    hit
}

fn recent_paths(app: &App, query: &str) -> Vec<PathBuf> {
    let q = query.trim().to_lowercase();
    let here = app.repo.as_ref().map(|r| &r.git.root);
    let fits = |p: &&PathBuf| Some(*p) != here && p.display().to_string().to_lowercase().contains(&q);
    app.settings.recent.iter().filter(fits).cloned().collect()
}

fn open(ui: &mut Ui, t: &Theme, app: &mut App, path: &mut String) -> bool {
    let enter = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    heading(ui, t, "Open a repository");
    input(ui, t, "open", path, "Folder, or part of a name below", Some(Icon::Folder));
    ui.add_space(8.0);
    let list = ScrollArea::vertical().max_height(ui.available_height() - 50.0).auto_shrink([false, true]);
    let mut hit = list.show(ui, |ui| recent(ui, t, app, path)).inner;
    if enter && !path.trim().is_empty() {
        let typed = path.trim();
        let full = match (typed.strip_prefix("~/"), dirs::home_dir()) {
            (Some(rest), Some(home)) => home.join(rest),
            _ => PathBuf::from(typed),
        };
        hit = if full.is_absolute() { Some(full) } else { recent_paths(app, typed).into_iter().next() };
    }
    let mut browse = false;
    let mut keep = true;
    buttons(ui, |ui| {
        browse = parts::button(ui, t, "Pick a folder", Btn::Primary, Some(Icon::Folder), None).clicked();
        keep = !parts::button(ui, t, "Cancel", Btn::Secondary, None, Some("Esc")).clicked();
    });
    if browse {
        app.pick_folder();
    }
    if let Some(p) = hit {
        app.open_repo(&p);
        return false;
    }
    keep && !browse
}

fn keys(ui: &mut Ui, t: &Theme) {
    ui.label(RichText::new("Keys").font(font(W::Bold, 16.0)).color(t.text));
    ui.add_space(6.0);
    let w = ui.available_width();
    let columns: &[&[usize]] = if w < 600.0 { &[&[0, 1, 2, 3]] } else { &[&[0, 3], &[1, 2]] };
    let gap = 30.0;
    let col = (w + gap) / columns.len() as f32 - gap;
    let height = |g: &[usize]| g.iter().map(|&i| 38.0 + GROUPS[i].1.len() as f32 * 23.0).sum::<f32>();
    ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
        let h = columns.iter().map(|g| height(g)).fold(0.0, f32::max);
        let (body, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
        let p = ui.painter();
        for (i, groups) in columns.iter().enumerate() {
            let x = body.min.x + i as f32 * (col + gap);
            let mut y = body.min.y;
            for &g in *groups {
                let (name, keys) = GROUPS[g];
                parts::text(p, pos2(x, y + 24.0), Align2::LEFT_CENTER, name, W::Bold, 12.0, t.subtle);
                y += 38.0;
                for (k, what) in keys {
                    let c = y + 11.0;
                    let ink = t.readable(t.iris, t.overlay);
                    parts::text(p, pos2(x, c), Align2::LEFT_CENTER, k, W::MonoMedium, 11.5, ink);
                    parts::cut(p, pos2(x + 112.0, c), what, W::Medium, 12.5, t.text, col - 112.0);
                    y += 23.0;
                }
            }
        }
    });
}
