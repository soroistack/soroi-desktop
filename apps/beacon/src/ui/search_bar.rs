use eframe::egui::{
    self, Align2, CornerRadius, CursorIcon, Frame, Id, Rect, RichText, Sense, Stroke, TextEdit, Ui, pos2, vec2,
};

use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, font, motion};

pub const H: f32 = 58.0;
pub const INPUT_ID: &str = "beacon-input";

pub enum Trailing<'a> {
    Hint(&'a str, &'a str),
    Tag(&'a str),
}

#[derive(Default)]
pub struct Bar {
    pub back: bool,
    pub changed: bool,
}

/// The big text field at the top. Pages put a back arrow before it.
pub fn show(
    ui: &mut Ui,
    t: &Theme,
    text: &mut String,
    hint: &str,
    back: bool,
    trailing: Option<Trailing>,
    focus: bool,
) -> Bar {
    let rect = ui.max_rect();
    let p = ui.painter().clone();
    let mut out = Bar::default();
    let mut x = rect.min.x + 20.0;
    if back {
        let r = Rect::from_center_size(pos2(x + 13.0, rect.center().y), vec2(28.0, 28.0));
        let resp = ui.interact(r, Id::unique("beacon-back"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
        p.rect_filled(r, CornerRadius::same(7), t.overlay.gamma_multiply(0.6 + 0.4 * hover));
        parts::icon(&p, r.center(), Icon::Back, 15.0, t.subtle.lerp_to_gamma(t.text, hover));
        out.back = resp.clicked();
        x += 40.0;
    }
    let mut right = rect.max.x - 20.0;
    match trailing {
        Some(Trailing::Hint(label, key)) => {
            let k = parts::kbd_size(&p, key);
            let kr = parts::kbd(&p, t, pos2(right - k.x, rect.center().y), key);
            let lr = parts::text(
                &p,
                pos2(kr.min.x - 8.0, rect.center().y),
                Align2::RIGHT_CENTER,
                label,
                W::Medium,
                12.0,
                t.muted,
            );
            right = lr.min.x - 16.0;
        }
        Some(Trailing::Tag(s)) => {
            let w = parts::text_size(&p, s, W::MonoMedium, 11.0).x + 16.0;
            let r = parts::tag(&p, t, pos2(right - w, rect.center().y), s, t.subtle, true);
            right = r.min.x - 16.0;
        }
        None => {}
    }
    let row_h = ui.ctx().fonts_mut(|f| f.row_height(&font(W::Medium, 17.0)));
    let input = Rect::from_min_max(
        pos2(x, rect.center().y - row_h / 2.0),
        pos2(right.max(x + 40.0), rect.center().y + row_h / 2.0),
    );
    let edit = TextEdit::singleline(text)
        .id(Id::unique(INPUT_ID))
        .font(font(W::Medium, 17.0))
        .text_color(t.text)
        .hint_text(RichText::new(hint).font(font(W::Medium, 17.0)).color(t.muted))
        .frame(Frame::NONE)
        .desired_width(input.width());
    let resp = ui.put(input, edit);
    if focus && !resp.has_focus() {
        resp.request_focus();
    }
    out.changed = resp.changed();
    p.hline(rect.x_range(), rect.max.y - 0.5, Stroke::new(1.0, t.hl_med.gamma_multiply(0.8)));
    out
}

/// Moves the text cursor to the end, after code sets the text.
pub fn cursor_to_end(ctx: &egui::Context, text: &str) {
    let id = Id::unique(INPUT_ID);
    if let Some(mut state) = egui::TextEdit::load_state(ctx, id) {
        let end = egui::text::CCursor::new(text.chars().count());
        state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
        state.store(ctx, id);
    }
}
