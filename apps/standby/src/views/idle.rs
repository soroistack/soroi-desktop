use eframe::egui::{Align2, Rect, Sense, Ui, UiBuilder, pos2, vec2};

use super::{card, clipped, note};
use crate::app::App;
use crate::model::{Source, Step, duration, step_preset};
use crate::sys::hypridle;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W};

const COL: f32 = 128.0;
const GAP: f32 = 10.0;

fn hint(step: Step) -> &'static str {
    match step {
        Step::Dim => "Lowers the backlight first",
        Step::Lock => "Runs the lock command",
        Step::ScreenOff => "Turns the displays off",
        Step::Suspend => "Sleeps the whole machine",
    }
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(snap) = app.snap.clone() else { return };
    card(ui, t, Icon::Moon, "When idle", "Timers since the last key press or mouse move", |ui| {
        if cfg!(not(target_os = "macos")) {
            keep_awake(ui, t, app, snap.awake);
        }
        let col = if ui.available_width() < 480.0 { 112.0 } else { COL };
        header(ui, t, snap.on_ac, col);
        let live = app.live().map(|c| c.idle).unwrap_or_default();
        // macOS has timers for the screen and for sleep only.
        let steps: &[Step] = if cfg!(target_os = "macos") { &[Step::ScreenOff, Step::Suspend] } else { &Step::ALL };
        for &step in steps {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
            let text_w = r.width() - 2.0 * col - GAP - 8.0;
            clipped(ui, pos2(r.min.x, r.center().y - 8.0), step.label(), W::Medium, 13.0, t.text, text_w);
            clipped(ui, pos2(r.min.x, r.center().y + 10.0), hint(step), W::Medium, 11.5, t.muted, text_w);
            for src in Source::ALL {
                let x = if src == Source::Plugged { r.max.x - 2.0 * col - GAP } else { r.max.x - col };
                let cell = Rect::from_min_size(pos2(x, r.center().y - 15.0), vec2(col, 30.0));
                let secs = app.draft.idle.get(step, src);
                let changed = secs != live.get(step, src);
                let free = app.busy.is_none();
                let dir = ui
                    .scope_builder(UiBuilder::new().max_rect(cell), |ui| {
                        parts::stepper(ui, t, &duration(secs), free && secs != 30, free && secs != 0, changed, col)
                    })
                    .inner;
                if dir != 0 {
                    app.draft.idle.set(step, src, step_preset(secs, dir));
                }
            }
        }
        if cfg!(target_os = "macos") {
            note(ui, t, "Saved with pmset. Applying asks for your password. Timers round up to whole minutes.", None);
            return;
        }
        let path = hypridle::path();
        let home = dirs::home_dir().map(|h| h.to_string_lossy().to_string()).unwrap_or_default();
        let shown = path.to_string_lossy().replacen(&home, "~", 1);
        if !snap.idle_running {
            note(ui, t, "hypridle is not running, so these timers do nothing yet. Start it from your Hyprland config.", Some(t.gold));
        }
        let first = if snap.idle_file { "" } else { " Standby creates it on Apply." };
        note(ui, t, &format!("Saved in {shown}. Your general block and other listeners stay.{first}"), None);
    });
}

fn keep_awake(ui: &mut Ui, t: &Theme, app: &mut App, on: bool) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
    let hint = if on { "Timers are paused until you turn this off, log out or restart" } else { "Pauses all timers below, for a game or a film" };
    let text_w = r.width() - 34.0 - GAP;
    clipped(ui, pos2(r.min.x, r.center().y - 8.0), "Keep awake", W::Medium, 13.0, t.text, text_w);
    clipped(ui, pos2(r.min.x, r.center().y + 10.0), hint, W::Medium, 11.5, if on { t.gold } else { t.muted }, text_w);
    let at = Rect::from_center_size(pos2(r.max.x - 17.0, r.center().y), vec2(34.0, 20.0));
    if ui.scope_builder(UiBuilder::new().max_rect(at), |ui| parts::switch(ui, t, on)).inner.clicked() {
        app.keep_awake(ui.ctx(), !on);
    }
    ui.add_space(26.0);
}

fn header(ui: &mut Ui, t: &Theme, on_ac: Option<bool>, col: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    let p = ui.painter();
    for (src, name, ic) in [(Source::Plugged, "Plugged in", Icon::Plug), (Source::Battery, "On battery", Icon::Battery)] {
        let x = if src == Source::Plugged { r.max.x - 2.0 * col - GAP } else { r.max.x - col };
        let now = on_ac == Some(src == Source::Plugged);
        let c = if now { t.iris } else { t.subtle };
        let ts = parts::text_size(p, name, W::SemiBold, 12.0);
        let left = x + (col - ts.x - 20.0) / 2.0;
        parts::icon(p, pos2(left + 7.0, r.center().y), ic, 14.0, c);
        parts::text(p, pos2(left + 20.0, r.center().y), Align2::LEFT_CENTER, name, W::SemiBold, 12.0, c);
    }
}
