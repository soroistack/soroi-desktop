//! Keyboard shortcuts. The README lists them.

use eframe::egui::{Context, Event, Key, Modifiers, ViewportCommand};

use crate::app::App;

fn pressed(ctx: &Context, m: Modifiers, k: Key) -> bool {
    ctx.input_mut(|i| i.consume_key(m, k))
}

fn any(ctx: &Context, keys: &[Key]) -> bool {
    keys.iter().any(|k| pressed(ctx, Modifiers::NONE, *k))
}

pub fn handle(app: &mut App, ctx: &Context) {
    if app.bug.is_open() || app.export.is_some() {
        return;
    }
    // egui turns Ctrl+C into a copy event, not a key press.
    if ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::Copy))) {
        app.copy(ctx);
    }
    if pressed(ctx, Modifiers::CTRL, Key::Q) || pressed(ctx, Modifiers::CTRL, Key::W) {
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }
    if pressed(ctx, Modifiers::NONE, Key::Escape) {
        if app.theme_menu {
            app.theme_menu = false;
        } else if app.grid {
            app.toggle_grid();
        } else if app.fullscreen {
            app.toggle_fullscreen(ctx);
        } else if app.slideshow.is_some() {
            app.slideshow = None;
        } else {
            app.view.reset();
        }
    }

    if any(ctx, &[Key::ArrowRight, Key::PageDown, Key::Space]) {
        app.step(1);
    }
    if any(ctx, &[Key::ArrowLeft, Key::PageUp, Key::Backspace]) {
        app.step(-1);
    }
    if pressed(ctx, Modifiers::NONE, Key::Home) {
        app.go(0);
    }
    if pressed(ctx, Modifiers::NONE, Key::End) {
        app.go(app.folder.images.len().saturating_sub(1));
    }

    if app.grid {
        let n = app.folder.images.len();
        if pressed(ctx, Modifiers::NONE, Key::ArrowUp) && app.index >= app.grid_cols {
            app.go(app.index - app.grid_cols);
        }
        if pressed(ctx, Modifiers::NONE, Key::ArrowDown) && app.index + app.grid_cols < n {
            app.go(app.index + app.grid_cols);
        }
        if pressed(ctx, Modifiers::NONE, Key::Enter) {
            app.toggle_grid();
        }
    }
    if let Some(f) = app.frame {
        let c = f.area.center();
        if any(ctx, &[Key::Plus, Key::Equals]) {
            app.view.zoom_by(&f, 1.25, c);
        }
        if pressed(ctx, Modifiers::NONE, Key::Minus) {
            app.view.zoom_by(&f, 0.8, c);
        }
        if pressed(ctx, Modifiers::NONE, Key::Num0) {
            app.view.reset();
        }
        if pressed(ctx, Modifiers::NONE, Key::Num1) {
            app.view.set_zoom(&f, 1.0, c);
        }
        if pressed(ctx, Modifiers::NONE, Key::Num2) {
            app.view.set_zoom(&f, 2.0, c);
        }
        // Arrow keys pan a zoomed image. Left and right stay for the next image.
        let pan = 80.0;
        if pressed(ctx, Modifiers::NONE, Key::ArrowUp) {
            app.view.drag(&f, eframe::egui::vec2(0.0, pan));
        }
        if pressed(ctx, Modifiers::NONE, Key::ArrowDown) {
            app.view.drag(&f, eframe::egui::vec2(0.0, -pan));
        }
    }

    if pressed(ctx, Modifiers::SHIFT, Key::R) {
        app.view.turn(false);
    } else if pressed(ctx, Modifiers::NONE, Key::R) {
        app.view.turn(true);
    }
    if any(ctx, &[Key::F, Key::F11]) {
        app.toggle_fullscreen(ctx);
    }
    if pressed(ctx, Modifiers::NONE, Key::I) {
        app.toggle_details();
    }
    if pressed(ctx, Modifiers::NONE, Key::T) {
        app.toggle_strip();
    }
    if pressed(ctx, Modifiers::NONE, Key::G) {
        app.toggle_grid();
    }
    if any(ctx, &[Key::S, Key::F5]) {
        app.toggle_slideshow();
    }
    if pressed(ctx, Modifiers::NONE, Key::E) {
        app.open_export();
    }
    if pressed(ctx, Modifiers::NONE, Key::Delete) {
        app.trash();
    }
}
