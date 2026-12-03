use eframe::egui::Ui;

use super::{card, chips, label, note};
use crate::app::App;
use crate::model::{LID_ACTIONS, Lid, lid_label};
use crate::theme::Theme;
use crate::theme::parts::Icon;

/// Picks one of the three lid settings.
type Field = fn(&mut Lid) -> &mut String;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(snap) = app.snap.clone() else { return };
    // macOS always sleeps when the lid closes, unless a screen, keyboard and power are plugged in.
    if cfg!(target_os = "macos") {
        return;
    }
    card(ui, t, Icon::Laptop, "Closing the lid", "What systemd-logind does", |ui| {
        if snap.logind.lid.is_none() {
            note(ui, t, "Cannot read logind over D-Bus. Showing its defaults.", Some(t.gold));
        }
        let live = app.live().map(|c| c.lid.clone()).unwrap_or_default();
        let rows: [(&str, &str, Field); 3] = [
            ("On battery", "", |l| &mut l.battery),
            ("Plugged in", "", |l| &mut l.plugged),
            ("With a screen plugged in", "Hyprland turns the laptop screen off", |l| &mut l.docked),
        ];
        for (name, hint, field) in rows {
            let now = field(&mut app.draft.lid).clone();
            let was = field(&mut live.clone()).clone();
            let mut keys: Vec<&str> = LID_ACTIONS.iter().map(|(k, _)| *k).filter(|k| *k != "hibernate" || snap.logind.can_hibernate || now == *k).collect();
            if !keys.contains(&now.as_str()) {
                keys.push(now.as_str());
            }
            let note_text = if now != was { Some("changed") } else { Some(hint).filter(|h| !h.is_empty()) };
            label(ui, t, name, note_text);
            let labels: Vec<_> = keys.iter().map(|k| (lid_label(k), *k == now)).collect();
            if let Some(i) = chips(ui, t, &labels, app.busy.is_none()) {
                *field(&mut app.draft.lid) = keys[i].to_string();
            }
        }
        note(ui, t, "Lock uses hypridle's lock command. Applying asks for your password.", None);
    });
}
