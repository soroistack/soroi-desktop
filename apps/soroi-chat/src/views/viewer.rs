//! A picture over the whole window. The arrow keys go to the other pictures of the message.

use eframe::egui::{Align2, Color32, CornerRadius, Id, Key, Modifiers, Order, Rect, Sense, Ui, Vec2, pos2, vec2};

use crate::backend::file_path;
use crate::client::Client;
use crate::files::size_label;
use crate::model::Attachment;
use crate::theme::{W, parts};
use crate::views::Action;

pub struct Viewer {
    pub list: Vec<Attachment>,
    pub at: usize,
}

pub fn show(ui: &Ui, c: &Client, v: &mut Viewer, actions: &mut Vec<Action>) {
    let ctx = ui.ctx();
    let n = v.list.len();
    let hit = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
    if hit(Key::ArrowRight) {
        v.at = (v.at + 1).min(n - 1);
    }
    if hit(Key::ArrowLeft) {
        v.at = v.at.saturating_sub(1);
    }
    let screen = ctx.content_rect();
    let f = v.list[v.at].clone();
    eframe::egui::Area::new(Id::unique("viewer"))
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (r, back) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(r, 0.0, Color32::from_black_alpha(246));
            let white = Color32::from_gray(235);
            let grey = Color32::from_gray(160);
            let bar = Rect::from_min_size(r.min, vec2(r.width(), 52.0));
            let name = parts::fit(ui.painter(), &f.name, W::SemiBold, 13.5, r.width() * 0.45);
            let a = parts::text(
                ui.painter(),
                pos2(bar.min.x + 20.0, bar.center().y),
                Align2::LEFT_CENTER,
                &name,
                W::SemiBold,
                13.5,
                white,
            );
            let mut note = size_label(f.size);
            if n > 1 {
                note = format!("{} of {n}, {note}", v.at + 1);
            }
            parts::text(
                ui.painter(),
                pos2(a.max.x + 10.0, bar.center().y),
                Align2::LEFT_CENTER,
                &note,
                W::Regular,
                12.0,
                grey,
            );

            let area = Rect::from_min_max(pos2(r.min.x + 60.0, bar.max.y + 4.0), pos2(r.max.x - 60.0, r.max.y - 24.0));
            match c.pictures.get(&file_path(&f.id)) {
                Some(tex) => {
                    let size = tex.size_vec2();
                    let k = (area.width() / size.x).min(area.height() / size.y).min(1.0);
                    let img = Rect::from_center_size(area.center(), size * k);
                    eframe::egui::Image::new((tex.id(), img.size())).corner_radius(6).paint_at(ui, img);
                    ui.interact(img, Id::unique("viewer-picture"), Sense::click());
                }
                None => {
                    let s = if c.pictures.failed(&file_path(&f.id)) {
                        "This picture does not show here. Try to open it."
                    } else {
                        "Loading…"
                    };
                    parts::text(ui.painter(), area.center(), Align2::CENTER_CENTER, s, W::Regular, 13.5, grey);
                }
            }
            let mut x = bar.max.x - 32.0;
            let mut button = |ui: &mut Ui, ic: parts::Icon, tip: &str, at: Option<eframe::egui::Pos2>| {
                let b = Rect::from_center_size(at.unwrap_or(pos2(x, bar.center().y)), Vec2::splat(34.0));
                if at.is_none() {
                    x -= 40.0;
                }
                let resp = ui
                    .interact(b, Id::unique(("viewer", ic as u8)), Sense::click())
                    .on_hover_cursor(eframe::egui::CursorIcon::PointingHand);
                if resp.hovered() {
                    ui.painter().rect_filled(b, CornerRadius::same(8), Color32::from_white_alpha(28));
                }
                parts::icon(ui.painter(), b.center(), ic, 16.0, white);
                resp.on_hover_text(tip).clicked()
            };
            if button(ui, parts::Icon::X, "Close (Esc)", None) {
                actions.push(Action::Close);
            }
            if button(ui, parts::Icon::External, "Open in the picture viewer (O)", None) || hit(Key::O) {
                actions.push(Action::File(f.clone(), false));
            }
            if button(ui, parts::Icon::Download, "Save to Downloads (S)", None) || hit(Key::S) {
                actions.push(Action::File(f.clone(), true));
            }
            if v.at > 0 && button(ui, parts::Icon::Left, "Previous", Some(pos2(r.min.x + 30.0, r.center().y))) {
                v.at -= 1;
            }
            if v.at + 1 < n && button(ui, parts::Icon::Right, "Next", Some(pos2(r.max.x - 30.0, r.center().y))) {
                v.at += 1;
            }
            if back.clicked() {
                actions.push(Action::Close);
            }
        });
}
