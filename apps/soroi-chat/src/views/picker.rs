//! The emoji picker: search, the ones used before, the workspace's own and all standard emojis.

use eframe::egui::{self, Align2, CornerRadius, CursorIcon, Id, Key, Modifiers, Order, Rect, ScrollArea, Sense, Ui, Vec2, pos2, vec2};

use crate::client::Client;
use crate::emoji::{self, Choice};
use crate::theme::{Theme, W, parts};
use crate::views::{Action, PickFor, body, field};

const COLS: usize = 9;
const CELL: f32 = 36.0;
const HEIGHT: f32 = 330.0;
/// Shown as frequently used until the person has used some.
const START: [&str; 18] = [
    "👍", "❤️", "😂", "🎉", "🙏", "👀", "✅", "🔥", "🚀", "😅", "👏", "💯", "🤔", "😍", "🙂", "👋", "☕", "✨",
];

pub struct Picker {
    pub target: PickFor,
    anchor: Rect,
    query: String,
    index: usize,
}

impl Picker {
    pub fn new(target: PickFor, anchor: Rect) -> Picker {
        Picker {
            target,
            anchor,
            query: String::new(),
            index: 0,
        }
    }
}

/// The groups of the list. A search has one group without a title.
fn groups(c: &Client, query: &str) -> Vec<(&'static str, Vec<Choice>)> {
    if !query.trim().is_empty() {
        return vec![("", emoji::search(query, &c.emojis, 90))];
    }
    let by_char = |e: &str| match emoji::all().iter().find(|x| x.char == e) {
        Some(x) => Some(emoji::choice(x)),
        None => c.emojis.iter().map(emoji::custom_choice).find(|x| x.emoji == e),
    };
    let mut used: Vec<Choice> = c.recent.iter().filter_map(|e| by_char(e)).collect();
    used.extend(
        START
            .iter()
            .filter(|e| !c.recent.iter().any(|r| r == *e))
            .filter_map(|e| by_char(e)),
    );
    used.truncate(COLS * 2);
    let mut out = vec![("Frequently used", used)];
    if !c.emojis.is_empty() {
        out.push(("Your workspace", c.emojis.iter().map(emoji::custom_choice).collect()));
    }
    // The demo has no server, so it shows only the emojis that ship with the app.
    let has = |e: &&emoji::Emoji| !c.demo || emoji::bundled(&emoji::noto_key(e.char)).is_some();
    out.extend(emoji::GROUPS.iter().map(|(id, name)| {
        (
            *name,
            emoji::all()
                .iter()
                .filter(|e| e.group == *id)
                .filter(has)
                .map(emoji::choice)
                .collect(),
        )
    }));
    out.retain(|g: &(_, Vec<Choice>)| !g.1.is_empty());
    out
}

pub fn show(ui: &Ui, t: &Theme, c: &Client, s: &mut Picker, actions: &mut Vec<Action>) {
    let ctx = ui.ctx();
    let list = groups(c, &s.query);
    let total: usize = list.iter().map(|g| g.1.len()).sum();
    let hit = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
    let mut moved = true;
    if hit(Key::ArrowRight) {
        s.index += 1;
    } else if hit(Key::ArrowLeft) {
        s.index = s.index.saturating_sub(1);
    } else if hit(Key::ArrowDown) {
        s.index += COLS;
    } else if hit(Key::ArrowUp) {
        s.index = s.index.saturating_sub(COLS);
    } else {
        moved = false;
    }
    s.index = s.index.min(total.saturating_sub(1));
    let enter = hit(Key::Enter);

    let screen = ctx.content_rect();
    let size = vec2(COLS as f32 * CELL + 32.0, HEIGHT + 86.0);
    let x = (s.anchor.min.x).min(screen.max.x - size.x - 12.0).max(screen.min.x + 8.0);
    let above = s.anchor.min.y - size.y - 6.0;
    let y = if above > screen.min.y + 8.0 {
        above
    } else {
        (s.anchor.max.y + 6.0).min(screen.max.y - size.y - 8.0)
    }
    .max(screen.min.y + 8.0);
    let mut picked: Option<Choice> = None;
    let mut shown: Option<Choice> = None;
    let area = egui::Area::new(Id::unique("emoji-picker"))
        .order(Order::Foreground)
        .fixed_pos(pos2(x, y))
        .show(ctx, |ui| {
            parts::float_frame(t).inner_margin(10).show(ui, |ui| {
                ui.set_width(size.x - 20.0);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let f = field(ui, t, Id::unique("emoji-search"), &mut s.query, "Search emojis", false);
                f.request_focus();
                if f.changed() {
                    s.index = 0;
                }
                ui.add_space(8.0);
                ScrollArea::vertical()
                    .id_salt(s.query.is_empty())
                    .max_height(HEIGHT - 40.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let mut at = 0;
                        for (name, items) in &list {
                            if !name.is_empty() {
                                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
                                parts::text(
                                    ui.painter(),
                                    r.left_center() + vec2(5.0, 2.0),
                                    Align2::LEFT_CENTER,
                                    name,
                                    W::SemiBold,
                                    11.5,
                                    t.muted,
                                );
                            }
                            for row in items.chunks(COLS) {
                                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), CELL), Sense::hover());
                                let has = (at..at + row.len()).contains(&s.index);
                                if has && moved {
                                    ui.scroll_to_rect_animation(r.expand(6.0), None, egui::style::ScrollAnimation::none());
                                }
                                if ui.is_rect_visible(r) {
                                    for (i, e) in row.iter().enumerate() {
                                        let cell = Rect::from_min_size(r.min + vec2(i as f32 * CELL, 0.0), Vec2::splat(CELL));
                                        let resp = ui
                                            .interact(cell, Id::unique(("emoji", at + i)), Sense::click())
                                            .on_hover_cursor(CursorIcon::PointingHand);
                                        if resp.hovered() && ui.input(|i| i.pointer.delta() != Vec2::ZERO) {
                                            s.index = at + i;
                                        }
                                        if s.index == at + i {
                                            ui.painter().rect_filled(cell.shrink(1.0), CornerRadius::same(7), t.hl_med);
                                        }
                                        body::picture(ui, t, c, &e.emoji, cell.shrink(6.0));
                                        if resp.clicked() {
                                            picked = Some(e.clone());
                                        }
                                    }
                                }
                                if has {
                                    shown = row.get(s.index - at).cloned();
                                }
                                at += row.len();
                            }
                        }
                        if total == 0 {
                            ui.add_space(20.0);
                            ui.vertical_centered(|ui| ui.label(egui::RichText::new("No emoji with this name").color(t.muted)));
                        }
                    });
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
                if let Some(e) = &shown {
                    let label = parts::fit(ui.painter(), &e.label, W::Medium, 12.5, r.width() - 12.0);
                    parts::text(
                        ui.painter(),
                        r.left_center() + vec2(5.0, 3.0),
                        Align2::LEFT_CENTER,
                        &label,
                        W::Medium,
                        12.5,
                        t.subtle,
                    );
                }
            });
        });
    let choice = picked.or(shown.filter(|_| enter));
    if let Some(e) = choice {
        actions.push(Action::Picked(s.target.clone(), e.emoji));
        return;
    }
    let outside = ctx.input(|i| {
        i.pointer.any_click()
            && i.pointer
                .interact_pos()
                .is_some_and(|p| !area.response.rect.contains(p) && !s.anchor.contains(p))
    });
    if outside {
        actions.push(Action::Close);
    }
}
