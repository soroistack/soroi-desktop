//! Keys, close to mpv and VLC. The list in the info panel comes from `HELP`.

use eframe::egui::{self, Key, Modifiers, ViewportCommand};

use crate::app::{App, Panel};
use crate::player::Kind;
use crate::views::panel;

pub const HELP: &[(&str, &str)] = &[
    ("Space, K", "Play or pause"),
    ("← →", "Back or ahead 5 s, Shift 1 s, Ctrl 60 s"),
    ("↑ ↓, wheel", "Volume, up to 150 %"),
    ("M", "Mute"),
    ("F, double click", "Fullscreen"),
    ("[ ]", "Slower or faster, Backspace resets"),
    (", .", "One frame back or ahead"),
    ("L", "Loop from A to B, Shift+L repeats the file"),
    ("N, Shift+N", "Next or previous file"),
    ("J, A", "Next subtitle or audio track"),
    ("V", "Subtitles on or off"),
    ("Z X", "Subtitle delay"),
    ("Shift+F, Shift+G", "Subtitle size"),
    ("Ctrl+- Ctrl+=", "Audio delay"),
    ("S", "Save the frame to Pictures"),
    ("T, P, I", "Tracks, playlist, info"),
    ("O, Ctrl+V", "Open a file, play a copied link"),
    ("Esc, Ctrl+W", "Back to the start screen"),
    ("Q", "Quit"),
];

pub fn handle(app: &mut App, ctx: &egui::Context) {
    if app.bug.is_open() || ctx.memory(|m| m.focused().is_some()) {
        return;
    }
    let keys: Vec<(Key, Modifiers)> = ctx.input(|i| {
        i.events
            .iter()
            .filter_map(|e| match e {
                egui::Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
                _ => None,
            })
            .collect()
    });
    for (key, m) in keys {
        press(app, ctx, key, m);
    }
}

fn press(app: &mut App, ctx: &egui::Context, key: Key, m: Modifiers) {
    let ctrl = m.command || m.ctrl;
    match (key, ctrl, m.shift) {
        (Key::O, _, _) => return app.pick_media(ctx),
        (Key::Q, _, _) => return ctx.send_viewport_cmd(ViewportCommand::Close),
        _ => {}
    }
    if app.loaded.is_none() {
        return start_screen(app, key);
    }
    if app.panel.is_some() && panel_key(app, ctx, key) {
        return;
    }
    let Some(p) = &app.player else { return };
    match (key, ctrl, m.shift) {
        (Key::Space | Key::K, false, _) => p.toggle_pause(),
        (Key::ArrowLeft, c, s) => p.seek_by(-step(c, s)),
        (Key::ArrowRight, c, s) => p.seek_by(step(c, s)),
        (Key::Home, ..) => p.seek_to(0.0),
        (Key::ArrowUp, ..) => app.change_volume(5.0),
        (Key::ArrowDown, ..) => app.change_volume(-5.0),
        (Key::Num0, false, _) => app.change_volume(2.0),
        (Key::Num9, false, _) => app.change_volume(-2.0),
        (Key::M, false, _) => app.toggle_mute(),
        (Key::F, false, false) | (Key::F11, ..) => app.toggle_fullscreen(ctx),
        (Key::Escape, ..) => {
            if app.panel.is_some() {
                app.panel = None;
            } else if app.fullscreen {
                app.toggle_fullscreen(ctx);
            } else {
                app.close_file(ctx);
            }
        }
        (Key::OpenBracket, ..) => {
            let v = p.status.speed / 1.1;
            app.set_speed(v)
        }
        (Key::CloseBracket, ..) => {
            let v = p.status.speed * 1.1;
            app.set_speed(v)
        }
        (Key::Backspace, ..) => app.set_speed(1.0),
        (Key::Period, ..) => p.frame_step(true),
        (Key::Comma, ..) => p.frame_step(false),
        (Key::L, false, false) => app.ab_loop(),
        (Key::L, false, true) => app.toggle_loop_file(),
        (Key::N, false, false) | (Key::PageDown, ..) => app.next(),
        (Key::N, false, true) | (Key::PageUp, ..) => app.prev(),
        (Key::J, false, _) => app.cycle_track(Kind::Sub),
        (Key::A, false, _) => app.cycle_track(Kind::Audio),
        (Key::V, false, _) => app.toggle_subs(),
        (Key::Z, false, _) => app.nudge_sub_delay(-0.1),
        (Key::X, false, _) => app.nudge_sub_delay(0.1),
        (Key::G, false, true) => app.nudge_sub_scale(0.1),
        (Key::F, false, true) => app.nudge_sub_scale(-0.1),
        (Key::Minus, true, _) => app.nudge_audio_delay(-0.1),
        (Key::Equals | Key::Plus, true, _) => app.nudge_audio_delay(0.1),
        (Key::S, false, _) => app.screenshot(),
        (Key::T, false, _) => app.toggle_panel(Panel::Tracks),
        (Key::P, false, _) => app.toggle_panel(Panel::Playlist),
        (Key::I, false, _) => app.toggle_panel(Panel::Info),
        (Key::W, true, _) => app.close_file(ctx),
        (Key::C, true, _) => app.copy_link(ctx),
        _ => return,
    }
    app.moved_at = std::time::Instant::now();
}

fn step(ctrl: bool, shift: bool) -> f64 {
    if ctrl {
        60.0
    } else if shift {
        1.0
    } else {
        5.0
    }
}

/// Up and Down pick a recent file, Enter plays it, Delete takes it off the list.
fn start_screen(app: &mut App, key: Key) {
    let recent: Vec<String> =
        app.history.recent(crate::views::empty::RECENT).iter().map(|e| e.source.clone()).collect();
    if recent.is_empty() {
        return;
    }
    let n = recent.len();
    app.recent_sel = app.recent_sel.min(n - 1);
    match key {
        Key::ArrowDown | Key::J => app.recent_sel = (app.recent_sel + 1) % n,
        Key::ArrowUp | Key::K => app.recent_sel = (app.recent_sel + n - 1) % n,
        Key::Enter | Key::Space => {
            let src = recent[app.recent_sel].clone();
            app.open(&[src]);
        }
        Key::Delete => {
            app.history.remove(&recent[app.recent_sel]);
            app.history.save();
        }
        _ => {}
    }
}

/// Moves in the open panel. Returns false for keys the panel does not use.
fn panel_key(app: &mut App, ctx: &egui::Context, key: Key) -> bool {
    let rows = panel::rows(app);
    let picks: Vec<usize> = rows.iter().enumerate().filter(|(_, r)| r.selectable()).map(|(i, _)| i).collect();
    if picks.is_empty() {
        return false;
    }
    let at = picks.iter().position(|&i| i == app.panel_sel).unwrap_or(0);
    let row = &rows[picks[at]];
    match key {
        Key::ArrowDown => {
            app.panel_sel = picks[(at + 1) % picks.len()];
            app.panel_scroll = true;
        }
        Key::ArrowUp => {
            app.panel_sel = picks[(at + picks.len() - 1) % picks.len()];
            app.panel_scroll = true;
        }
        Key::Enter => {
            app.panel_sel = picks[at];
            if let Some(a) = row.action() {
                panel::act(app, ctx, a);
            }
        }
        Key::ArrowLeft | Key::ArrowRight => {
            let Some((minus, plus)) = row.steps() else { return false };
            panel::act(app, ctx, if key == Key::ArrowLeft { minus } else { plus });
        }
        _ => return false,
    }
    true
}
