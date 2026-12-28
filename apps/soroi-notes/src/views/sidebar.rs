use eframe::egui::{self, Align2, CornerRadius, CursorIcon, Id, Rect, Sense, Ui, pos2, vec2};

use crate::app::Notes;
use crate::format;
use crate::plan::{self, Plan};
use crate::theme::{Theme, W, motion, parts};
use crate::views::{Action, kbd, mod_key};

pub const WIDTH: f32 = 268.0;

/// The window has no room for the sidebar next to the page, so it shows one of them at a time.
pub fn folded(ctx: &egui::Context) -> bool {
    ctx.content_rect().width() < 720.0
}

fn row(ui: &mut Ui, t: &Theme, icon: parts::Icon, label: &str, keys: &str) -> egui::Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 32.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let p = ui.painter();
    p.rect_filled(
        rect,
        CornerRadius::same(8),
        t.hl_low.gamma_multiply(0.4 + 0.6 * hover).lerp_to_gamma(t.overlay, hover * 0.5),
    );
    let c = t.subtle.lerp_to_gamma(t.text, hover);
    parts::icon(p, pos2(rect.min.x + 18.0, rect.center().y), icon, 14.0, c);
    parts::text(
        p,
        pos2(rect.min.x + 34.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        W::Medium,
        13.0,
        c,
    );
    kbd(ui, t, pos2(rect.max.x - 8.0, rect.center().y), keys);
    resp
}

/// The planned pages that show before "more".
const PLANNED: usize = 6;

/// Open tasks and coming events, the earliest first. Tasks without a date come last.
fn planned(ui: &mut Ui, t: &Theme, n: &Notes, actions: &mut Vec<Action>) {
    let now = plan::now();
    let mut list: Vec<_> = n.pages.iter().filter(|p| p.plan.planned(now)).collect();
    if list.is_empty() {
        return;
    }
    list.sort_by_key(|p| (p.plan.when.is_none(), p.plan.when.map(|w| w.start())));
    let w = ui.available_width();
    let heading = |ui: &mut Ui, text: &str| {
        let (r, _) = ui.allocate_exact_size(vec2(w, 20.0), Sense::hover());
        parts::text(
            ui.painter(),
            r.left_center() + vec2(6.0, 0.0),
            Align2::LEFT_CENTER,
            text,
            W::SemiBold,
            11.5,
            t.muted,
        );
    };
    heading(ui, "Planned");
    ui.spacing_mut().item_spacing.y = 2.0;
    let open_id = n.open.as_ref().map(|o| o.id.as_str());
    let max = if n.all_planned || list.len() == PLANNED + 1 {
        list.len()
    } else {
        PLANNED
    };
    // Every planned page at once scrolls, so the page list keeps its room.
    let height = (ui.available_height() - 260.0).max(120.0);
    egui::ScrollArea::vertical()
        .id_salt("planned")
        .max_height(height)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for p in list.iter().take(max) {
                let (rect, resp) = ui.allocate_exact_size(vec2(w, 32.0), Sense::click());
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                let hover = motion::toggle(ui.ctx(), Id::unique(("plan-row", &p.id)), resp.hovered());
                let selected = open_id == Some(p.id.as_str());
                let fill = if selected { t.overlay } else { t.hl_low.gamma_multiply(hover) };
                ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
                let overdue = p.plan.overdue(now);
                let mark = pos2(rect.min.x + 17.0, rect.center().y);
                match p.plan.done {
                    Some(done) => {
                        let id = Id::unique(("plan-task", &p.id));
                        if parts::task_circle(ui, t, id, mark, 7.0, done, overdue)
                            .on_hover_text("Mark it done")
                            .clicked()
                        {
                            actions.push(Action::Plan(
                                p.id.clone(),
                                Plan {
                                    done: Some(!done),
                                    ..p.plan
                                },
                            ));
                        }
                    }
                    None => parts::icon(ui.painter(), mark, parts::Icon::Calendar, 13.0, t.readable(t.foam, t.surface)),
                }
                let when = p.plan.when.map(|w| w.short(now.date())).unwrap_or_default();
                let when_w = parts::text_size(ui.painter(), &when, W::Medium, 11.0).x;
                let untitled = p.title.trim().is_empty();
                let title = if untitled { "Untitled" } else { p.title.as_str() };
                let c = if untitled {
                    t.muted
                } else {
                    t.subtle.lerp_to_gamma(t.text, 0.6 + 0.4 * hover)
                };
                let shown = parts::fit(ui.painter(), title, W::Medium, 13.0, rect.width() - when_w - 50.0);
                parts::text(
                    ui.painter(),
                    pos2(rect.min.x + 32.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    &shown,
                    W::Medium,
                    13.0,
                    c,
                );
                parts::text(
                    ui.painter(),
                    pos2(rect.max.x - 10.0, rect.center().y),
                    Align2::RIGHT_CENTER,
                    &when,
                    W::Medium,
                    11.0,
                    if overdue { t.readable(t.love, t.surface) } else { t.muted },
                );
                if resp.clicked() {
                    actions.push(Action::Open(p.id.clone()));
                }
            }
        });
    if list.len() > max || n.all_planned {
        let (r, resp) = ui.allocate_exact_size(vec2(w, 24.0), Sense::click());
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
        let label = if n.all_planned {
            "Show less".to_string()
        } else {
            format!("{} more", list.len() - max)
        };
        let c = if resp.hovered() { t.text } else { t.muted };
        parts::text(
            ui.painter(),
            pos2(r.min.x + 32.0, r.center().y),
            Align2::LEFT_CENTER,
            &label,
            W::Medium,
            11.5,
            c,
        );
        if resp.clicked() {
            actions.push(Action::AllPlanned);
        }
    }
    ui.spacing_mut().item_spacing.y = 4.0;
    ui.add_space(10.0);
}

