use eframe::egui::{self, Align2, Color32, Id, Rect, ScrollArea, Ui, pos2};

use super::modal;
use crate::app::App;
use crate::mcp::Server;
use crate::theme::parts;
use crate::theme::{Theme, W};

pub fn add_id() -> Id {
    Id::unique("dispatch-mcp-add")
}

/// The state word on the right of a row and its color.
fn state(t: &Theme, s: &Server, signing_in: bool, reconnecting: bool) -> (String, Color32) {
    if signing_in {
        return ("finish sign-in in the browser".into(), t.gold);
    }
    if reconnecting {
        return ("reconnecting".into(), t.muted);
    }
    match s.status.as_str() {
        "connected" => (crate::format::count(s.tools, "tool"), t.foam),
        "pending" => ("connecting".into(), t.muted),
        "needs-auth" => ("needs sign-in".into(), t.gold),
        "failed" => ("failed".into(), t.love),
        "disabled" => ("off".into(), t.muted),
        other => (other.to_string(), t.muted),
    }
}

/// The keys for the selected server.
pub fn hints(s: Option<&Server>, several: bool, adding: bool) -> Vec<(&'static str, &'static str)> {
    if adding {
        return vec![("Enter", "Add"), ("Esc", "Cancel")];
    }
    let mut v = Vec::new();
    if let Some(s) = s {
        match s.status.as_str() {
            "needs-auth" => v.push(("Enter", "Sign in")),
            "disabled" => {}
            _ => v.push(("Enter", "Reconnect")),
        }
        v.push(("Space", if s.disabled() { "Turn on" } else { "Turn off" }));
        if s.signs_out() {
            v.push(("i", "Sign in"));
            v.push(("o", "Sign out"));
        }
        if s.removable() {
            v.push(("Del", "Remove"));
        }
    }
    v.push(("a", "Add"));
    if several {
        v.push(("Tab", "Other login"));
    }
    v.push(("Esc", "Close"));
    v
}

pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let several = app.accounts.len() > 1;
    let shown = |name: &str| app.accounts.iter().find(|a| a.name == name).map_or(name, |a| a.shown()).to_string();
    let Some(m) = &app.mcp else { return };
    let servers = m.servers();
    let loaded = m.loaded() || !servers.is_empty();
    let exited = m.exited();
    let login = shown(&m.account);
    let folder = crate::format::tilde(&m.folder);
    let flags: Vec<(bool, bool)> = servers.iter().map(|s| (m.signing_in(&s.name), m.reconnecting(&s.name))).collect();
    let Some(f) = &mut app.mcp_form else { return };
    // The list is empty while a new process starts. Keep the row for when it comes back.
    if let Some(i) = f.select.as_ref().and_then(|n| servers.iter().position(|s| s.name == *n)) {
        f.row = i;
        f.scroll = true;
        f.select = None;
    } else if !servers.is_empty() {
        f.row = f.row.min(servers.len() - 1);
    }
    let mut clicked = None;
    modal::show(ctx, t, "mcp", 680.0, |ui| {
        let note =
            format!("{login}  \u{00b7}  {folder}  \u{00b7}  the same list as /mcp in Claude Code. New turns use it.");
        modal::heading(ui, t, "MCP servers", &note);
        if exited && servers.is_empty() {
            modal::label(ui, t, "Claude Code ended before it listed the servers. Check the program in Settings.");
        } else if !loaded {
            modal::label(ui, t, "Asking Claude Code\u{2026}");
        } else if servers.is_empty() {
            modal::label(ui, t, "No MCP servers yet. Press a to add one.");
        }
        let max = (ctx.content_rect().height() - 330.0).clamp(120.0, 440.0);
        ScrollArea::vertical().id_salt("mcp-list").max_height(max).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            for (i, s) in servers.iter().enumerate() {
                let on = f.row == i;
                if row(ui, t, s, on, flags[i]) {
                    clicked = Some(i);
                }
                if on && std::mem::take(&mut f.scroll) {
                    ui.scroll_to_cursor(None);
                }
            }
        });
        let selected = servers.get(f.row);
        let detail = selected.filter(|s| !s.error.is_empty()).map(|s| format!("{}: {}", s.name, s.error));
        if let Some(adding) = &mut f.adding {
            ui.add_space(10.0);
            modal::label(ui, t, "Add a server to this login: a name, then a URL or a command");
            let hint = "linear https://mcp.linear.app/mcp   or   files npx -y @scope/server";
            let focus = std::mem::take(&mut f.focus);
            modal::line(ui, t, add_id(), adding, hint, true, focus);
        }
        match f.message.as_ref() {
            Some(n) if !n.error => modal::note(ui, t, &n.text),
            Some(n) => modal::error(ui, t, Some(&n.text)),
            None => modal::error(ui, t, detail.as_deref()),
        }
        modal::hints(ui, t, &hints(selected, several, f.adding.is_some()));
    });
    if let Some(i) = clicked {
        f.row = i;
    }
}

/// One server: state dot, name, where it runs, and its state on the right. Returns true when clicked.
fn row(ui: &mut Ui, t: &Theme, s: &Server, on: bool, (signing_in, reconnecting): (bool, bool)) -> bool {
    let (r, resp) = modal::frame(ui, t, 38.0, on);
    let p = ui.painter().with_clip_rect(r.shrink(1.0));
    let (word, color) = state(t, s, signing_in, reconnecting);
    let y = r.center().y;
    p.circle_filled(pos2(r.min.x + 16.0, y), 4.0, color);
    let name_c = if s.disabled() { t.muted } else { t.text };
    let nr = parts::text(&p, pos2(r.min.x + 30.0, y), Align2::LEFT_CENTER, &s.name, W::SemiBold, 13.0, name_c);
    let wr = parts::text(
        &p,
        pos2(r.max.x - 12.0, y),
        Align2::RIGHT_CENTER,
        &word,
        W::Medium,
        12.0,
        t.readable(color, t.surface),
    );
    let mut note = s.target.clone();
    if !matches!(s.scope.as_str(), "" | "user" | "claudeai") {
        let scope = if s.scope == "dynamic" { "plugin" } else { s.scope.as_str() };
        note = format!("{note}  \u{00b7}  {scope}");
    }
    let clip = Rect::from_min_max(pos2(nr.max.x + 12.0, r.min.y), pos2(wr.min.x - 12.0, r.max.y));
    parts::text(
        &p.with_clip_rect(clip),
        pos2(nr.max.x + 12.0, y),
        Align2::LEFT_CENTER,
        &note,
        W::Medium,
        12.0,
        t.muted,
    );
    resp.clicked()
}
