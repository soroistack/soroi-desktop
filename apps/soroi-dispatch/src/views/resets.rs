use eframe::egui::{self, Align2, Color32, Rect, Sense, Ui, pos2, vec2};

use super::modal;
use crate::app::App;
use crate::resets::Grant;
use crate::theme::parts;
use crate::theme::{Theme, W};

pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let now = crate::format::now();
    let several = app.accounts.len() > 1;
    let Some(f) = &mut app.resets_form else { return };
    let Some(a) = app.accounts.get(f.row) else { return };
    let on = f.command_on.get(f.row).copied().unwrap_or(false);
    let resets = app.resets.get(&a.name);
    // Used grants stay listed until they end, so you see what you had.
    let mut grants: Vec<&Grant> =
        resets.map(|r| r.grants.iter().filter(|g| g.ends_at == 0 || g.ends_at > now).collect()).unwrap_or_default();
    grants.sort_by_key(|g| (!(g.usable_now && g.left > 0), g.ends_at));
    let mut clicked = None;
    modal::show(ctx, t, "resets", 640.0, |ui| {
        let who = if a.email.is_empty() { String::new() } else { format!("  \u{00b7}  {}", a.email) };
        let note = format!("{}{who}  \u{00b7}  from claude.ai, checked every 5 minutes", a.shown());
        modal::heading(ui, t, "Limit resets", &note);
        if several {
            let names: Vec<(usize, &str)> = app.accounts.iter().enumerate().map(|(i, a)| (i, a.shown())).collect();
            if let Some(i) = tabs(ui, t, &names, f.row) {
                clicked = Some(i);
            }
            ui.add_space(10.0);
        }
        match resets {
            None => modal::label(ui, t, "Not checked yet. Dispatch asks claude.ai with the login's own token."),
            Some(_) if grants.is_empty() => modal::label(ui, t, "This login has no resets."),
            Some(_) => {
                ui.spacing_mut().item_spacing.y = 4.0;
                for g in &grants {
                    row(ui, t, g, now);
                }
                ui.spacing_mut().item_spacing.y = 0.0;
            }
        }
        ui.add_space(12.0);
        modal::label(ui, t, "How to use one");
        let how = if on {
            "Press Enter. Dispatch opens Claude Code's /limit-reset for this login in a terminal. It lists these \
             resets, you pick one, and it asks again before it uses it."
        } else {
            "Claude Code uses resets with /limit-reset, but claude.ai has turned that command off for this \
             login for now. Claude Code says \"Unknown command\" and hides the resets. Until claude.ai turns it \
             back on, Dispatch can only show them. Then Enter here opens it in a terminal."
        };
        text(ui, t, how);
        match &f.message {
            Some(m) => modal::note(ui, t, m),
            None => modal::error(ui, t, None),
        }
        let mut hints = Vec::new();
        if on {
            hints.push(("Enter", "Use one in Claude Code"));
        }
        if several {
            hints.push(("Tab", "Other login"));
        }
        hints.push(("Esc", "Close"));
        modal::hints(ui, t, &hints);
    });
    if let Some(i) = clicked {
        f.row = i;
        f.message = None;
    }
}

/// The logins side by side. Returns the one clicked.
fn tabs(ui: &mut Ui, t: &Theme, names: &[(usize, &str)], current: usize) -> Option<usize> {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    let p = ui.painter().with_clip_rect(r);
    let mut x = r.min.x;
    let mut clicked = None;
    for &(i, name) in names {
        let size = parts::text_size(&p, name, W::SemiBold, 13.0);
        let tab = Rect::from_min_size(pos2(x, r.min.y), vec2(size.x + 24.0, r.height()));
        let on = i == current;
        let fill = if on { t.surface.lerp_to_gamma(t.iris, 0.12) } else { t.base.lerp_to_gamma(t.surface, 0.6) };
        p.rect_filled(tab, 8, fill);
        let c = if on { t.text } else { t.muted };
        parts::text(&p, tab.center(), Align2::CENTER_CENTER, name, W::SemiBold, 13.0, c);
        if ui.interact(tab, egui::Id::unique(("dispatch-reset-login", i)), Sense::click()).clicked() {
            clicked = Some(i);
        }
        x = tab.max.x + 6.0;
    }
    clicked
}

/// One grant: its name and what it refills, and on the right how many are left and until when.
fn row(ui: &mut Ui, t: &Theme, g: &Grant, now: i64) {
    let (r, _) = modal::frame(ui, t, 52.0, false);
    let p = ui.painter().with_clip_rect(r.shrink(1.0));
    let ready = g.usable_now && g.left > 0;
    let (state, color): (String, Color32) = if ready {
        (format!("{} of {} left", g.left, g.total.max(g.left)), t.readable(t.gold, t.surface))
    } else if g.left == 0 {
        ("used".into(), t.muted)
    } else if g.starts_at > now {
        (format!("from {}", crate::format::date(g.starts_at)), t.muted)
    } else {
        ("not usable now".into(), t.muted)
    };
    let (top, bottom) = (r.min.y + 17.0, r.max.y - 16.0);
    let sr = parts::text(&p, pos2(r.max.x - 12.0, top), Align2::RIGHT_CENTER, &state, W::SemiBold, 12.0, color);
    let (until, soon) = until(g.ends_at, now);
    let ur = parts::text(
        &p,
        pos2(r.max.x - 12.0, bottom),
        Align2::RIGHT_CENTER,
        &until,
        W::Medium,
        12.0,
        if ready && soon { t.readable(t.love, t.surface) } else { t.muted },
    );
    let left_clip = |right: f32| Rect::from_min_max(r.min, pos2(right - 16.0, r.max.y));
    let name_c = if ready { t.text } else { t.muted };
    parts::text(
        &p.with_clip_rect(left_clip(sr.min.x)),
        pos2(r.min.x + 14.0, top),
        Align2::LEFT_CENTER,
        &g.label,
        W::SemiBold,
        13.0,
        name_c,
    );
    parts::text(
        &p.with_clip_rect(left_clip(ur.min.x)),
        pos2(r.min.x + 14.0, bottom),
        Align2::LEFT_CENTER,
        &g.refills(),
        W::Medium,
        12.0,
        t.muted,
    );
}

/// "use by Dec 10 · 3 days left". True when under 4 days are left.
fn until(ends_at: i64, now: i64) -> (String, bool) {
    if ends_at <= 0 {
        return (String::new(), false);
    }
    // A grant that ends at midnight reads as the day before: the last day you can use it.
    let by = crate::format::date(ends_at - 1);
    let days = (ends_at - now + 86_399) / 86_400;
    let left = match days {
        ..=1 => "last day".to_string(),
        d => format!("{d} days left"),
    };
    (format!("use by {by}  \u{00b7}  {left}"), days < 4)
}

fn text(ui: &mut Ui, t: &Theme, s: &str) {
    let w = ui.available_width();
    let g = parts::wrapped(ui.painter(), s, W::Medium, 12.5, t.text, w, 5);
    let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y), Sense::hover());
    ui.painter().galley(r.min, g, t.text);
}
