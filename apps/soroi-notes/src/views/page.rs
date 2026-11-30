use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, CornerRadius, CursorIcon, Id, Key, Rect, Sense, TextEdit, Ui, UiBuilder, pos2, vec2};

use crate::app::Notes;
use crate::editor;
use crate::format;
use crate::theme::{Theme, W, font, parts};
use crate::views::{Action, kbd, mod_key, primary_button};

const COLUMN: f32 = 720.0;
const BAR: f32 = 52.0;

pub fn show(ui: &mut Ui, t: &Theme, n: &mut Notes, actions: &mut Vec<Action>) {
    let full = ui.max_rect();
    // Web and share links need the page on the server.
    let cloud = n.account.is_some() || matches!(n.worker.backend, crate::backend::Backend::Demo(_));
    let Notes {
        open,
        pages,
        images,
        opening,
        loaded,
        ..
    } = n;
    let Some(o) = open.as_mut() else {
        empty(ui, t, full, pages.is_empty(), *loaded, opening.is_some(), actions);
        return;
    };

    // Top bar: save state on the left, page actions on the right.
    let bar = Rect::from_min_size(full.min, vec2(full.width(), BAR));
    let status = if o.read_only && !o.dirty() {
        ("Read-only here", t.gold)
    } else if let Some(e) = &o.save_error {
        (e.as_str(), t.love)
    } else if !o.uploads.is_empty() {
        ("Uploading image…", t.subtle)
    } else if o.in_flight.is_some() {
        ("Saving…", t.subtle)
    } else if o.dirty() {
        ("Edited", t.subtle)
    } else {
        ("Saved", t.muted)
    };
    let status_text = if status.0 == "Saved" {
        format!("Saved {}", format::relative(&o.updated_at, format::now()))
    } else {
        status.0.to_string()
    };
    let status_text = parts::fit(ui.painter(), &status_text, W::Medium, 12.5, bar.width() - 220.0);
    let c = if status.1 == t.love { t.readable(t.love, t.base) } else { status.1 };
    parts::text(
        ui.painter(),
        pos2(bar.min.x + 24.0, bar.center().y),
        Align2::LEFT_CENTER,
        &status_text,
        W::Medium,
        12.5,
        c,
    );

    let mut x = bar.max.x - 16.0;
    let mut button = |ui: &mut Ui, key: &str, icon: parts::Icon, on: bool, alert: bool, tip: &str| {
        x -= 32.0;
        let r = Rect::from_min_size(pos2(x, bar.center().y - 15.0), vec2(30.0, 30.0));
        x -= 4.0;
        parts::icon_button(ui, t, Id::unique(("bar", key)), r, icon, on, alert)
            .on_hover_text(tip)
            .clicked()
    };
    let deleting = o.confirm_delete.is_some_and(|at| at.elapsed() < Duration::from_secs(4));
    if button(
        ui,
        "delete",
        parts::Icon::Trash,
        false,
        deleting,
        if deleting { "Click again to delete" } else { "Delete page" },
    ) {
        if deleting {
            actions.push(Action::Delete(o.id.clone()));
        } else {
            o.confirm_delete = Some(Instant::now());
        }
    }
    if deleting {
        ui.ctx().request_repaint_after(Duration::from_millis(500));
        parts::text(
            ui.painter(),
            pos2(x - 4.0, bar.center().y),
            Align2::RIGHT_CENTER,
            "Click again to delete",
            W::SemiBold,
            12.0,
            t.readable(t.love, t.base),
        );
    } else {
        if cloud && button(ui, "web", parts::Icon::External, false, false, "Open on the web") {
            actions.push(Action::OpenWeb(o.id.clone()));
        }
        let shared = o.share_id.is_some();
        if cloud
            && button(
                ui,
                "share",
                parts::Icon::Link,
                shared,
                false,
                if shared {
                    "Shared. Click to turn the link off"
                } else {
                    "Share a read-only link"
                },
            )
        {
            actions.push(Action::Share(o.id.clone(), !shared));
        }
        if !o.read_only && button(ui, "image", parts::Icon::Image, false, false, "Add an image") {
            actions.push(Action::PickImage);
        }
    }

    // The page column, scrolling under the bar.
    let area = Rect::from_min_max(pos2(full.min.x, full.min.y + BAR), full.max);
    let mut child = ui.new_child(UiBuilder::new().max_rect(area));
    let ui = &mut child;
    egui::ScrollArea::vertical().id_salt(("page", &o.id)).auto_shrink([false, false]).show(ui, |ui| {
        let w = COLUMN.min(ui.available_width() - 64.0).max(240.0);
        let side = ((ui.available_width() - w) / 2.0).max(24.0);
        ui.horizontal(|ui| {
            ui.add_space(side);
            ui.vertical(|ui| {
                ui.set_width(w);
                ui.add_space(18.0);
                let title_id = Id::unique(("title", &o.id));
                let title = ui.add(
                    TextEdit::singleline(&mut o.title)
                        .id(title_id)
                        .frame(egui::Frame::NONE)
                        .margin(vec2(0.0, 0.0))
                        .font(font(W::SemiBold, 30.0))
                        .text_color(t.text)
                        .hint_text("Untitled")
                        .desired_width(f32::INFINITY)
                        .char_limit(200),
                );
                if o.focus_title {
                    title.request_focus();
                    o.focus_title = false;
                }
                if title.changed() {
                    o.rev += 1;
                    o.edited_at = Instant::now();
                }
                if title.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    ui.ctx().memory_mut(|m| m.request_focus(editor::editor_id(&o.id)));
                }
                ui.add_space(14.0);

                if o.read_only {
                    egui::Frame::NONE.fill(egui::Color32::TRANSPARENT).stroke(egui::Stroke::new(1.0, crate::theme::Theme::tint(t.gold, 0.5))).corner_radius(10).inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
                        ui.set_width(w - 28.0);
                        ui.label(egui::RichText::new("This page has formatting the desktop app cannot edit yet. Edit the text on the web. The title still saves here.").font(font(W::Medium, 13.0)).color(t.subtle));
                        if ui.add(egui::Label::new(egui::RichText::new("Open on the web").font(font(W::SemiBold, 13.0)).color(t.readable(t.foam, t.base))).sense(Sense::click())).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            actions.push(Action::OpenWeb(o.id.clone()));
                        }
                    });
                    ui.add_space(14.0);
                }

                let input = editor::Input { t, links: &o.links, pages, page_id: &o.id, images, read_only: o.read_only };
                let out = editor::show(ui, &mut o.body, &input);
                if out.changed {
                    o.rev += 1;
                    o.edited_at = Instant::now();
                }
                if let Some(id) = out.open_page {
                    actions.push(Action::Open(id));
                }
                if let Some(url) = out.open_url {
                    crate::signin::open_url(&url);
                }
                if let Some(title) = out.create_page {
                    actions.push(Action::CreateLinked(title));
                }
                for src in out.sources {
                    actions.push(Action::LoadImage(src));
                }

                // Clicking under the text puts the cursor at the end.
                let (rest, resp) = ui.allocate_exact_size(vec2(w, 80.0), Sense::click());
                if resp.clicked() && !o.read_only {
                    let id = editor::editor_id(&o.id);
                    ui.ctx().memory_mut(|m| m.request_focus(id));
                    if let Some(mut s) = TextEdit::load_state(ui.ctx(), id) {
                        let end = o.body.text.chars().count();
                        s.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(end))));
                        TextEdit::store_state(ui.ctx(), id, s);
                    }
                }
                let _ = rest;

                if !o.backlinks.is_empty() {
                    let (r, _) = ui.allocate_exact_size(vec2(w, 26.0), Sense::hover());
                    ui.painter().hline(r.x_range(), r.min.y, egui::Stroke::new(1.0, t.hl_low.lerp_to_gamma(t.hl_med, 0.5)));
                    parts::text(ui.painter(), pos2(r.min.x, r.max.y - 4.0), Align2::LEFT_BOTTOM, "Linked from", W::SemiBold, 12.0, t.muted);
                    ui.add_space(4.0);
                    let now = format::now();
                    for b in &o.backlinks {
                        let (r, resp) = ui.allocate_exact_size(vec2(w, 30.0), Sense::click());
                        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                        if resp.hovered() {
                            ui.painter().rect_filled(r.expand2(vec2(8.0, 0.0)), CornerRadius::same(7), t.hl_low);
                        }
                        let title = if b.title.trim().is_empty() { "Untitled" } else { b.title.as_str() };
                        parts::icon(ui.painter(), pos2(r.min.x + 7.0, r.center().y), parts::Icon::Page, 13.0, t.muted);
                        parts::text(ui.painter(), pos2(r.min.x + 22.0, r.center().y), Align2::LEFT_CENTER, title, W::Medium, 13.0, t.readable(t.iris, t.base));
                        parts::text(ui.painter(), pos2(r.max.x, r.center().y), Align2::RIGHT_CENTER, &format::relative(&b.updated_at, now), W::Medium, 11.5, t.muted);
                        if resp.clicked() {
                            actions.push(Action::Open(b.id.clone()));
                        }
                    }
                }
                ui.add_space(120.0);
            });
        });
    });
}

