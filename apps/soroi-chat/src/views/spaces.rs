use eframe::egui::{Align2, Area, CornerRadius, CursorIcon, Id, Key, Modifiers, Order, Pos2, Rect, Response, Sense, Ui, Vec2, pos2, vec2};

use crate::app::Home;
use crate::client::Client;
use crate::model::Space;
use crate::theme::{Theme, W, motion, parts};
use crate::views::Action;

const WIDTH: f32 = 240.0;
const ROW: f32 = 36.0;

pub fn count(ui: &Ui, t: &Theme, n: u32, right: Pos2) -> f32 {
    let label = if n > 99 { "99+".into() } else { n.to_string() };
    let w = (parts::text_size(ui.painter(), &label, W::SemiBold, 11.0).x + 11.0).max(18.0);
    let b = Rect::from_min_size(right - vec2(w, 9.0), vec2(w, 18.0));
    ui.painter().rect_filled(b, CornerRadius::same(9), t.iris);
    let ink = t.on_accent(t.iris);
    parts::text(ui.painter(), b.center(), Align2::CENTER_CENTER, &label, W::SemiBold, 11.0, ink);
    w
}

pub fn head(ui: &mut Ui, t: &Theme, c: &Client, spaces: &[Space], actions: &mut Vec<Action>) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    ui.painter().rect_filled(r, CornerRadius::same(8), t.hl_low.gamma_multiply(hover));
    parts::brand(ui.painter(), Rect::from_min_size(r.min + vec2(4.0, 5.0), vec2(30.0, 30.0)));
    parts::icon(ui.painter(), pos2(r.max.x - 15.0, r.center().y), parts::Icon::Down, 13.0, t.subtle);
    let waiting = spaces.iter().filter(|s| s.id != c.space.id).map(|s| s.unread).sum();
    let mut right = r.max.x - 28.0;
    if waiting > 0 {
        right -= count(ui, t, waiting, pos2(right, r.center().y)) + 6.0;
    }
    let x = r.min.x + 44.0;
    let name = parts::fit(ui.painter(), &c.space.name, W::SemiBold, 14.0, right - x);
    let p = ui.painter();
    parts::text(p, pos2(x, r.min.y + 12.5), Align2::LEFT_CENTER, &name, W::SemiBold, 14.0, t.text);
    parts::text(p, pos2(x, r.min.y + 29.0), Align2::LEFT_CENTER, "Chat", W::Medium, 12.0, t.muted);
    let tip = if waiting > 0 {
        "New messages in other workspaces"
    } else {
        "Switch workspace"
    };
    if resp.on_hover_text(tip).clicked() {
        actions.push(Action::Spaces(r));
    }
}

fn row(ui: &mut Ui, t: &Theme, picked: bool) -> (Rect, Response) {
    let (r, resp) = ui.allocate_exact_size(vec2(WIDTH, ROW), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered() || picked);
    ui.painter().rect_filled(r, CornerRadius::same(6), t.hl_med.gamma_multiply(hover));
    (r, resp)
}

pub fn menu(ui: &Ui, t: &Theme, anchor: Rect, home: &Home, open: &str, actions: &mut Vec<Action>) {
    let ctx = ui.ctx();
    let id = Id::unique("spaces-menu");
    let n = home.spaces.len();
    let on = home.spaces.iter().position(|s| s.id == open).unwrap_or(0);
    let mut picked: usize = ui.data(|d| d.get_temp(id)).unwrap_or(on);
    let hit = |k| ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
    if n > 0 && hit(Key::ArrowDown) {
        picked = (picked + 1) % n;
    }
    if n > 0 && hit(Key::ArrowUp) {
        picked = (picked + n - 1) % n;
    }
    let mut chosen = hit(Key::Enter).then(|| home.spaces.get(picked)).flatten();
    let area = Area::new(id)
        .order(Order::Foreground)
        .fixed_pos(anchor.left_bottom() + vec2(0.0, 6.0))
        .show(ctx, |ui| {
            parts::float_frame(t).inner_margin(6).show(ui, |ui| {
                ui.set_width(WIDTH);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                for (i, s) in home.spaces.iter().enumerate() {
                    let (r, resp) = row(ui, t, i == picked);
                    let face = Rect::from_center_size(pos2(r.min.x + 20.0, r.center().y), Vec2::splat(22.0));
                    let color = if s.personal() { t.rose } else { t.iris };
                    parts::avatar(ui.painter(), t, face, &s.name, color);
                    let mut right = r.max.x - 10.0;
                    if s.id == open {
                        parts::icon(ui.painter(), pos2(right - 6.0, r.center().y), parts::Icon::Check, 13.0, t.iris);
                        right -= 20.0;
                    } else if s.unread > 0 {
                        right -= count(ui, t, s.unread, pos2(right, r.center().y)) + 6.0;
                    }
                    let x = r.min.x + 40.0;
                    let weight = if s.unread > 0 { W::SemiBold } else { W::Medium };
                    let name = parts::fit(ui.painter(), &s.name, weight, 13.5, right - x);
                    parts::text(
                        ui.painter(),
                        pos2(x, r.center().y),
                        Align2::LEFT_CENTER,
                        &name,
                        weight,
                        13.5,
                        t.text,
                    );
                    if resp.clicked() {
                        chosen = Some(s);
                    }
                }
                if home.one_workspace() {
                    let (r, resp) = row(ui, t, false);
                    parts::icon(ui.painter(), pos2(r.min.x + 20.0, r.center().y), parts::Icon::Plus, 13.0, t.subtle);
                    let at = pos2(r.min.x + 40.0, r.center().y);
                    let label = "Add Personal and the others";
                    parts::text(ui.painter(), at, Align2::LEFT_CENTER, label, W::Medium, 13.0, t.subtle);
                    if resp
                        .on_hover_text("Your sign-in opens only this workspace. Sign in again to open all.")
                        .clicked()
                    {
                        actions.push(Action::Close);
                        actions.push(Action::SignInAgain);
                    }
                }
            });
        });
    ui.data_mut(|d| d.insert_temp(id, picked));
    let outside = ctx.input(|i| {
        let at = i.pointer.interact_pos().filter(|_| i.pointer.any_click());
        at.is_some_and(|p| !area.response.rect.contains(p) && !anchor.contains(p))
    });
    if let Some(s) = chosen {
        actions.push(Action::Close);
        actions.push(Action::Space(s.id.clone()));
    } else if outside {
        actions.push(Action::Close);
    }
    if !actions.is_empty() {
        ui.data_mut(|d| d.remove_temp::<usize>(id));
    }
}