pub fn show(ui: &mut Ui, t: &Theme, n: &Notes, actions: &mut Vec<Action>) {
    let full = ui.max_rect();
    ui.painter().rect_filled(full, 0.0, t.surface);
    ui.painter().vline(
        full.max.x - 0.5,
        full.y_range(),
        egui::Stroke::new(1.0, t.hl_low.lerp_to_gamma(t.hl_med, 0.5)),
    );
    let inner = full.shrink2(vec2(12.0, 14.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    let ui = &mut child;
    ui.spacing_mut().item_spacing = vec2(0.0, 4.0);

    // Brand and workspace.
    let (head, _) = ui.allocate_exact_size(vec2(inner.width(), 40.0), Sense::hover());
    parts::brand(ui.painter(), t, Rect::from_min_size(head.min + vec2(4.0, 4.0), vec2(30.0, 30.0)));
    parts::text(
        ui.painter(),
        head.min + vec2(44.0, 12.0),
        Align2::LEFT_CENTER,
        "Notes",
        W::SemiBold,
        14.0,
        t.text,
    );
    let demo = matches!(n.worker.backend, crate::backend::Backend::Demo(_));
    let workspace = match &n.account {
        Some(a) if a.workspace.is_empty() => "Soroi workspace",
        Some(a) => a.workspace.as_str(),
        None if demo => "Demo workspace",
        None => "On this computer",
    };
    let workspace = parts::fit(ui.painter(), workspace, W::Medium, 12.0, inner.width() - 48.0);
    parts::text(
        ui.painter(),
        head.min + vec2(44.0, 29.0),
        Align2::LEFT_CENTER,
        &workspace,
        W::Medium,
        12.0,
        t.muted,
    );
    ui.add_space(10.0);

    if row(ui, t, parts::Icon::Search, "Search", &format!("{} K", mod_key())).clicked() {
        actions.push(Action::Search);
    }
    if row(ui, t, parts::Icon::Plus, "New page", &format!("{} N", mod_key())).clicked() {
        actions.push(Action::NewPage);
    }
    ui.add_space(12.0);
    planned(ui, t, n, actions);
    let (label, _) = ui.allocate_exact_size(vec2(inner.width(), 20.0), Sense::hover());
    parts::text(
        ui.painter(),
        label.left_center() + vec2(6.0, 0.0),
        Align2::LEFT_CENTER,
        "Pages",
        W::SemiBold,
        11.5,
        t.muted,
    );
    if n.loaded {
        parts::text(
            ui.painter(),
            label.right_center() - vec2(6.0, 0.0),
            Align2::RIGHT_CENTER,
            &n.pages.len().to_string(),
            W::Medium,
            11.5,
            t.muted,
        );
    }

    let footer_h = 44.0;
    let list_h = (ui.available_height() - footer_h - 8.0).max(60.0);
    let now = format::now();
    let open_id = n.open.as_ref().map(|o| o.id.as_str()).or(n.opening.as_deref());
    egui::ScrollArea::vertical()
        .max_height(list_h)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
            if !n.loaded {
                let msg = n.error.as_deref().unwrap_or("Loading pages…");
                let (r, _) = ui.allocate_exact_size(vec2(inner.width(), 28.0), Sense::hover());
                let msg = parts::fit(ui.painter(), msg, W::Medium, 12.5, inner.width() - 12.0);
                parts::text(
                    ui.painter(),
                    r.left_center() + vec2(6.0, 0.0),
                    Align2::LEFT_CENTER,
                    &msg,
                    W::Medium,
                    12.5,
                    t.muted,
                );
            }
            for p in &n.pages {
                let (rect, resp) = ui.allocate_exact_size(vec2(inner.width(), 34.0), Sense::click());
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                let selected = open_id == Some(p.id.as_str());
                let hover = motion::toggle(ui.ctx(), Id::unique(("page-row", &p.id)), resp.hovered());
                let fill = if selected { t.overlay } else { t.hl_low.gamma_multiply(hover) };
                ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
                let when = format::relative(&p.updated_at, now);
                let when_w = parts::text_size(ui.painter(), &when, W::Medium, 11.0).x;
                let title = if p.title.trim().is_empty() { "Untitled" } else { p.title.as_str() };
                let color = if p.title.trim().is_empty() {
                    t.muted
                } else if selected {
                    t.text
                } else {
                    t.subtle.lerp_to_gamma(t.text, 0.5 + 0.5 * hover)
                };
                let max = rect.width() - when_w - 34.0;
                let shown = parts::fit(ui.painter(), title, if selected { W::SemiBold } else { W::Medium }, 13.0, max);
                parts::text(
                    ui.painter(),
                    pos2(rect.min.x + 10.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    &shown,
                    if selected { W::SemiBold } else { W::Medium },
                    13.0,
                    color,
                );
                parts::text(
                    ui.painter(),
                    pos2(rect.max.x - 10.0, rect.center().y),
                    Align2::RIGHT_CENTER,
                    &when,
                    W::Medium,
                    11.0,
                    t.muted,
                );
                if p.shared {
                    ui.painter().circle_filled(
                        pos2(rect.max.x - when_w - 18.0, rect.center().y),
                        2.5,
                        t.readable(t.foam, t.surface),
                    );
                }
                if resp.clicked() {
                    actions.push(Action::Open(p.id.clone()));
                }
            }
        });

    // Footer: theme, sync state and settings.
    let foot = Rect::from_min_max(pos2(inner.min.x, inner.max.y - footer_h + 8.0), inner.max);
    ui.painter().hline(
        foot.x_range(),
        foot.min.y - 4.0,
        egui::Stroke::new(1.0, t.hl_low.lerp_to_gamma(t.hl_med, 0.5)),
    );
    let theme_rect = Rect::from_min_size(pos2(foot.min.x, foot.center().y - 15.0), vec2(30.0, 30.0));
    if parts::icon_button(ui, t, Id::unique("theme-button"), theme_rect, parts::Icon::Gear, false, false)
        .on_hover_text("Settings")
        .clicked()
    {
        actions.push(Action::ToggleTheme(theme_rect));
    }
    let status = if demo {
        "Demo pages, not saved".to_string()
    } else {
        super::settings::sync_line(&n.sync)
    };
    let failed = matches!(n.sync, crate::app::SyncState::Failed(_));
    let status = parts::fit(ui.painter(), &status, W::Medium, 12.0, foot.width() - 84.0);
    parts::text(
        ui.painter(),
        pos2(foot.min.x + 40.0, foot.center().y),
        Align2::LEFT_CENTER,
        &status,
        W::Medium,
        12.0,
        if failed { t.readable(t.love, t.surface) } else { t.muted },
    );
    let gear = Rect::from_min_size(pos2(foot.max.x - 30.0, foot.center().y - 15.0), vec2(30.0, 30.0));
    let tip = if n.account.is_some() {
        "Settings and Soroi sync"
    } else {
        "Settings. Connect to Soroi to sync"
    };
    if parts::icon_button(ui, t, Id::unique("settings-button"), gear, parts::Icon::Gear, false, false)
        .on_hover_text(tip)
        .clicked()
    {
        actions.push(Action::Settings);
    }
}
