pub mod document;
pub mod list;
pub mod settings;

use std::time::SystemTime;

use eframe::egui::{
    self, Align2, CornerRadius, CursorIcon, Frame, Id, Margin, Order, Rect, Sense, Stroke, TextEdit, Ui, UiBuilder, pos2,
    vec2,
};

use crate::app::{App, SyncStatus};
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, font, layout};

pub const TOP_H: f32 = 52.0;

/// One line about sync, for the top bar and Settings.
pub fn sync_line(app: &App) -> String {
    match &app.sync_status {
        SyncStatus::Off if app.demo => "Demo documents, kept in memory".into(),
        SyncStatus::Off => "Saved on this computer".into(),
        SyncStatus::Syncing => "Syncing…".into(),
        SyncStatus::Done(at) => {
            let s = at.elapsed().as_secs();
            if s < 60 { "Synced just now".into() } else { format!("Synced {} min ago", s / 60) }
        }
        SyncStatus::Failed(e) => format!("Not synced: {e}"),
    }
}

/// "14:05" today, else "3 Dec" this year, else "3 Dec 2025". Local time.
pub fn when(ms: u64) -> String {
    let secs = (ms / 1000) as libc::time_t;
    let local = |t: libc::time_t| {
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        // localtime_r only fills `tm`.
        unsafe { libc::localtime_r(&t, &mut tm) };
        tm
    };
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs()) as libc::time_t;
    let (a, b) = (local(secs), local(now));
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let month = MONTHS[a.tm_mon.clamp(0, 11) as usize];
    if a.tm_year == b.tm_year && a.tm_yday == b.tm_yday {
        format!("{:02}:{:02}", a.tm_hour, a.tm_min)
    } else if a.tm_year == b.tm_year {
        format!("{} {month}", a.tm_mday)
    } else {
        format!("{} {month} {}", a.tm_mday, a.tm_year + 1900)
    }
}

pub fn shell(ui: &mut Ui, t: &Theme, app: &mut App) {
    let full = ui.max_rect();
    ui.painter().rect_filled(full, 0.0, t.base);
    let top = Rect::from_min_size(full.min, vec2(full.width(), TOP_H));
    let body = Rect::from_min_max(pos2(full.min.x, top.max.y), full.max);
    ui.scope_builder(UiBuilder::new().max_rect(top), |ui| top_bar(ui, t, app));
    ui.painter().line_segment([top.left_bottom(), top.right_bottom()], Stroke::new(1.0, t.hl_low));
    ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
        if app.editor.is_some() && app.doc().is_some() {
            document::show(ui, t, app);
        } else {
            app.editor = None;
            list::show(ui, t, app);
        }
    });
}

fn top_bar(ui: &mut Ui, t: &Theme, app: &mut App) {
    let r = ui.max_rect();
    let p = ui.painter().clone();
    let mark = Rect::from_center_size(pos2(r.min.x + 32.0, r.center().y), vec2(24.0, 24.0));
    parts::brand(&p, mark);
    let name = parts::text(&p, pos2(mark.max.x + 10.0, r.center().y), Align2::LEFT_CENTER, "Docs", W::SemiBold, 15.0, t.text);
    let gear = Rect::from_center_size(pos2(r.max.x - 32.0, r.center().y), vec2(29.0, 29.0));
    let open = ui.scope_builder(UiBuilder::new().max_rect(gear), |ui| parts::icon_button(ui, t, Icon::Gear, app.settings_open)).inner;
    if open.on_hover_text("Settings").clicked() {
        app.settings_open = true;
    }
    let failed = matches!(app.sync_status, SyncStatus::Failed(_));
    let line = sync_line(app);
    // A narrow window keeps the row for the title. Settings has the sync line too.
    let room = match r.width() < 700.0 && app.editor.is_some() {
        true if failed => 130.0,
        true => 0.0,
        false => gear.min.x - name.max.x - 40.0,
    };
    let color = if failed { t.readable(t.love, t.base) } else { t.muted };
    let mut right = gear.min.x - 12.0;
    if room > 0.0 {
        let g = layout::cut(&p, &line, W::Medium, 12.0, color, room);
        let at = Align2::RIGHT_CENTER.anchor_size(pos2(right, r.center().y), g.size());
        p.galley(at.min, g, color);
        right = at.min.x - 12.0;
    }
    let home = Rect::from_min_max(pos2(mark.min.x - 4.0, r.min.y + 8.0), pos2(name.max.x + 4.0, r.max.y - 8.0));
    let resp = ui.interact(home, Id::unique("home"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    if app.editor.is_some() {
        resp.clone().on_hover_text("All documents");
        if resp.clicked() {
            app.close();
        }
        parts::text(&p, pos2(name.max.x + 14.0, r.center().y), Align2::LEFT_CENTER, "/", W::Regular, 15.0, t.muted);
        let title_rect = Rect::from_min_size(pos2(name.max.x + 28.0, r.center().y - 15.0), vec2(360.0f32.min(right - name.max.x - 28.0), 30.0));
        let done = {
            let out = ui.put(
                title_rect,
                TextEdit::singleline(&mut app.title)
                    .id(Id::unique("doc-title"))
                    .hint_text("Untitled document")
                    .frame(Frame::NONE)
                    .font(font(W::Medium, 15.0))
                    .align(Align2::LEFT_CENTER)
                    .text_color(t.text)
                    .char_limit(200)
                    .desired_width(title_rect.width()),
            );
            let done = out.lost_focus();
            // Enter in the title moves on to the text.
            if done && ui.input(|i| i.key_pressed(egui::Key::Enter)) && let Some(e) = &mut app.editor {
                e.want_focus = true;
            }
            done
        };
        if done {
            app.rename();
        }
    }
}

/// A thin vertical line between toolbar groups.
pub fn separator(ui: &mut Ui, t: &Theme) {
    let (r, _) = ui.allocate_exact_size(vec2(9.0, 20.0), Sense::hover());
    ui.painter().line_segment([r.center_top(), r.center_bottom()], Stroke::new(1.0, t.hl_med));
}

pub fn toast(ctx: &egui::Context, t: &Theme, ok: bool, text: &str, alpha: f32) {
    egui::Area::new(Id::unique("toast"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -56.0))
        .interactable(false)
        .show(ctx, |ui| {
            ui.set_opacity(alpha);
            ui.set_max_width(ctx.content_rect().width() - 24.0);
            parts::float_frame(t).inner_margin(Margin { left: 14, right: 16, top: 10, bottom: 10 }).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                    let (ic, c) = if ok { (Icon::Check, t.foam) } else { (Icon::X, t.love) };
                    parts::icon(ui.painter(), r.center(), ic, 15.0, c);
                    ui.add(egui::Label::new(egui::RichText::new(text).font(font(W::Medium, 13.0)).color(t.text)).wrap());
                });
            });
        });
}

/// A full-width primary button.
pub fn wide_button(ui: &mut Ui, t: &Theme, label: &str, width: f32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(width, 36.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let fill = if resp.hovered() { t.iris.lerp_to_gamma(t.text, 0.12) } else { t.iris };
    ui.painter().rect_filled(r, CornerRadius::same(8), fill);
    parts::text(ui.painter(), r.center(), Align2::CENTER_CENTER, label, W::SemiBold, 13.0, t.on_accent(t.iris));
    resp
}
