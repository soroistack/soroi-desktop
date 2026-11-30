//! The Ctrl+K search: page titles match at once, full-text hits from the server follow.

use std::time::Instant;

use eframe::egui::{self, Align2, Color32, CornerRadius, CursorIcon, Id, Key, Modifiers, Order, Sense, TextEdit, pos2, vec2};

use crate::app::Notes;
use crate::theme::{Theme, W, font, parts};
use crate::views::Action;

enum Item {
    Page {
        id: String,
        title: String,
        snippet: Option<String>,
    },
    Create(String),
}

fn items(n: &Notes) -> Vec<Item> {
    let Some(s) = &n.search else { return Vec::new() };
    let q = s.query.trim().to_lowercase();
    let mut out: Vec<Item> = Vec::new();
    let page = |id: &str, title: &str, snippet: Option<String>| Item::Page {
        id: id.to_string(),
        title: title.to_string(),
        snippet,
    };
    if q.is_empty() {
        out.extend(n.pages.iter().take(8).map(|p| page(&p.id, &p.title, None)));
        return out;
    }
    out.extend(
        n.pages
            .iter()
            .filter(|p| p.title.to_lowercase().contains(&q))
            .take(6)
            .map(|p| page(&p.id, &p.title, None)),
    );
    if s.sent.to_lowercase() == q {
        for h in &s.hits {
            if !out.iter().any(|i| matches!(i, Item::Page { id, .. } if *id == h.id)) {
                out.push(page(&h.id, &h.title, h.snippet.clone()));
            }
        }
    }
    if !n.pages.iter().any(|p| p.title.trim().to_lowercase() == q) {
        out.push(Item::Create(s.query.trim().to_string()));
    }
    out
}

pub fn show(ctx: &egui::Context, t: &Theme, n: &mut Notes, actions: &mut Vec<Action>) {
    let list = items(n);
    let Some(s) = n.search.as_mut() else { return };
    let count = list.len();
    ctx.input_mut(|i| {
        if count > 0 && i.consume_key(Modifiers::NONE, Key::ArrowDown) {
            s.index = (s.index + 1) % count;
        }
        if count > 0 && i.consume_key(Modifiers::NONE, Key::ArrowUp) {
            s.index = (s.index + count - 1) % count;
        }
    });
    s.index = s.index.min(count.saturating_sub(1));
    let enter = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    let mut chosen = enter.then_some(s.index);

    let screen = ctx.content_rect();
    egui::Area::new(Id::unique("search-dim"))
        .order(Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(r, 0.0, Color32::from_black_alpha(if t.dark { 110 } else { 50 }));
            if resp.clicked() {
                actions.push(Action::Search);
            }
        });
    let w = 580.0_f32.min(screen.width() - 32.0);
    egui::Area::new(Id::unique("search"))
        .order(Order::Foreground)
        .fixed_pos(pos2(screen.center().x - w / 2.0, screen.min.y + 96.0))
        .show(ctx, |ui| {
            parts::float_frame(t).fill(t.surface).inner_margin(8).show(ui, |ui| {
                ui.set_width(w - 16.0);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(26.0, 34.0), Sense::hover());
                    parts::icon(ui.painter(), r.center(), parts::Icon::Search, 15.0, t.subtle);
                    let field = ui.add(
                        TextEdit::singleline(&mut s.query)
                            .id(Id::unique("search-field"))
                            .frame(egui::Frame::NONE)
                            .font(font(W::Medium, 16.0))
                            .hint_text("Search pages or type a new title")
                            .desired_width(f32::INFINITY),
                    );
                    field.request_focus();
                    if field.changed() {
                        s.typed_at = Some(Instant::now());
                        s.index = 0;
                    }
                });
                if count > 0 {
                    ui.add_space(4.0);
                    ui.painter().hline(
                        ui.max_rect().x_range(),
                        ui.cursor().min.y,
                        egui::Stroke::new(1.0, t.hl_low.lerp_to_gamma(t.hl_med, 0.6)),
                    );
                    ui.add_space(6.0);
                }
                for (i, item) in list.iter().enumerate() {
                    let snippet = matches!(item, Item::Page { snippet: Some(_), .. });
                    let h = if snippet { 48.0 } else { 34.0 };
                    let (r, resp) = ui.allocate_exact_size(vec2(w - 16.0, h), Sense::click());
                    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                    if resp.hovered() && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                        s.index = i;
                    }
                    if i == s.index {
                        ui.painter().rect_filled(r, CornerRadius::same(7), t.overlay);
                    }
                    let p = ui.painter();
                    match item {
                        Item::Page { title, snippet, .. } => {
                            let top = if snippet.is_some() { r.min.y + 16.0 } else { r.center().y };
                            parts::icon(p, pos2(r.min.x + 16.0, top), parts::Icon::Page, 14.0, t.muted);
                            let title = if title.trim().is_empty() { "Untitled" } else { title.as_str() };
                            let shown = parts::fit(p, title, W::Medium, 14.0, r.width() - 48.0);
                            parts::text(p, pos2(r.min.x + 34.0, top), Align2::LEFT_CENTER, &shown, W::Medium, 14.0, t.text);
                            if let Some(sn) = snippet {
                                let sn = parts::fit(p, sn, W::Regular, 12.0, r.width() - 48.0);
                                parts::text(
                                    p,
                                    pos2(r.min.x + 34.0, r.min.y + 34.0),
                                    Align2::LEFT_CENTER,
                                    &sn,
                                    W::Regular,
                                    12.0,
                                    t.muted,
                                );
                            }
                        }
                        Item::Create(title) => {
                            parts::icon(
                                p,
                                pos2(r.min.x + 16.0, r.center().y),
                                parts::Icon::Plus,
                                14.0,
                                t.readable(t.foam, t.surface),
                            );
                            let label = parts::fit(
                                p,
                                &format!("Create page \u{201c}{title}\u{201d}"),
                                W::Medium,
                                14.0,
                                r.width() - 48.0,
                            );
                            parts::text(
                                p,
                                pos2(r.min.x + 34.0, r.center().y),
                                Align2::LEFT_CENTER,
                                &label,
                                W::Medium,
                                14.0,
                                t.subtle,
                            );
                        }
                    }
                    if resp.clicked() {
                        chosen = Some(i);
                    }
                }
            });
        });
    match chosen.and_then(|i| list.into_iter().nth(i)) {
        Some(Item::Page { id, .. }) => actions.push(Action::Open(id)),
        Some(Item::Create(title)) => {
            n.search = None;
            actions.push(Action::NewTitled(title));
        }
        None => {}
    }
}
