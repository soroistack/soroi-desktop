//! Starts the tray at login. Linux: ~/.config/autostart/soroi-time-tray.desktop. macOS: Homebrew's
//! `brew services start soroi-time` runs the menu bar item instead.

use eframe::egui::{RichText, Ui};

use crate::theme::Theme;

#[cfg(target_os = "linux")]
fn path() -> Option<std::path::PathBuf> {
    Some(dirs::config_dir()?.join("autostart").join("soroi-time-tray.desktop"))
}

#[cfg(target_os = "linux")]
fn set(on: bool) -> Result<(), String> {
    let p = path().ok_or("No config folder.")?;
    if !on {
        return match std::fs::remove_file(&p) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        };
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let body = format!(
        "[Desktop Entry]\nType=Application\nName=Time tray\nComment=The Soroi Time timer in the tray\nExec={} --tray\nIcon=soroi-time\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
        exe.display()
    );
    std::fs::write(&p, body).map_err(|e| e.to_string())
}

pub fn spawn_tray() {
    if let Ok(exe) = std::env::current_exe()
        && let Err(e) = std::process::Command::new(exe).arg("--tray").spawn()
    {
        eprintln!("soroi-time: cannot start the tray: {e}");
    }
}

#[cfg(target_os = "linux")]
pub fn settings(ui: &mut Ui, t: &Theme, demo: bool) {
    let mut on = path().is_some_and(|p| p.exists());
    if ui.checkbox(&mut on, "Show Time in the tray at login").changed()
        && !demo
        && let Err(e) = set(on)
    {
        ui.colored_label(t.love, e);
    }
    ui.label(RichText::new("The tray shows when the timer runs and starts or stops it from its menu.").color(t.subtle));
    if ui.button("Show in the tray now").clicked() && !demo {
        spawn_tray();
    }
}

#[cfg(not(target_os = "linux"))]
pub fn settings(ui: &mut Ui, t: &Theme, demo: bool) {
    ui.label(
        RichText::new("Keep the timer in the menu bar with `brew services start soroi-time`, or run `soroi-time --tray`.")
            .color(t.subtle),
    );
    if ui.button("Show in the menu bar now").clicked() && !demo {
        spawn_tray();
    }
}
