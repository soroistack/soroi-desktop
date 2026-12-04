use eframe::egui::{
    self, Align2, Color32, CornerRadius, Id, Key, KeyboardShortcut, Margin, Modifiers, Order, Rect, RichText, Sense,
    Stroke, StrokeKind, TextEdit, Ui, pos2, vec2,
};

use crate::app::{App, Field};
use crate::theme::parts;
use crate::theme::{Theme, W, font};

const W_FORM: f32 = 600.0;

pub fn field_id(f: Field) -> Id {
    Id::unique(("dispatch-new", f as u8))
}

pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let screen = ctx.content_rect();
    egui::Area::new(Id::unique("new-shade")).order(Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
        let (r, _) = ui.allocate_exact_size(screen.size(), Sense::click());
        ui.painter().rect_filled(r, 0, Color32::from_black_alpha(if t.dark { 120 } else { 60 }));
    });
    let recent = app.board.folders.len() > 1;
    let mut submit = None;
    let Some(form) = &mut app.new else { return };
    egui::Area::new(Id::unique("new-task"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, -30.0))
        .show(ctx, |ui| {
            parts::float_frame(t).inner_margin(Margin::same(22)).show(ui, |ui| {
                ui.set_width(W_FORM);
                ui.spacing_mut().item_spacing.y = 0.0;
                let p = ui.painter().clone();
                let (r, _) = ui.allocate_exact_size(vec2(W_FORM, 26.0), Sense::hover());
                parts::text(&p, r.left_center(), Align2::LEFT_CENTER, "New task", W::Bold, 17.0, t.text);
                let (r, _) = ui.allocate_exact_size(vec2(W_FORM, 20.0), Sense::hover());
                let note = "Claude Code starts in the folder and works until it needs you.";
                parts::text(&p, r.left_center(), Align2::LEFT_CENTER, note, W::Medium, 12.0, t.muted);
                ui.add_space(14.0);
                let focus = form.focus.take();
                label(ui, t, "Title");
                line(ui, t, Field::Title, &mut form.title, "What the card says, like \"Fix the login test\"", focus);
                ui.add_space(10.0);
                label(ui, t, if recent { "Folder  \u{00b7}  \u{2191}\u{2193} recent folders" } else { "Folder" });
                line(ui, t, Field::Folder, &mut form.folder, "~/Code/project", focus);
                ui.add_space(10.0);
                label(ui, t, "What Claude should do");
                prompt(ui, t, &mut form.prompt, focus);
                ui.add_space(8.0);
                let (r, _) = ui.allocate_exact_size(vec2(W_FORM, 22.0), Sense::hover());
                if let Some(e) = &form.error {
                    parts::text(
                        &p,
                        r.left_center(),
                        Align2::LEFT_CENTER,
                        e,
                        W::Medium,
                        12.0,
                        t.readable(t.love, t.overlay),
                    );
                }
                ui.add_space(6.0);
                let (r, _) = ui.allocate_exact_size(vec2(W_FORM, 24.0), Sense::hover());
                let items = [("Enter", "Start"), ("Ctrl S", "Save to Todo"), ("Tab", "Next field"), ("Esc", "Cancel")];
                parts::hints(&p, t, r.left_center(), &items);
                let start = Rect::from_min_size(pos2(r.max.x - 70.0, r.min.y), vec2(70.0, 24.0));
                let resp = ui.interact(start, Id::unique("new-start"), Sense::click());
                let fill = if resp.hovered() { t.iris.lerp_to_gamma(t.text, 0.12) } else { t.iris };
                p.rect_filled(start, CornerRadius::same(6), fill);
                parts::text(&p, start.center(), Align2::CENTER_CENTER, "Start", W::SemiBold, 12.0, t.on_accent(t.iris));
                if resp.clicked() {
                    submit = Some(true);
                }
            });
        });
    if let Some(s) = submit {
        app.submit_new(s);
    }
}

fn label(ui: &mut Ui, t: &Theme, s: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(W_FORM, 22.0), Sense::hover());
    parts::text(ui.painter(), r.left_center(), Align2::LEFT_CENTER, s, W::Medium, 12.0, t.subtle);
}

fn frame(ui: &mut Ui, t: &Theme, f: Field, h: f32) -> Rect {
    let (r, _) = ui.allocate_exact_size(vec2(W_FORM, h), Sense::hover());
    let focused = ui.memory(|m| m.has_focus(field_id(f)));
    let stroke = if focused { Stroke::new(1.5, t.iris) } else { Stroke::new(1.0, t.hl_med) };
    ui.painter().rect(r, CornerRadius::same(8), t.base.lerp_to_gamma(t.surface, 0.5), stroke, StrokeKind::Inside);
    r
}

fn line(ui: &mut Ui, t: &Theme, f: Field, text: &mut String, hint: &str, focus: Option<Field>) {
    let r = frame(ui, t, f, 36.0);
    let w = if f == Field::Folder { W::MonoMedium } else { W::Medium };
    let edit = TextEdit::singleline(text)
        .id(field_id(f))
        .frame(egui::Frame::NONE)
        .hint_text(RichText::new(hint).font(font(W::Medium, 13.0)).color(t.muted))
        .font(font(w, 13.0))
        .text_color(t.text)
        .align(Align2::LEFT_CENTER)
        .desired_width(r.width() - 24.0);
    let resp = ui.put(r.shrink2(vec2(12.0, 1.0)), edit);
    if focus == Some(f) {
        resp.request_focus();
    }
}

fn prompt(ui: &mut Ui, t: &Theme, text: &mut String, focus: Option<Field>) {
    let r = frame(ui, t, Field::Prompt, 150.0);
    let edit = TextEdit::multiline(text)
        .id(field_id(Field::Prompt))
        .frame(egui::Frame::NONE)
        .hint_text(
            RichText::new("Like you would ask Claude Code. Shift+Enter adds a line.")
                .font(font(W::Medium, 13.0))
                .color(t.muted),
        )
        .font(font(W::Medium, 13.5))
        .text_color(t.text)
        .desired_width(r.width() - 24.0)
        .return_key(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter));
    let inner = Rect::from_min_max(r.min + vec2(12.0, 9.0), r.max - vec2(12.0, 8.0));
    let resp = ui.put(inner, edit);
    if focus == Some(Field::Prompt) {
        resp.request_focus();
    }
}
