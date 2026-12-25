use std::time::Duration;

use eframe::egui::{self, Align2, CornerRadius, CursorIcon, Id, Order, Rect, Sense, Ui, UiBuilder, pos2, vec2};

use crate::app::{App, Search, flush};
use crate::backend::Cmd;
use crate::editor;
use crate::theme::{Choice, Palette, Theme, W, parts};
use crate::views::{Action, page, palette, settings, sidebar, when};

const THEME_ANCHOR: &str = "theme-anchor";

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let ctx = ui.ctx().clone();
    let full = ui.max_rect();
    let mut actions = Vec::new();
    {
        let n = &mut app.notes;
        let folded = sidebar::folded(&ctx);
        let list = n.list || (n.open.is_none() && n.opening.is_none());
        let side_w = match (folded, list) {
            (false, _) => sidebar::WIDTH,
            (true, true) => full.width(),
            (true, false) => 0.0,
        };
        let (side, main) = full.split_left_right_at_x(full.min.x + side_w);
        if side_w > 0.0 {
            let mut s = ui.new_child(UiBuilder::new().max_rect(side));
            sidebar::show(&mut s, t, n, &mut actions);
        }
        if side_w < full.width() {
            let mut m = ui.new_child(UiBuilder::new().max_rect(main));
            page::show(&mut m, t, n, &mut actions);
        }
    }
    images_in(&ctx, app);
    apply(&ctx, app, actions);
}

/// Dropped files and pasted clipboard images go into the open page.
fn images_in(ctx: &egui::Context, app: &mut App) {
    let n = &app.notes;
    let Some(o) = n.open.as_ref().filter(|o| !o.read_only) else {
        return;
    };
    let focused = ctx.memory(|m| m.has_focus(editor::editor_id(&o.id)));
    let mut incoming = editor::dropped_images(ctx);
    if focused && editor::pasted_without_text(ctx) {
        match arboard::Clipboard::new().and_then(|mut c| c.get_image()) {
            Ok(img) => {
                let mut png_bytes = Vec::new();
                let mut enc = png::Encoder::new(&mut png_bytes, img.width as u32, img.height as u32);
                enc.set_color(png::ColorType::Rgba);
                enc.set_depth(png::BitDepth::Eight);
                let ok = enc.write_header().and_then(|mut w| w.write_image_data(&img.bytes)).is_ok();
                if ok {
                    incoming.push((png_bytes, "pasted.png".into()));
                }
            }
            Err(e) => eprintln!("soroi-notes: no image on the clipboard: {e}"),
        }
    }
    for (bytes, name) in incoming {
        app.add_image(ctx, bytes, name);
    }
}

fn apply(ctx: &egui::Context, app: &mut App, actions: Vec<Action>) {
    for a in actions {
        match a {
            Action::Open(id) => app.open(&id),
            Action::NewPage => app.new_page(),
            Action::Settings => app.settings_open = !app.settings_open,
            Action::ToggleTheme(anchor) => {
                app.theme_menu = !app.theme_menu;
                ctx.data_mut(|d| d.insert_temp(Id::unique(THEME_ANCHOR), anchor));
            }
            Action::PickImage => app.pick_image(ctx),
            Action::Plan(id, plan) => app.set_plan(&id, plan),
            Action::List => app.notes.list = true,
            Action::AllPlanned => app.notes.all_planned = !app.notes.all_planned,
            Action::When(anchor) => app.toggle_when(anchor),
            _ => {
                let n = &mut app.notes;
                match a {
                    Action::Search => n.search = if n.search.is_some() { None } else { Some(Search::default()) },
                    Action::NewTitled(title) => {
                        flush(n);
                        n.list = false;
                        n.open_created = Some(title.clone());
                        n.worker.send(Cmd::Create(title));
                    }
                    Action::CreateLinked(title) => n.worker.send(Cmd::Create(title)),
                    Action::Share(id, on) => n.worker.send(Cmd::Share(id, on)),
                    Action::Delete(id) => n.worker.send(Cmd::Remove(id)),
                    Action::OpenWeb(id) => match n.worker.backend.web_url(&id) {
                        Some(url) => crate::signin::open_url(&url),
                        None => {
                            app.toast = Some((
                                "This page is not on Soroi yet. It goes up with the next sync.".into(),
                                std::time::Instant::now(),
                            ))
                        }
                    },
                    Action::LoadImage(src) if n.images.want(&src) => n.worker.image(&src),
                    _ => {}
                }
            }
        }
    }
}

