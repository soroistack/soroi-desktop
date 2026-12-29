use eframe::egui::{Area, Id, Key, Order, TextEdit, Ui, pos2, vec2};

use super::GAP;
use crate::app::App;
use crate::notes::Verdict;
use crate::theme::parts::{Btn, button, float_frame};
use crate::theme::{Theme, W, font};

const WIDTH: f32 = 380.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, top: f32) {
    let Some(mut note) = app.note.take() else { return };
    let ctx = ui.ctx().clone();
    let screen = ctx.content_rect();
    let width = WIDTH.min(screen.width() - 6.0 * GAP);
    let (mut save, mut close) = (false, ctx.input(|i| i.key_pressed(Key::Escape)));
    // Enter saves, and Shift Enter starts a new line.
    save |= ctx.input_mut(|i| i.modifiers.is_none() && i.consume_key(Default::default(), Key::Enter));
    let area = Area::new(Id::unique("note")).order(Order::Foreground);
    area.fixed_pos(pos2(screen.max.x - width - 3.0 * GAP - 12.0, top - 6.0)).show(&ctx, |ui| {
        float_frame(t).inner_margin(12).show(ui, |ui| {
            ui.set_width(width);
            let edit = TextEdit::multiline(&mut note)
                .id(Id::unique("note-text"))
                .hint_text("What should change?")
                .font(font(W::Medium, 14.0))
                .desired_rows(4)
                .desired_width(width)
                .frame(eframe::egui::Frame::NONE);
            ui.add(edit).request_focus();
            ui.add_space(4.0);
            ui.allocate_ui_with_layout(
                vec2(width, 30.0),
                eframe::egui::Layout::right_to_left(eframe::egui::Align::Center),
                |ui| {
                    save |= button(ui, t, "Save", Btn::Primary, None, Some("Enter")).clicked();
                    close |= button(ui, t, "Cancel", Btn::Secondary, None, None).clicked();
                },
            );
        });
    });
    if save {
        let note = note.trim().to_string();
        // The verdict opens again when its note is gone.
        let title = app.change().map(|c| c.title.clone()).unwrap_or_default();
        if app.notes.of(&title) != Verdict::Fix(note.clone()) && !note.is_empty() {
            app.judge(Verdict::Fix(note));
        } else if note.is_empty() && matches!(app.notes.of(&title), Verdict::Fix(_)) {
            app.judge(app.notes.of(&title));
        }
        ctx.memory_mut(|m| m.surrender_focus(Id::unique("note-text")));
    } else if close {
        ctx.memory_mut(|m| m.surrender_focus(Id::unique("note-text")));
    } else {
        app.note = Some(note);
    }
}
