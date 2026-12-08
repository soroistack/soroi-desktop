pub mod agent;
pub mod gate;
pub mod item;
pub mod link;
pub mod request;
pub mod settings;

use eframe::egui::{self, Align2, Id, Key, Rect, Sense, Ui, UiBuilder, pos2, vec2};

use crate::app::{App, Draft, Filter, Gate};
use crate::model::{ItemData, Kind};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W};
use crate::vault::Entry;

const SIDE_W: f32 = 220.0;
const LIST_W: f32 = 320.0;

pub fn kind_icon(kind: Option<Kind>) -> Icon {
    match kind {
        Some(Kind::Login) | None => Icon::Globe,
        Some(Kind::ApiKey) => Icon::Key,
        Some(Kind::Env) => Icon::Terminal,
        Some(Kind::Note) => Icon::Note,
    }
}

/// "14:05" today, "3 Dec" this year, else "3 Dec 2025". Local time.
pub fn when(iso: &str) -> String {
    let Some(d) = crate::model::parse_iso(iso) else {
        return String::new();
    };
    let local = d.with_timezone(&chrono::Local);
    let now = chrono::Local::now();
    if local.date_naive() == now.date_naive() {
        local.format("%H:%M").to_string()
    } else if local.format("%Y").to_string() == now.format("%Y").to_string() {
        local.format("%-d %b").to_string()
    } else {
        local.format("%-d %b %Y").to_string()
    }
}

pub fn shell(ui: &mut Ui, t: &Theme, app: &mut App) {
    if app.session.is_none() || matches!(app.gate, Gate::Kit { .. }) {
        gate::show(ui, t, app);
        toast(ui, t, app);
        return;
    }
    keys(ui, app);
    let full = ui.max_rect();
    ui.painter().rect_filled(full, 0.0, t.base);
    let side = Rect::from_min_size(full.min, vec2(SIDE_W, full.height()));
    ui.painter().rect_filled(side, 0.0, t.surface);
    ui.scope_builder(UiBuilder::new().max_rect(side.shrink(12.0)), |ui| {
        sidebar(ui, t, app)
    });
    let rest = Rect::from_min_max(pos2(side.max.x, full.min.y), full.max);
    if app.show_settings {
        ui.scope_builder(
            UiBuilder::new().max_rect(rest.shrink2(vec2(32.0, 24.0))),
            |ui| settings::show(ui, t, app),
        );
    } else {
        let list = Rect::from_min_size(rest.min, vec2(LIST_W, rest.height()));
        ui.scope_builder(
            UiBuilder::new().max_rect(list.shrink2(vec2(12.0, 14.0))),
            |ui| item_list(ui, t, app),
        );
        let detail = Rect::from_min_max(pos2(list.max.x, rest.min.y), rest.max);
        ui.painter()
            .rect_filled(detail, 0.0, t.surface.lerp_to_gamma(t.base, 0.5));
        ui.scope_builder(
            UiBuilder::new().max_rect(detail.shrink2(vec2(28.0, 22.0))),
            |ui| item::show(ui, t, app),
        );
    }
    toast(ui, t, app);
    app.bug.show(ui.ctx(), t);
}

fn keys(ui: &mut Ui, app: &mut App) {
    if app.bug.is_open() {
        return;
    }
    let (find, new, lock) = ui.input_mut(|i| {
        (
            i.consume_key(egui::Modifiers::COMMAND, Key::F),
            i.consume_key(egui::Modifiers::COMMAND, Key::N),
            i.consume_key(egui::Modifiers::COMMAND, Key::L),
        )
    });
    if find {
        app.show_settings = false;
        ui.memory_mut(|m| m.request_focus(Id::unique("search")));
    }
    if new {
        start_new(app, Kind::Login);
    }
    if lock {
        app.lock();
    }
}

/// Scans the screen for Google Authenticator export QR codes (or setup codes) and adds them.
fn import_codes(app: &mut App) {
    let found = match crate::qr::scan_screen() {
        Ok(texts) => crate::codes::all_codes(&texts),
        Err(e) => return app.toast(false, e),
    };
    if found.0.is_empty() {
        return app.toast(
            false,
            "No 2FA QR code on screen. In Google Authenticator, open Transfer accounts, Export, and show the QR code",
        );
    }
    let Some(s) = app.session.as_mut() else {
        return;
    };
    match crate::codes::import(s, found.0, found.1) {
        Ok(r) => {
            let mut text = format!(
                "Added {} to existing items, {} as new items",
                r.merged, r.created
            );
            if r.known > 0 {
                text.push_str(&format!(", {} already here", r.known));
            }
            if r.skipped > 0 {
                text.push_str(&format!(", {} skipped (not time-based)", r.skipped));
            }
            app.toast(true, text);
        }
        Err(e) => app.toast(false, e),
    }
}

