//! Starts the tray at login. Linux: ~/.config/autostart/soroi-posts-tray.desktop.

use eframe::egui::Ui;

use crate::theme::Theme;
use crate::theme::parts::switch;
use crate::views::row;

fn path() -> Option<std::path::PathBuf> {
    Some(dirs::config_dir()?.join("autostart").join("soroi-posts-tray.desktop"))
}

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
        "[Desktop Entry]\nType=Application\nName=Posts tray\nComment=Finds threads to answer and fills in the replies you pick\nExec={} --tray\nIcon=soroi-posts\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
        exe.display()
    );
    std::fs::write(&p, body).map_err(|e| e.to_string())
}

pub fn spawn_tray() {
    if let Ok(exe) = std::env::current_exe()
        && let Err(e) = std::process::Command::new(exe).arg("--tray").spawn()
    {
        eprintln!("soroi-posts: cannot start the tray: {e}");
    }
}

pub fn settings(ui: &mut Ui, t: &Theme, demo: bool) {
    let on = path().is_some_and(|p| p.exists());
    let mut problem = None;
    row(ui, t, "Show at login", "The daily run needs it", |ui| {
        if switch(ui, t, on) && !demo {
            problem = set(!on).err();
        }
    });
    if let Some(e) = problem {
        crate::views::problem(ui, t, &e);
    }
}
