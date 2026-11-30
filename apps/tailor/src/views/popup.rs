use eframe::egui::{
    self, Align2, CornerRadius, CursorIcon, Id, Margin, Order, Rect, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, pos2, vec2,
};

use super::apps::app_icon;
use crate::app::{App, Popup};
use crate::draft::Draft;
use crate::sys::xkb::{self, Layout};
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, font};
use crate::worker::Change;

const WIDTH: f32 = 380.0;

/// What a click in the list picked.
enum Pick {
    Font(String),
    Layout(Layout),
    App(String),
}

pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let Some((kind, anchor)) = app.popup.clone() else { return };
    let Some(s) = app.snap.clone() else { return };
    let mut pick = None;
    let screen = ctx.content_rect();
    let below = screen.max.y - anchor.max.y;
    // Near the bottom of the window the list opens upward.
    let up = below < 300.0 && anchor.min.y > below;
    let room = if up { anchor.min.y } else { below };
    let list_h = (room - 110.0).clamp(160.0, 380.0);
    let x = anchor.min.x.min(screen.max.x - WIDTH - 24.0);
    let area = egui::Area::new(Id::unique("popup"))
        .order(Order::Foreground)
        .pivot(if up { Align2::LEFT_BOTTOM } else { Align2::LEFT_TOP })
        .fixed_pos(pos2(x, if up { anchor.min.y - 6.0 } else { anchor.max.y + 6.0 }))
        .show(ctx, |ui| {
            parts::float_frame(t).inner_margin(Margin::same(8)).show(ui, |ui| {
                ui.set_width(WIDTH);
                search(ui, t, &mut app.query);
                ui.add_space(6.0);
                let q = app.query.to_lowercase();
                ScrollArea::vertical().max_height(list_h).auto_shrink([false, true]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    match &kind {
                        Popup::Font { mono } => {
                            let current = crate::sys::fonts::split(if *mono { &s.gtk.mono } else { &s.gtk.font }).0;
                            let list: Vec<_> = s.families.iter().filter(|f| (!*mono || f.mono) && f.name.to_lowercase().contains(&q)).collect();
                            if list.is_empty() {
                                empty(ui, t);
                            }
                            for f in list {
                                if item(ui, t, &f.name, if f.mono { "Mono" } else { "" }, f.name == current, 0.0).clicked() {
                                    pick = Some(Pick::Font(f.name.clone()));
                                }
                            }
                        }
                        Popup::Layout => {
                            let active = xkb::split(&s.input.kb_layout, &s.input.kb_variant);
                            let mut shown = 0;
                            for e in &s.xkb.entries {
                                let code = if e.variant.is_empty() { e.layout.clone() } else { format!("{}:{}", e.layout, e.variant) };
                                let hit = q.is_empty() || e.label.to_lowercase().contains(&q) || code.contains(&q);
                                // With no search, the list shows layouts only. Variants show when searched.
                                if !hit || (q.is_empty() && !e.variant.is_empty()) || shown > 400 {
                                    continue;
                                }
                                shown += 1;
                                let on = active.iter().any(|a| a.layout == e.layout && a.variant == e.variant);
                                let indent = if e.variant.is_empty() { 0.0 } else { 12.0 };
                                if item(ui, t, &e.label, &code, on, indent).clicked() && !on {
                                    pick = Some(Pick::Layout(Layout { layout: e.layout.clone(), variant: e.variant.clone() }));
                                }
                            }
                            if shown == 0 {
                                empty(ui, t);
                            }
                        }
                        Popup::App(cat) => {
                            let Some(c) = s.apps.iter().find(|c| c.cat == *cat) else { return };
                            for a in c.apps.iter().filter(|a| a.matches(&q)) {
                                if app_item(ui, t, app, a, c.current.as_deref() == Some(&a.id)) {
                                    pick = Some(Pick::App(a.id.clone()));
                                }
                            }
                        }
                        Popup::Launch(_) => {
                            let mut shown = 0;
                            for a in s.installed.iter().filter(|a| a.matches(&q)) {
                                shown += 1;
                                if app_item(ui, t, app, a, false) {
                                    pick = Some(Pick::App(a.id.clone()));
                                }
                            }
                            if shown == 0 {
                                empty(ui, t);
                            }
                        }
                    }
                });
            });
        });
    let clicked_outside = ctx.input(|i| i.pointer.any_click())
        && ctx.input(|i| i.pointer.interact_pos()).is_some_and(|pos| !area.response.rect.contains(pos) && !anchor.contains(pos));
    if clicked_outside {
        app.popup = None;
    }
    let Some(pick) = pick else { return };
    app.popup = None;
    match (kind, pick) {
        (Popup::Font { mono }, Pick::Font(f)) => {
            let size = crate::sys::fonts::split(if mono { &s.gtk.mono } else { &s.gtk.font }).1;
            super::fonts::set_font(app, mono, &f, size);
        }
        (Popup::Layout, Pick::Layout(l)) => {
            let mut list = xkb::split(&s.input.kb_layout, &s.input.kb_variant);
            list.push(l);
            super::keyboard::set_layouts(app, &list);
        }
        (Popup::Launch(keys), Pick::App(id)) => {
            if let Some(a) = s.installed.iter().find(|a| a.id == id) {
                app.draft = Some(Draft::new(id, a.command.clone(), keys.as_deref()));
            }
        }
        (Popup::App(cat), Pick::App(id)) => {
            let c = Change::Default(cat, id.clone());
            app.change(
                |x| {
                    if let Some(ch) = x.apps.iter_mut().find(|ch| ch.cat == cat) {
                        ch.current = Some(id);
                    }
                },
                c,
            );
        }
        _ => {}
    }
}

