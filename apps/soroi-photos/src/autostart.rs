//! Starts the backup at login. Linux: ~/.config/autostart/soroi-photos-tray.desktop. macOS: Homebrew's
//! `brew services start soroi-photos` runs the menu bar item instead.

use eframe::egui::{RichText, Ui};

use crate::theme::Theme;

#[cfg(target_os = "linux")]
fn path() -> Option<std::path::PathBuf> {
    Some(dirs::config_dir()?.join("autostart").join("soroi-photos-tray.desktop"))
}

#[cfg(target_os = "linux")]
pub fn is_on() -> bool {
    path().is_some_and(|p| p.exists())
}

#[cfg(not(target_os = "linux"))]
pub fn is_on() -> bool {
    false
}

#[cfg(target_os = "linux")]
pub fn set(on: bool) -> Result<(), String> {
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
        "[Desktop Entry]\nType=Application\nName=Photos backup\nComment=Backs up photo folders to Soroi Photos from the tray\nExec={} --tray\nIcon=soroi-photos\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
        exe.display()
    );
    std::fs::write(&p, body).map_err(|e| e.to_string())
}

#[cfg(not(target_os = "linux"))]
pub fn set(_on: bool) -> Result<(), String> {
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn settings(ui: &mut Ui, t: &Theme, demo: bool) {
    let mut on = is_on() || demo;
    if ui.checkbox(&mut on, "Back up in the tray at login").changed()
        && !demo
        && let Err(e) = set(on)
    {
        ui.colored_label(t.love, e);
    }
    ui.label(
        RichText::new("The backup runs in the tray, also when this window is closed. Quit it from the tray menu.")
            .color(t.subtle),
    );
}

#[cfg(not(target_os = "linux"))]
pub fn settings(ui: &mut Ui, t: &Theme, _demo: bool) {
    ui.label(
        RichText::new(
            "The backup runs in the menu bar. Keep it running at login with `brew services start soroi-photos`.",
        )
        .color(t.subtle),
    );
}
