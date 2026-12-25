use eframe::egui::{Align2, CursorIcon, Popup, Rect, RichText, ScrollArea, Sense, TextEdit, Ui, pos2, vec2};

use super::{at, file_row, graph, row_fill};
use crate::app::{App, FileKey, LabelKind};
use crate::format::{count, date_time};
use crate::repo::Commit;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font};

pub const FILE_H: f32 = 28.0;

enum Do {
    Open(FileKey),
    GoTo(String),
    Commit(graph::Do),
    Apply(String),
    Drop(String),
}

/// The selected commit: its message, author, hash and files.
pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(c) = app.selected_commit().cloned() else { return };
    let details = app.details.as_ref().filter(|d| d.0 == c.sha).map(|d| &d.1);
    let open = app.open.as_ref().map(|o| &o.key);
    let reveal = open.is_some() && app.reveal;
    let labels = app.repo.as_ref().and_then(|r| r.labels.get(&c.sha));
    let stash = labels.is_some_and(|l| l.iter().any(|l| l.kind == LabelKind::Stash));
    let mut todo = None;
    let area = ui.max_rect();
    ScrollArea::vertical().id_salt(("detail", &c.sha)).auto_shrink([false, false]).show(ui, |ui| {
        ui.add_space(20.0);
        let w = area.width() - 40.0;
        let subject = if stash { super::sidebar::stash_name(&c.subject) } else { &c.subject };
        let more = Rect::from_center_size(pos2(area.max.x - 28.0, ui.cursor().min.y + 11.0), vec2(28.0, 28.0));
        text(ui, t, subject, W::Bold, 16.0, w - 32.0, false);
        if let Some(Ok(d)) = details
            && !d.body.is_empty()
        {
            ui.add_space(8.0);
            text(ui, t, &d.body, W::Regular, 13.0, w, true);
        }
        ui.add_space(14.0);
        facts(ui, t, &c, details.and_then(|d| d.as_ref().ok()).map_or("", |d| &d.committer), &mut todo);
        if let Some(r) = &app.repo {
            let resp = at(ui, more, "more", |ui| parts::icon_button(ui, t, Icon::More, 28.0));
            let mut picked = None;
            Popup::menu(&resp).show(|ui| graph::menu(ui, r, &c.sha, &mut picked));
            if let Some(d) = picked {
                todo = Some(Do::Commit(d));
            }
        }
        ui.add_space(6.0);
        if stash {
            let (r, _) = ui.allocate_exact_size(vec2(area.width(), 40.0), Sense::hover());
            at(ui, r.shrink2(vec2(20.0, 5.0)), "stash", |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let apply = parts::button(ui, t, "Apply and drop", Btn::Primary, None, None);
                    if apply.on_hover_text("Stays when it does not fit").clicked() {
                        todo = Some(Do::Apply(c.sha.clone()));
                    }
                    if parts::button(ui, t, "Drop", Btn::Secondary, None, None).clicked() {
                        todo = Some(Do::Drop(c.sha.clone()));
                    }
                });
            });
        }
        ui.add_space(10.0);
        let d = match details {
            None => return,
            Some(Err(e)) => return text(ui, t, e, W::Medium, 12.5, w, true),
            Some(Ok(d)) => d,
        };
        let title = match d.files.len() {
            0 => "No files changed".into(),
            n if c.parents.len() > 1 && !stash => format!("{} from the merge", count(n, "file")),
            n => count(n, "changed file"),
        };
        let (r, _) = ui.allocate_exact_size(vec2(area.width(), 26.0), Sense::hover());
        let left = pos2(r.min.x + 20.0, r.center().y);
        parts::text(ui.painter(), left, Align2::LEFT_CENTER, &title, W::SemiBold, 12.0, t.subtle);
        ui.add_space(2.0);
        // Room for every row at once. Only the rows in view are drawn, because a commit can have thousands.
        let h = d.files.len() as f32 * FILE_H;
        let (list, _) = ui.allocate_exact_size(vec2(area.width(), h), Sense::hover());
        let clip = ui.clip_rect();
        let place = |y: f32| ((y - list.min.y) / FILE_H).max(0.0);
        let first = place(clip.min.y).floor() as usize;
        let last = (place(clip.max.y).ceil() as usize).min(d.files.len());
        let row = |i: usize| {
            let min = pos2(list.min.x + 8.0, list.min.y + i as f32 * FILE_H);
            Rect::from_min_size(min, vec2(list.width() - 16.0, FILE_H))
        };
        let on = open.and_then(|k| d.files.iter().position(|f| matches!(k, FileKey::Commit(o) if o == f)));
        if let Some(i) = on.filter(|_| reveal) {
            ui.scroll_to_rect(row(i).expand2(vec2(0.0, FILE_H)), None);
        }
        for i in first..last {
            let f = &d.files[i];
            let resp = ui.interact(row(i), ui.scope_id().with(("file", i)), Sense::click());
            row_fill(ui, t, row(i).shrink2(vec2(0.0, 0.5)), &resp, on == Some(i));
            file_row(ui, t, row(i), &f.path, f.orig.as_deref(), f.kind, f.lines, 0.0);
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                todo = Some(Do::Open(FileKey::Commit(f.clone())));
            }
        }
        ui.add_space(16.0);
    });
    if reveal {
        app.reveal = false;
    }
    match todo {
        Some(Do::Open(k)) => app.open_file(k),
        Some(Do::GoTo(sha)) => app.go_to(&sha),
        Some(Do::Apply(sha)) => app.run(crate::actions::Act::Apply { sha, drop: true }),
        Some(Do::Drop(sha)) => app.ask_drop(&sha),
        Some(Do::Commit(d)) => graph::run(ui, app, d),
        None => {}
    }
}

