use eframe::egui::Ui;

use super::{card, chips, label, note};
use crate::app::App;
use crate::model::Profile;
use crate::theme::Theme;
use crate::theme::parts::Icon;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(snap) = app.snap.clone() else { return };
    let sub = match &snap.platform_profile {
        _ if cfg!(target_os = "macos") => "Low Power Mode, set apart for battery and charger".to_string(),
        Some(p) => format!("TLP picks one when you plug in or unplug · firmware: {p}"),
        None => "TLP picks one when you plug in or unplug".to_string(),
    };
    card(ui, t, Icon::Bolt, "Power profile", &sub, |ui| {
        if !snap.tlp.installed && cfg!(target_os = "macos") {
            note(ui, t, "This Mac has no Low Power Mode.", Some(t.gold));
            return;
        }
        if !snap.tlp.installed {
            let install = if std::path::Path::new("/usr/bin/apt-get").exists() { "sudo apt install tlp" } else { "pacman -S tlp" };
            note(ui, t, &format!("Install TLP ({install}) and enable tlp.service to switch power profiles."), Some(t.gold));
            return;
        }
        let free = app.busy.is_none();
        label(ui, t, "Right now", Some("Until you plug in or unplug"));
        let now = snap.tlp.now.map(|(p, _)| p);
        let labels: Vec<_> = Profile::ALL.iter().map(|p| (p.label().to_string(), now == Some(*p))).collect();
        if let Some(i) = chips(ui, t, &labels, free) {
            app.switch_now(ui.ctx(), Profile::ALL[i]);
        }
        ui.add_space(4.0);
        let live = app.live().cloned().unwrap_or_default();
        for (name, plugged) in [("When plugged in", true), ("On battery", false)] {
            let draft = if plugged { app.draft.profile_ac } else { app.draft.profile_bat };
            let was = if plugged { live.profile_ac } else { live.profile_bat };
            label(ui, t, name, (draft != was).then_some("changed"));
            let labels: Vec<_> = Profile::ALL.iter().map(|p| (p.label().to_string(), draft == Some(*p))).collect();
            if let Some(i) = chips(ui, t, &labels, free) {
                let slot = if plugged { &mut app.draft.profile_ac } else { &mut app.draft.profile_bat };
                *slot = Some(Profile::ALL[i]);
            }
        }
        if !snap.tlp.overridden.is_empty() {
            let keys = snap.tlp.overridden.join(", ");
            note(ui, t, &format!("/etc/tlp.conf sets {keys}. It wins over Standby, so remove those lines there."), Some(t.gold));
        }
        note(ui, t, "Switching asks for your password.", None);
    });
}
