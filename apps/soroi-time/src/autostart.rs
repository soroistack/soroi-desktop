//! Starts the tray at login. Linux: ~/.config/autostart/soroi-time-tray.desktop. macOS: Homebrew's
//! `brew services start soroi-time` runs the menu bar item instead.

use eframe::egui::Ui;

use crate::theme::Theme;
use crate::theme::parts::{Btn, button};
#[cfg(target_os = "linux")]
use crate::theme::parts::switch;
use crate::views::row;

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
    let on = path().is_some_and(|p| p.exists());
    let mut problem = None;
    row(ui, t, "Show at login", "A stopwatch in the tray. A click opens Time", |ui| {
        if switch(ui, t, on) && !demo {
            problem = set(!on).err();
        }
    });
    if let Some(e) = problem {
        crate::views::problem(ui, t, &e);
    }
    row(ui, t, "Show in the tray now", "Until you log out", |ui| {
        if button(ui, t, "Show", Btn::Secondary, None, None).clicked() && !demo {
            spawn_tray();
        }
    });
}

#[cfg(not(target_os = "linux"))]
pub fn settings(ui: &mut Ui, t: &Theme, demo: bool) {
    row(ui, t, "Show in the menu bar now", "brew services start soroi-time keeps it there", |ui| {
        if button(ui, t, "Show", Btn::Secondary, None, None).clicked() && !demo {
            spawn_tray();
        }
    });
}