pub fn start_new(app: &mut App, kind: Kind) {
    app.show_settings = false;
    app.history = false;
    app.draft = Some(Draft {
        id: None,
        data: ItemData::new(kind),
        urls: String::new(),
        reveal: true,
    });
}

fn sidebar(ui: &mut Ui, t: &Theme, app: &mut App) {
    ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
    ui.horizontal(|ui| {
        let (mark, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
        parts::brand(ui.painter(), mark);
        parts::heading(ui, t, "Secrets", 16.0);
    });
    ui.add_space(12.0);
    if parts::button(ui, t, "New item", Btn::Primary, Some(Icon::Plus)).clicked() {
        start_new(app, Kind::Login);
    }
    ui.add_space(12.0);
    let Some(s) = &app.session else { return };
    let count = |f: Filter| {
        s.entries
            .iter()
            .filter(|e| match f {
                Filter::All => e.row.deleted_at.is_none(),
                Filter::Kind(k) => e.row.deleted_at.is_none() && e.data.kind() == Some(k),
                Filter::Trash => e.row.deleted_at.is_some(),
            })
            .count()
    };
    let mut filters = vec![(Filter::All, "All items", Icon::Shield)];
    filters.extend(Kind::ALL.map(|k| (Filter::Kind(k), k.plural(), kind_icon(Some(k)))));
    filters.push((Filter::Trash, "Trash", Icon::Trash));
    let counts: Vec<usize> = filters.iter().map(|(f, _, _)| count(*f)).collect();
    for ((f, label, ic), n) in filters.into_iter().zip(counts) {
        let on = app.filter == f && !app.show_settings;
        let (rect, resp) = parts::row(ui, t, Id::unique(("filter", label)), 32.0, on);
        let p = ui.painter();
        parts::icon(
            p,
            rect.left_center() + vec2(16.0, 0.0),
            ic,
            15.0,
            if on { t.text } else { t.subtle },
        );
        parts::text(
            p,
            rect.left_center() + vec2(34.0, 0.0),
            Align2::LEFT_CENTER,
            label,
            W::Medium,
            13.0,
            t.text,
        );
        parts::text(
            p,
            rect.right_center() - vec2(10.0, 0.0),
            Align2::RIGHT_CENTER,
            &n.to_string(),
            W::Regular,
            12.0,
            t.muted,
        );
        if resp.clicked() {
            app.filter = f;
            app.show_settings = false;
            app.draft = None;
        }
    }
    let bottom = ui.max_rect().max.y - 112.0;
    let gap = bottom - ui.cursor().min.y;
    if gap > 0.0 {
        ui.add_space(gap);
    }
    let (rect, resp) = parts::row(ui, t, Id::unique("side-import"), 32.0, false);
    parts::icon(
        ui.painter(),
        rect.left_center() + vec2(16.0, 0.0),
        Icon::Scan,
        15.0,
        t.subtle,
    );
    parts::text(
        ui.painter(),
        rect.left_center() + vec2(34.0, 0.0),
        Align2::LEFT_CENTER,
        "Import 2FA codes",
        W::Medium,
        13.0,
        t.text,
    );
    if resp
        .on_hover_text("Scans the Google Authenticator export QR code on screen")
        .clicked()
    {
        import_codes(app);
    }
    let (rect, resp) = parts::row(ui, t, Id::unique("side-settings"), 32.0, app.show_settings);
    parts::icon(
        ui.painter(),
        rect.left_center() + vec2(16.0, 0.0),
        Icon::Gear,
        15.0,
        t.subtle,
    );
    parts::text(
        ui.painter(),
        rect.left_center() + vec2(34.0, 0.0),
        Align2::LEFT_CENTER,
        "Settings",
        W::Medium,
        13.0,
        t.text,
    );
    if resp.clicked() {
        app.show_settings = !app.show_settings;
    }
    let (rect, resp) = parts::row(ui, t, Id::unique("side-lock"), 32.0, false);
    parts::icon(
        ui.painter(),
        rect.left_center() + vec2(16.0, 0.0),
        Icon::Lock,
        15.0,
        t.subtle,
    );
    parts::text(
        ui.painter(),
        rect.left_center() + vec2(34.0, 0.0),
        Align2::LEFT_CENTER,
        "Lock",
        W::Medium,
        13.0,
        t.text,
    );
    parts::text(
        ui.painter(),
        rect.right_center() - vec2(10.0, 0.0),
        Align2::RIGHT_CENTER,
        &key_hint("Ctrl+L"),
        W::Mono,
        11.0,
        t.muted,
    );
    if resp.clicked() {
        app.lock();
    }
}

pub fn key_hint(linux: &str) -> String {
    if cfg!(target_os = "macos") {
        linux.replace("Ctrl", "Cmd")
    } else {
        linux.to_string()
    }
}

/// Entries for the current filter and search, by name.
pub fn visible(app: &App) -> Vec<&Entry> {
    let Some(s) = &app.session else { return vec![] };
    let q = app.search.trim().to_lowercase();
    let mut v: Vec<&Entry> = s
        .entries
        .iter()
        .filter(|e| match app.filter {
            Filter::All => e.row.deleted_at.is_none(),
            Filter::Kind(k) => e.row.deleted_at.is_none() && e.data.kind() == Some(k),
            Filter::Trash => e.row.deleted_at.is_some(),
        })
        .filter(|e| {
            q.is_empty()
                || e.data.name.to_lowercase().contains(&q)
                || e.data.username.to_lowercase().contains(&q)
                || e.data.urls.iter().any(|u| u.to_lowercase().contains(&q))
                || e.data.tags.iter().any(|g| g.to_lowercase().contains(&q))
        })
        .collect();
    v.sort_by_key(|e| e.data.name.to_lowercase());
    v
}

pub fn subtitle(d: &ItemData) -> String {
    if !d.username.is_empty() {
        return d.username.clone();
    }
    if let Some(site) = d.site() {
        return site;
    }
    d.kind().map_or("Item", |k| k.label()).to_string()
}

fn item_list(ui: &mut Ui, t: &Theme, app: &mut App) {
    ui.spacing_mut().item_spacing = vec2(6.0, 2.0);
    let w = ui.available_width();
    let search = parts::input(
        ui,
        t,
        Id::unique("search"),
        &mut app.search,
        "Search  (Ctrl+F)",
        false,
        w,
    );
    if search.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
        app.search.clear();
    }
    ui.add_space(8.0);
    let ids: Vec<(String, String, String, Option<Kind>)> = visible(app)
        .iter()
        .map(|e| {
            (
                e.row.id.clone(),
                e.data.name.clone(),
                subtitle(&e.data),
                e.data.kind(),
            )
        })
        .collect();
    if ids.is_empty() {
        let text = if !app.search.is_empty() {
            "Nothing matches"
        } else if app.filter == Filter::Trash {
            "Trash is empty. Items stay here 30 days."
        } else {
            "No items yet. Add one with New item."
        };
        parts::small(ui, t, text);
    }
    let broken = app.session.as_ref().map_or(0, |s| s.broken.len());
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (id, name, sub, kind) in ids {
                let on = app.selected.as_deref() == Some(&id);
                let (rect, resp) = parts::row(ui, t, Id::unique(("item", &id)), 50.0, on);
                let p = ui.painter();
                let tile =
                    Rect::from_center_size(rect.left_center() + vec2(22.0, 0.0), vec2(30.0, 30.0));
                p.rect_filled(tile, 8.0, t.overlay);
                parts::icon(p, tile.center(), kind_icon(kind), 15.0, t.subtle);
                let max = rect.width() - 60.0;
                parts::text(
                    p,
                    pos2(rect.min.x + 46.0, rect.center().y - 8.0),
                    Align2::LEFT_CENTER,
                    &parts::fit(p, &name, W::SemiBold, 13.0, max),
                    W::SemiBold,
                    13.0,
                    t.text,
                );
                parts::text(
                    p,
                    pos2(rect.min.x + 46.0, rect.center().y + 9.0),
                    Align2::LEFT_CENTER,
                    &parts::fit(p, &sub, W::Regular, 12.0, max),
                    W::Regular,
                    12.0,
                    t.subtle,
                );
                if resp.clicked() {
                    app.selected = Some(id.clone());
                    app.draft = None;
                    app.revealed.clear();
                    app.history = false;
                }
            }
            if broken > 0 {
                ui.add_space(8.0);
                parts::small(
                    ui,
                    t,
                    &format!(
                        "{broken} item(s) did not open: a key is missing or the data is damaged."
                    ),
                );
            }
        });
}

pub fn toast(ui: &mut Ui, t: &Theme, app: &App) {
    let Some(toast) = &app.toast else { return };
    let full = ui.ctx().content_rect();
    let p = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        Id::unique("toast"),
    ));
    let ts = parts::text_size(&p, &toast.text, W::Medium, 13.0);
    let rect = Rect::from_center_size(
        pos2(full.center().x, full.max.y - 40.0),
        vec2(ts.x + 36.0, 36.0),
    );
    p.rect_filled(
        rect,
        8.0,
        if toast.ok {
            t.overlay
        } else {
            Theme::tint(t.love, 0.25).lerp_to_gamma(t.overlay, 0.4)
        },
    );
    parts::text(
        &p,
        rect.center(),
        Align2::CENTER_CENTER,
        &toast.text,
        W::Medium,
        13.0,
        t.text,
    );
}