/// Wrapped text the person can select and copy.
fn text(ui: &mut Ui, t: &Theme, s: &str, w: W, size: f32, width: f32, soft: bool) {
    let c = if soft { t.subtle.lerp_to_gamma(t.text, 0.4) } else { t.text };
    ui.horizontal(|ui| {
        ui.add_space(20.0);
        let mut s = s;
        ui.add(
            TextEdit::multiline(&mut s)
                .frame(eframe::egui::Frame::NONE)
                .margin(eframe::egui::Margin::ZERO)
                .font(font(w, size))
                .text_color(c)
                .desired_rows(1)
                .desired_width(width),
        );
    });
}

fn facts(ui: &mut Ui, t: &Theme, c: &Commit, committer: &str, todo: &mut Option<Do>) {
    let who = |ui: &mut Ui, name: &str, value: &str, hover: &str| {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
        let p = ui.painter();
        let y = r.center().y;
        parts::text(p, pos2(r.min.x + 20.0, y), Align2::LEFT_CENTER, name, W::Medium, 12.0, t.muted);
        let x = r.min.x + 88.0;
        parts::cut(p, pos2(x, y), value, W::Medium, 12.5, t.text, r.max.x - x - 20.0);
        if !hover.is_empty() {
            resp.on_hover_text(RichText::new(hover));
        }
    };
    who(ui, "Author", &c.author, &c.email);
    if !committer.is_empty() && committer != c.author {
        who(ui, "Committer", committer, "");
    }
    who(ui, "Date", &date_time(c.time), "");

    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    let y = r.center().y;
    parts::text(ui.painter(), pos2(r.min.x + 20.0, y), Align2::LEFT_CENTER, "Hash", W::Medium, 12.0, t.muted);
    if link(ui, t, pos2(r.min.x + 88.0, y), &c.sha[..10], "Copy the whole hash").1 {
        *todo = Some(Do::Commit(graph::Do::Copy(c.sha.clone())));
    }
    if !c.parents.is_empty() {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
        let y = r.center().y;
        let name = if c.parents.len() > 1 { "Parents" } else { "Parent" };
        parts::text(ui.painter(), pos2(r.min.x + 20.0, y), Align2::LEFT_CENTER, name, W::Medium, 12.0, t.muted);
        let mut x = r.min.x + 88.0;
        for p in c.parents.iter().take(4) {
            let (end, hit) = link(ui, t, pos2(x, y), &p[..7], "Go to this commit");
            if hit {
                *todo = Some(Do::GoTo(p.clone()));
            }
            x = end + 10.0;
        }
    }
}

/// A hash to click. Returns its right edge and whether it was clicked.
fn link(ui: &mut Ui, t: &Theme, left: eframe::egui::Pos2, s: &str, tip: &str) -> (f32, bool) {
    let size = parts::text_size(ui.painter(), s, W::Mono, 12.5);
    let r = Rect::from_min_size(left - vec2(0.0, 10.0), vec2(size.x, 20.0));
    let resp =
        ui.interact(r, ui.scope_id().with(("link", s)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let k = crate::theme::motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let c = t.readable(t.iris, t.surface).lerp_to_gamma(t.text, k);
    parts::text(ui.painter(), left, Align2::LEFT_CENTER, s, W::Mono, 12.5, c);
    (r.max.x, resp.on_hover_text(tip).clicked())
}
