use eframe::egui::{Align, Align2, CornerRadius, CursorIcon, Id, Key, Layout, Rect, ScrollArea, Sense, Ui, pos2, vec2};

use super::{field, heading, title};
use crate::app::App;
use crate::settings::{Engine, Player};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Choice, Palette, Theme, W, motion};

const W_MAX: f32 = 640.0;
const LABEL_W: f32 = 220.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    title(ui, t, "Settings", "Saved at once. ~/.config/swarm/settings");
    ui.add_space(8.0);
    ScrollArea::vertical().id_salt("settings").auto_shrink([false, false]).show(ui, |ui| {
        ui.set_max_width(W_MAX.min(ui.available_width()));
        let w = ui.available_width();
        heading(ui, t, "Downloads");
        let mut changed = false;
        changed |= text_row(
            ui,
            t,
            "Save to",
            "Folder for new torrents",
            "drafts-folder",
            &mut app.drafts.folder,
            "~/Downloads",
        );
        changed |= text_row(
            ui,
            t,
            "Download limit",
            "KB/s. Empty for no limit",
            "drafts-down",
            &mut app.drafts.down,
            "No limit",
        );
        changed |=
            text_row(ui, t, "Upload limit", "KB/s. Empty for no limit", "drafts-up", &mut app.drafts.up, "No limit");
        changed |= text_row(
            ui,
            t,
            "Stop seeding at ratio",
            "Uploaded / size. Empty seeds on",
            "drafts-ratio",
            &mut app.drafts.ratio,
            "Never",
        );
        changed |=
            text_row(ui, t, "Listen port", "Other peers connect here", "drafts-port", &mut app.drafts.port, "6881");
        if changed {
            app.apply_drafts();
        }

        ui.add_space(10.0);
        heading(ui, t, "Playing");
        players(ui, t, app);

        ui.add_space(10.0);
        heading(ui, t, "Search sources");
        for e in Engine::ALL {
            let (r, resp) = ui.allocate_exact_size(vec2(w, 48.0), Sense::click());
            label(ui, t, r.with_max_x(r.max.x - 46.0), e.label(), e.about());
            let sw = Rect::from_center_size(pos2(r.max.x - 17.0, r.center().y), vec2(34.0, 20.0));
            let on = app.settings.engine(e);
            let flip = super::at(ui, sw, e.key(), Layout::left_to_right(Align::Center), |ui| parts::switch(ui, t, on));
            if flip.clicked() || resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                app.settings.set_engine(e, !on);
                app.save();
            }
        }
        let mut remove = None;
        for (i, s) in app.settings.sources.iter().enumerate() {
            let (r, _) = ui.allocate_exact_size(vec2(w, 48.0), Sense::hover());
            label(ui, t, r.with_max_x(r.max.x - 60.0), &s.name, &s.url);
            let b = Rect::from_center_size(pos2(r.max.x - 15.0, r.center().y), vec2(30.0, 30.0));
            let x = super::at(ui, b, ("src", i), Layout::left_to_right(Align::Center), |ui| {
                parts::icon_button(ui, t, Icon::X, None)
            });
            if x.on_hover_text("Remove this source").clicked() {
                remove = Some(i);
            }
        }
        if let Some(i) = remove {
            app.remove_source(i);
        }
        add_source(ui, t, app);

        ui.add_space(10.0);
        heading(ui, t, "Look");
        themes(ui, t, app);

        ui.add_space(10.0);
        heading(ui, t, "Reports");
        let mut crash = app.settings.crash_reports;
        let rows = soroi_desktop_report::rows(ui, t, &mut crash, w);
        if rows.toggled {
            app.settings.crash_reports = crash;
            app.save();
        }
        if rows.report {
            app.bug.open();
        }
        ui.add_space(24.0);
    });
}

fn label(ui: &Ui, t: &Theme, r: Rect, name: &str, note: &str) {
    let p = ui.painter();
    let name = parts::fit(p, name, W::SemiBold, 13.0, r.width());
    let note = parts::fit(p, note, W::Medium, 11.5, r.width());
    parts::text(p, pos2(r.min.x, r.center().y - 8.0), Align2::LEFT_CENTER, &name, W::SemiBold, 13.0, t.text);
    parts::text(p, pos2(r.min.x, r.center().y + 9.0), Align2::LEFT_CENTER, &note, W::Medium, 11.5, t.muted);
}

/// A labelled field. Returns true when it should apply: Enter or focus left.
fn text_row(ui: &mut Ui, t: &Theme, name: &str, note: &str, id: &str, text: &mut String, hint: &str) -> bool {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 50.0), Sense::hover());
    label(ui, t, r.with_max_x(r.min.x + LABEL_W - 8.0), name, note);
    let fr = Rect::from_min_max(pos2(r.min.x + LABEL_W, r.min.y + 7.0), pos2(r.max.x, r.max.y - 7.0));
    let resp = field(ui, t, fr, Id::unique(id), text, hint, None, t.surface);
    resp.lost_focus()
}

