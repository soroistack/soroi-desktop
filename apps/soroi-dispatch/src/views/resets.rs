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
    let cached = f.cached.get(f.row).cloned().unwrap_or_default();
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
        if !cached.offers.is_empty() {
            modal::label(ui, t, "Extra usage now");
            for offer in &cached.offers {
                text(ui, t, offer);
            }
            ui.add_space(12.0);
        }
        match resets {
            None => modal::label(ui, t, "Not checked yet. Dispatch asks claude.ai with the login's own token."),
            Some(_) if grants.is_empty() => modal::label(ui, t, "This login has no resets."),
            Some(r) => {
                modal::label(ui, t, &format!("{} available", r.left));
                ui.spacing_mut().item_spacing.y = 4.0;
                for g in &grants {
                    row(ui, t, g, now);
                }
                ui.spacing_mut().item_spacing.y = 0.0;
            }
        }
        ui.add_space(12.0);
        modal::label(ui, t, "How to use one");
        text(ui, t, "Open Claude Code and run /limit-reset.");
        match &f.message {
            Some(m) => modal::note(ui, t, m),
            None => modal::error(ui, t, None),
        }
        let mut hints = Vec::new();
        if cached.command_on {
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

/// One grant: its name, where it came from and what it refills, and on the right how many are left
/// and when it ends.
fn row(ui: &mut Ui, t: &Theme, g: &Grant, now: i64) {
    let w = ui.available_width() - 28.0;
    let refills = parts::wrapped(ui.painter(), &g.refills(), W::Medium, 12.0, t.subtle, w, 3);
    let (r, _) = modal::frame(ui, t, 62.0 + refills.size().y, false);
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
    let (left, right, top, middle) = (r.min.x + 14.0, r.max.x - 14.0, r.min.y + 18.0, r.min.y + 38.0);
    parts::text(&p, pos2(right, top), Align2::RIGHT_CENTER, &state, W::SemiBold, 12.0, color);
    let name_c = if ready { t.text } else { t.muted };
    parts::text(&p, pos2(left, top), Align2::LEFT_CENTER, g.kind(), W::SemiBold, 13.0, name_c);
    let soon = ready && crate::resets::ends_soon(g.ends_at, now);
    let end_c = if soon { t.readable(t.love, t.surface) } else { t.muted };
    let end = expires(g.ends_at, now);
    let er = parts::text(&p, pos2(right, middle), Align2::RIGHT_CENTER, &end, W::Medium, 12.0, end_c);
    let clip = Rect::from_min_max(r.min, pos2(er.min.x - 16.0, r.max.y));
    let label = p.with_clip_rect(clip);
    parts::text(&label, pos2(left, middle), Align2::LEFT_CENTER, &g.label, W::Medium, 12.0, t.muted);
    p.galley(pos2(left, r.min.y + 51.0), refills, t.subtle);
}

/// "Expires Dec 25, 09:59 · 2 days left".
fn expires(ends_at: i64, now: i64) -> String {
    if ends_at <= 0 {
        return String::new();
    }
    let left = match (ends_at - now + 86_399) / 86_400 {
        ..=1 => "last day".to_string(),
        d => format!("{d} days left"),
    };
    format!("Expires {}  \u{00b7}  {left}", crate::format::date_time(ends_at, now))
}

fn text(ui: &mut Ui, t: &Theme, s: &str) {
    let w = ui.available_width();
    let g = parts::wrapped(ui.painter(), s, W::Medium, 12.5, t.text, w, 5);
    let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y), Sense::hover());
    ui.painter().galley(r.min, g, t.text);
}