fn search(ui: &mut Ui, t: &Theme, query: &mut String) {
    let id = Id::unique("popup-search");
    let (r, _) = ui.allocate_exact_size(vec2(WIDTH, 34.0), Sense::hover());
    let p = ui.painter().clone();
    p.rect(r, CornerRadius::same(8), t.surface, Stroke::new(1.5, t.iris), StrokeKind::Inside);
    parts::icon(&p, pos2(r.min.x + 16.0, r.center().y), Icon::Search, 14.0, t.iris);
    let hint = egui::RichText::new("Search").font(font(W::Medium, 13.0)).color(t.muted);
    let edit = TextEdit::singleline(query)
        .id(id)
        .frame(egui::Frame::NONE)
        .hint_text(hint)
        .font(font(W::Medium, 13.0))
        .text_color(t.text)
        .desired_width(r.width() - 44.0);
    let resp = ui.put(Rect::from_min_max(pos2(r.min.x + 32.0, r.min.y + 7.0), pos2(r.max.x - 8.0, r.max.y - 7.0)), edit);
    if !resp.has_focus() {
        resp.request_focus();
    }
}

fn row_rect(ui: &mut Ui, h: f32) -> (Rect, egui::Response) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    (r, resp.on_hover_cursor(CursorIcon::PointingHand))
}

fn paint_row(ui: &Ui, t: &Theme, r: Rect, hover: bool, on: bool) {
    let p = ui.painter();
    if on {
        p.rect_filled(r, CornerRadius::same(6), Theme::tint(t.iris, 0.12));
    } else if hover {
        p.rect_filled(r, CornerRadius::same(6), t.hl_med.gamma_multiply(0.7));
    }
}

/// An app row. Returns true when it is clicked.
fn app_item(ui: &mut Ui, t: &Theme, app: &mut App, a: &crate::sys::apps::App, on: bool) -> bool {
    let (r, resp) = row_rect(ui, 44.0);
    // Off-screen rows load no icons.
    if !ui.is_rect_visible(r) {
        return false;
    }
    paint_row(ui, t, r, resp.hovered(), on);
    let ir = Rect::from_center_size(pos2(r.min.x + 22.0, r.center().y), vec2(26.0, 26.0));
    app_icon(ui, t, app, ir, Some((&a.icon, &a.name)));
    let p = ui.painter();
    let n = parts::text(p, pos2(r.min.x + 44.0, r.center().y), Align2::LEFT_CENTER, &a.name, W::SemiBold, 13.0, t.text);
    let id = a.id.trim_end_matches(".desktop");
    let w = parts::text_size(p, id, W::Mono, 10.5).x;
    if n.max.x + w + 40.0 < r.max.x {
        parts::text(p, pos2(n.max.x + 8.0, r.center().y + 0.5), Align2::LEFT_CENTER, id, W::Mono, 10.5, t.muted);
    }
    if on {
        parts::icon(p, pos2(r.max.x - 16.0, r.center().y), Icon::Check, 14.0, t.iris);
    }
    resp.clicked()
}

fn item(ui: &mut Ui, t: &Theme, label: &str, note: &str, on: bool, indent: f32) -> egui::Response {
    let (r, resp) = row_rect(ui, 34.0);
    paint_row(ui, t, r, resp.hovered(), on);
    let p = ui.painter();
    let n = parts::text(p, pos2(r.min.x + 12.0 + indent, r.center().y), Align2::LEFT_CENTER, label, W::SemiBold, 12.5, if on { t.iris } else { t.text });
    if !note.is_empty() && n.max.x < r.max.x - 60.0 {
        parts::text(p, pos2(r.max.x - 32.0, r.center().y), Align2::RIGHT_CENTER, note, W::Mono, 10.5, t.muted);
    }
    if on {
        parts::icon(p, pos2(r.max.x - 14.0, r.center().y), Icon::Check, 13.0, t.iris);
    }
    resp
}

fn empty(ui: &mut Ui, t: &Theme) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::hover());
    parts::text(ui.painter(), r.center(), Align2::CENTER_CENTER, "Nothing matches", W::Medium, 12.0, t.muted);
}