fn empty(ui: &mut Ui, t: &Theme, full: Rect, no_pages: bool, loaded: bool, opening: bool, actions: &mut Vec<Action>) {
    let w = 340.0;
    let rect = Rect::from_min_size(pos2(full.center().x - w / 2.0, full.center().y - 110.0), vec2(w, 240.0));
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
    let ui = &mut child;
    let (title, body) = if opening || !loaded {
        ("Loading…", "")
    } else if no_pages {
        ("No pages yet", "Start your first page. It saves on this computer.")
    } else {
        ("Pick a page", "Open one on the left, search, or start a new one.")
    };
    let (r, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
    parts::text(ui.painter(), r.center(), Align2::CENTER_CENTER, title, W::SemiBold, 20.0, t.text);
    if body.is_empty() {
        return;
    }
    let (r, _) = ui.allocate_exact_size(vec2(w, 24.0), Sense::hover());
    parts::text(ui.painter(), r.center(), Align2::CENTER_CENTER, body, W::Regular, 13.5, t.subtle);
    ui.add_space(18.0);
    if primary_button(ui, t, "New page", w).clicked() {
        actions.push(Action::NewPage);
    }
    ui.add_space(14.0);
    let (r, resp) = ui.allocate_exact_size(vec2(w, 22.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    parts::text(
        ui.painter(),
        r.center() - vec2(24.0, 0.0),
        Align2::CENTER_CENTER,
        "Search pages",
        W::Medium,
        13.0,
        if resp.hovered() { t.text } else { t.subtle },
    );
    kbd(ui, t, pos2(r.center().x + 52.0, r.center().y), &format!("{} K", mod_key()));
    if resp.clicked() {
        actions.push(Action::Search);
    }
}