pub fn overlays(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let mut actions = Vec::new();
    if app.notes.search.is_some() {
        palette::show(ctx, t, &mut app.notes, &mut actions);
    }
    when::show(ctx, t, &mut app.notes, &mut actions);
    apply(ctx, app, actions);
    if app.theme_menu {
        theme_menu(ctx, t, app);
    }
    if app.settings_open {
        settings::show(ctx, t, app);
    }
    app.bug.show(ctx, &crate::theme::shared(t));
    if let Some((text, at)) = &app.toast {
        let age = at.elapsed().as_secs_f32();
        if age > 4.0 {
            app.toast = None;
        } else {
            let screen = ctx.content_rect();
            let alpha = ((4.0 - age) / 0.3).min(1.0);
            let w = 16.0 + ctx.fonts_mut(|f| f.layout_no_wrap(text.clone(), crate::theme::font(W::Medium, 13.0), t.text).size().x) + 16.0;
            let w = w.min(screen.width() - 24.0);
            let side_w = if sidebar::folded(ctx) { 0.0 } else { sidebar::WIDTH };
            egui::Area::new(Id::unique("toast"))
                .order(Order::Tooltip)
                .fixed_pos(pos2(screen.center().x - w / 2.0 + side_w / 2.0, screen.max.y - 64.0))
                .show(ctx, |ui| {
                    ui.set_opacity(alpha);
                    ui.set_max_width(w);
                    parts::float_frame(t).inner_margin(egui::Margin::symmetric(16, 10)).show(ui, |ui| {
                        ui.label(egui::RichText::new(text).font(crate::theme::font(W::Medium, 13.0)).color(t.text));
                    });
                });
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}

fn theme_menu(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let anchor: Rect = ctx
        .data(|d| d.get_temp(Id::unique(THEME_ANCHOR)))
        .unwrap_or(Rect::from_min_size(pos2(12.0, 600.0), vec2(30.0, 30.0)));
    let choices: Vec<(Choice, &str)> = std::iter::once((Choice::System, "System"))
        .chain(Palette::ALL.iter().map(|p| (Choice::Fixed(*p), p.label())))
        .collect();
    let h = choices.len() as f32 * 30.0 + 12.0;
    let mut picked = None;
    let area = egui::Area::new(Id::unique("theme-menu"))
        .order(Order::Foreground)
        .fixed_pos(pos2(anchor.min.x, anchor.min.y - h - 8.0))
        .show(ctx, |ui| {
            parts::float_frame(t).inner_margin(6).show(ui, |ui| {
                ui.set_width(200.0);
                for (c, label) in &choices {
                    let (r, resp) = ui.allocate_exact_size(vec2(188.0, 30.0), Sense::click());
                    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                    if resp.hovered() {
                        ui.painter().rect_filled(r, CornerRadius::same(6), t.hl_med);
                    }
                    let on = app.settings.theme == *c;
                    if on {
                        parts::icon(ui.painter(), pos2(r.min.x + 14.0, r.center().y), parts::Icon::Check, 13.0, t.iris);
                    }
                    parts::text(
                        ui.painter(),
                        pos2(r.min.x + 30.0, r.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        W::Medium,
                        13.0,
                        if on { t.text } else { t.subtle },
                    );
                    if resp.clicked() {
                        picked = Some(*c);
                    }
                }
            });
        });
    if let Some(c) = picked {
        app.settings.theme = c;
        app.settings.save();
        app.theme_menu = false;
    }
    let clicked_outside = ctx.input(|i| i.pointer.any_click())
        && ctx
            .input(|i| i.pointer.interact_pos())
            .is_some_and(|p| !area.response.rect.contains(p) && !anchor.contains(p));
    if clicked_outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.theme_menu = false;
    }
}