fn add_source(ui: &mut Ui, t: &Theme, app: &mut App) {
    let w = ui.available_width();
    ui.add_space(6.0);
    let (r, _) = ui.allocate_exact_size(vec2(w, 116.0), Sense::hover());
    ui.painter().rect_filled(r, CornerRadius::same(12), t.surface);
    let inner = r.shrink(12.0);
    let p = ui.painter().clone();
    let note = "Add a Torznab source: Jackett or Prowlarr show the URL and API key for each indexer";
    let note = parts::fit(&p, note, W::Medium, 11.5, inner.width());
    parts::text(&p, inner.min + vec2(2.0, 8.0), Align2::LEFT_CENTER, &note, W::Medium, 11.5, t.muted);
    let y = inner.min.y + 22.0;
    let h = 34.0;
    let name_r = Rect::from_min_size(pos2(inner.min.x, y), vec2(150.0, h));
    let url_r = Rect::from_min_max(pos2(name_r.max.x + 8.0, y), pos2(inner.max.x, y + h));
    let d = &mut app.drafts;
    let mut enter = false;
    for (rect, id, text, hint) in
        [(name_r, "src-name", &mut d.source_name, "Name"), (url_r, "src-url", &mut d.source_url, "Torznab URL")]
    {
        let resp = field(ui, t, rect, Id::unique(id), text, hint, None, t.base);
        enter |= resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    }
    let y2 = y + h + 8.0;
    let key_r = Rect::from_min_max(pos2(inner.min.x, y2), pos2(inner.max.x - 110.0, y2 + h));
    let resp = field(ui, t, key_r, Id::unique("src-key"), &mut d.source_key, "API key", None, t.base);
    enter |= resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    let br = Rect::from_min_max(pos2(key_r.max.x + 8.0, y2), pos2(inner.max.x, y2 + h));
    let layout = eframe::egui::Layout::right_to_left(eframe::egui::Align::Center);
    let add =
        super::at(ui, br, "src-add", layout, |ui| parts::button(ui, t, "Add", Btn::Secondary, Some(Icon::Plus), None));
    if add.clicked() || enter && !app.drafts.source_url.trim().is_empty() {
        app.add_source();
    }
}

/// The player choice: the system default, each installed video app, or a command.
fn players(ui: &mut Ui, t: &Theme, app: &mut App) {
    let apps = app.players.get_or_insert_with(crate::open::video_apps).clone();
    let mut choices: Vec<(Player, String)> = vec![(Player::System, "System default".into())];
    choices.extend(apps.into_iter().map(|a| (Player::App(a.id), a.name)));
    if let Player::App(id) = &app.settings.player
        && !choices.iter().any(|(p, _)| p == &app.settings.player)
    {
        choices.push((app.settings.player.clone(), format!("{id} (not installed)")));
    }
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 40.0), Sense::hover());
    label(ui, t, r, "Play in", "Streams start while the file downloads");
    let cols = if w < 440.0 { 2 } else { 3 };
    let cw = (w - (cols - 1) as f32 * 6.0) / cols as f32;
    for chunk in choices.chunks(cols) {
        let (r, _) = ui.allocate_exact_size(vec2(w, 40.0), Sense::hover());
        for (i, (player, name)) in chunk.iter().enumerate() {
            let cell = Rect::from_min_size(pos2(r.min.x + i as f32 * (cw + 6.0), r.min.y), vec2(cw, 36.0));
            let resp = ui
                .interact(cell, ui.scope_id().with(("player", name)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            let on = app.settings.player == *player;
            let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
            let sel = motion::toggle(ui.ctx(), resp.id.with("on"), on);
            let p = ui.painter();
            p.rect_filled(
                cell,
                CornerRadius::same(9),
                t.surface.lerp_to_gamma(t.hl_low, hover).lerp_to_gamma(t.overlay, sel),
            );
            let tc = if on { t.text } else { t.subtle };
            let name = parts::fit(p, name, W::SemiBold, 12.0, cw - 24.0);
            parts::text(p, pos2(cell.min.x + 12.0, cell.center().y), Align2::LEFT_CENTER, &name, W::SemiBold, 12.0, tc);
            if resp.clicked() {
                app.set_player(player.clone());
            }
        }
    }
    let note = if matches!(app.settings.player, Player::Command(_)) {
        "Play runs this now"
    } else {
        "Swarm adds the link at the end"
    };
    if text_row(ui, t, "Or a command", note, "drafts-command", &mut app.drafts.command, "mpv --force-window") {
        app.apply_command();
    }
}

fn themes(ui: &mut Ui, t: &Theme, app: &mut App) {
    let choices: Vec<(Choice, &str)> = std::iter::once((Choice::System, "System"))
        .chain(Palette::ALL.iter().map(|p| (Choice::Fixed(*p), p.label())))
        .collect();
    let w = ui.available_width();
    let cols = if w < 440.0 { 2 } else { 4 };
    let cw = (w - (cols - 1) as f32 * 6.0) / cols as f32;
    for chunk in choices.chunks(cols) {
        let (r, _) = ui.allocate_exact_size(vec2(w, 40.0), Sense::hover());
        for (i, (c, name)) in chunk.iter().enumerate() {
            let cell = Rect::from_min_size(pos2(r.min.x + i as f32 * (cw + 6.0), r.min.y), vec2(cw, 36.0));
            let resp = ui
                .interact(cell, ui.scope_id().with(("theme", name)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            let on = app.settings.theme == *c;
            let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
            let sel = motion::toggle(ui.ctx(), resp.id.with("on"), on);
            let p = ui.painter();
            p.rect_filled(
                cell,
                CornerRadius::same(9),
                t.surface.lerp_to_gamma(t.hl_low, hover).lerp_to_gamma(t.overlay, sel),
            );
            let sample = match c {
                Choice::Fixed(p) => p.theme(),
                Choice::System => *t,
            };
            for (j, col) in [sample.base, sample.iris, sample.foam, sample.rose].into_iter().enumerate() {
                p.circle_filled(pos2(cell.min.x + 14.0 + j as f32 * 7.0, cell.center().y), 5.0, col);
            }
            let tc = if on { t.text } else { t.subtle };
            let name = parts::fit(p, name, W::SemiBold, 12.0, cw - 52.0);
            parts::text(p, pos2(cell.min.x + 46.0, cell.center().y), Align2::LEFT_CENTER, &name, W::SemiBold, 12.0, tc);
            if resp.clicked() {
                app.set_theme(*c);
            }
        }
    }
}
