use eframe::egui::{Align2, CornerRadius, CursorIcon, Id, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use soroi_desktop_report::rows as rows_of_reports;

use crate::app::App;
use crate::theme::parts::{brand, cut, text, wrapped};
use crate::theme::{Theme, W, motion};

const WIDTH: f32 = 520.0;
const ROW: f32 = 44.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let all = ui.max_rect();
    let p = ui.painter().clone();
    let width = WIDTH.min(all.width() - 32.0);
    let left = all.center().x - width / 2.0;
    let rows = app.recent.len().min(((all.height() - 436.0) / ROW).max(0.0) as usize);
    let mut y = all.min.y + ((all.height() - 316.0 - rows as f32 * ROW) / 2.0).max(24.0);

    brand(&p, t, Rect::from_min_size(pos2(left, y), vec2(44.0, 44.0)));
    text(&p, pos2(left + 60.0, y + 22.0), Align2::LEFT_CENTER, "Twofold", W::Bold, 26.0, t.text);
    y += 66.0;
    let words = "Ask your AI agent to show you what it changed. It runs twofold --guide to learn how, and opens the review here.\n\n\
                 Or drop two pictures into this window.";
    let g = wrapped(&p, words, W::Medium, 14.5, t.subtle, width, 8);
    p.galley(pos2(left, y), g.clone(), t.subtle);
    y += g.size().y + 22.0;
    if let Some(e) = &app.error {
        let g = wrapped(&p, e, W::Medium, 13.5, t.readable(t.love, t.base), width, 6);
        p.galley(pos2(left, y), g.clone(), t.love);
        y += g.size().y + 22.0;
    }
    let mut open = None;
    let list = y;
    for (i, recent) in app.recent.iter().take(rows).enumerate() {
        let r = Rect::from_min_size(pos2(left - 12.0, y + ROW * i as f32), vec2(width + 24.0, ROW));
        let response =
            ui.interact(r, Id::unique(("recent", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let hover = motion::toggle(ui.ctx(), response.id.with("hover"), response.hovered());
        p.rect_filled(r, CornerRadius::same(9), t.hl_med.gamma_multiply(hover * 0.7));
        let count = match recent.changes {
            1 => "1 change".into(),
            n => format!("{n} changes"),
        };
        let s = text(&p, pos2(r.max.x - 12.0, r.center().y), Align2::RIGHT_CENTER, &count, W::Medium, 12.5, t.muted);
        cut(&p, pos2(left, r.center().y), &recent.title, W::SemiBold, 14.0, t.text, s.min.x - left - 16.0);
        if response.on_hover_text(recent.file.display().to_string()).clicked() {
            open = Some(recent.file.clone());
        }
    }
    let settings = Rect::from_min_size(pos2(left - 10.0, list + ROW * rows as f32 + 18.0), vec2(width + 20.0, 88.0));
    ui.scope_builder(UiBuilder::new().max_rect(settings), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let clicks = rows_of_reports(ui, t, &mut app.settings.crash_reports, width + 20.0);
        if clicks.toggled {
            app.settings.save();
        }
        if clicks.report {
            app.bug.open();
        }
    });
    if let Some(file) = open {
        app.open_file(&file);
    }
}
