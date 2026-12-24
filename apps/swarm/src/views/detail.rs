use eframe::egui::{Align, Align2, CornerRadius, CursorIcon, Layout, Rect, ScrollArea, Sense, Ui, pos2, vec2};

use super::downloads::{resume_label, state_color, status_line};
use crate::app::App;
use crate::fmt;
use crate::model::{File, State, Torrent};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, motion};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(x) = app.selected_torrent().cloned() else { return };
    let w = ui.available_width();
    let p = ui.painter().clone();

    let galley = p.layout(x.name.clone(), crate::theme::font(W::Bold, 16.0), t.text, w);
    let (r, _) = ui.allocate_exact_size(vec2(w, galley.size().y.min(44.0)), Sense::hover());
    p.with_clip_rect(r).galley(r.min, galley, t.text);
    ui.add_space(4.0);
    let (r, _) = ui.allocate_exact_size(vec2(w, 18.0), Sense::hover());
    let c = state_color(t, x.state);
    p.circle_filled(pos2(r.min.x + 4.0, r.center().y), 4.0, c);
    let line = parts::fit(&p, &status_line(&x), W::Medium, 12.0, w - 14.0);
    parts::text(&p, pos2(r.min.x + 14.0, r.center().y), Align2::LEFT_CENTER, &line, W::Medium, 12.0, t.subtle);
    ui.add_space(12.0);
    let (r, _) = ui.allocate_exact_size(vec2(w, 6.0), Sense::hover());
    parts::bar(&p, t, r, x.progress(), c);
    ui.add_space(14.0);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if x.state != State::Missing
            && x.main_media().is_some()
            && parts::button(ui, t, "Play", Btn::Primary, Some(Icon::Play), Some("Enter"))
                .on_hover_text("Streams the video in the player while it downloads")
                .clicked()
        {
            app.play(x.id, None);
        }
        let (label, ic) = if x.state.running() { ("Pause", Icon::Pause) } else { (resume_label(&x), Icon::Down) };
        let kind = if x.state == State::Missing { Btn::Primary } else { Btn::Secondary };
        if parts::button(ui, t, label, kind, Some(ic), Some("Space")).clicked() {
            app.toggle_pause(x.id);
        }
        if parts::icon_button(ui, t, Icon::Folder, None).on_hover_text("Open the folder (O)").clicked() {
            app.open_folder(x.id);
        }
        if parts::icon_button(ui, t, Icon::Trash, None).on_hover_text("Remove (Delete)").clicked() {
            app.confirm_remove = Some(x.id);
        }
    });
    ui.add_space(16.0);
    facts(ui, t, &x);
    ui.add_space(16.0);
    let chosen = x.files.iter().filter(|f| f.selected).count();
    let head =
        if x.files.is_empty() { "Files".to_string() } else { format!("Files \u{b7} {chosen} of {}", x.files.len()) };
    let (r, _) = ui.allocate_exact_size(vec2(w, 20.0), Sense::hover());
    parts::text(&p, r.left_center(), Align2::LEFT_CENTER, &head, W::Bold, 12.5, t.subtle);
    ui.add_space(4.0);
    if x.files.is_empty() {
        parts::text(
            &p,
            ui.cursor().min + vec2(0.0, 10.0),
            Align2::LEFT_CENTER,
            "No file list yet",
            W::Medium,
            12.0,
            t.muted,
        );
        return;
    }
    ScrollArea::vertical().id_salt("files").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        let mut files: Vec<&File> = x.files.iter().collect();
        files.sort_by_key(|f| f.path.to_lowercase());
        for f in files {
            file_row(ui, t, app, &x, f);
        }
    });
}

fn facts(ui: &mut Ui, t: &Theme, x: &Torrent) {
    let ratio = if x.total > 0 { x.uploaded as f64 / x.total as f64 } else { 0.0 };
    let peers = if x.state.running() { format!("{} ({} seeds)", x.peers, x.seeds) } else { "-".into() };
    let left = match x.eta() {
        Some(s) => fmt::eta(s),
        None if x.finished() => "Done".into(),
        None => "-".into(),
    };
    let rows = [
        ("Down", if x.state == State::Downloading { fmt::speed(x.down) } else { "-".into() }),
        ("Up", if x.state.running() { fmt::speed(x.up) } else { "-".into() }),
        ("Peers", peers),
        ("Time left", left),
        ("Uploaded", format!("{} \u{b7} ratio {ratio:.2}", fmt::size(x.uploaded))),
        ("Saved in", x.folder.display().to_string()),
    ];
    let w = ui.available_width();
    let p = ui.painter().clone();
    for (k, v) in rows {
        let (r, resp) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
        parts::text(&p, r.left_center(), Align2::LEFT_CENTER, k, W::Medium, 12.0, t.muted);
        let fitted = parts::fit(&p, &v, W::Medium, 12.0, w - 96.0);
        parts::text(&p, pos2(r.min.x + 90.0, r.center().y), Align2::LEFT_CENTER, &fitted, W::Medium, 12.0, t.text);
        if fitted != v {
            resp.on_hover_text(v);
        }
    }
}

fn file_row(ui: &mut Ui, t: &Theme, app: &mut App, x: &Torrent, f: &File) {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 40.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let p = ui.painter().clone();
    if hover > 0.0 {
        p.rect_filled(rect, CornerRadius::same(8), t.hl_low.gamma_multiply(hover));
    }
    let k = motion::toggle(ui.ctx(), resp.id.with("on"), f.selected);
    let cb = Rect::from_center_size(pos2(rect.min.x + 16.0, rect.center().y), vec2(16.0, 16.0));
    p.rect_filled(cb, CornerRadius::same(5), t.hl_med.lerp_to_gamma(t.iris, k));
    if f.selected {
        parts::icon(&p, cb.center(), Icon::Check, 12.0, t.on_accent(t.iris));
    }
    if resp.clicked() {
        app.toggle_file(x.id, f.idx);
    }
    let playable = f.playable() && x.state != State::Missing;
    let play_w = if playable { 34.0 } else { 0.0 };
    let x0 = rect.min.x + 34.0;
    let tw = rect.max.x - x0 - play_w - 8.0;
    let tc = if f.selected { t.text } else { t.muted };
    let name = parts::fit(&p, f.name(), W::Medium, 12.5, tw);
    parts::text(&p, pos2(x0, rect.min.y + 13.0), Align2::LEFT_CENTER, &name, W::Medium, 12.5, tc);
    let frac = if f.len > 0 { f.done as f32 / f.len as f32 } else { 1.0 };
    let note = match x.state {
        State::Missing if f.missing => " \u{b7} Deleted".to_string(),
        State::Missing => String::new(),
        _ => format!(" \u{b7} {:.0}%", (frac * 100.0).floor()),
    };
    let meta = format!("{}{note}", fmt::size(f.len));
    let mc = if f.missing { t.love } else { t.muted };
    parts::text(&p, pos2(x0, rect.min.y + 29.0), Align2::LEFT_CENTER, &meta, W::Medium, 11.0, mc);
    if playable {
        let b = Rect::from_center_size(pos2(rect.max.x - 18.0, rect.center().y), vec2(30.0, 30.0));
        let play = super::at(ui, b, ("play", f.idx), Layout::left_to_right(Align::Center), |ui| {
            parts::icon_button(ui, t, Icon::Play, Some(t.iris))
        });
        if play.on_hover_text("Stream this file").clicked() {
            app.play(x.id, Some(f.idx));
        }
    }
}
