//! Opens streams in the player and folders in the file manager.

use std::path::Path;
use std::process::{Command, Stdio};

use crate::settings::Player;

fn in_path(bin: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(bin).is_file()))
}

fn spawn(cmd: &mut Command) -> Result<(), String> {
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(|_| ()).map_err(|e| e.to_string())
}

fn system(target: &str) -> Result<(), String> {
    let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    spawn(Command::new(opener).arg(target))
}

/// Plays a stream link. Returns the name of the player that got it.
pub fn play(url: &str, player: Player) -> Result<&'static str, String> {
    let matinee = in_path("matinee");
    match player {
        Player::Matinee | Player::Auto if matinee => spawn(Command::new("matinee").arg(url)).map(|_| "Matinee"),
        Player::Matinee => Err("Matinee is not installed".into()),
        Player::Auto | Player::System => system(url).map(|_| "the default player"),
    }
}

pub fn folder(path: &Path) -> Result<(), String> {
    let dir = if path.is_dir() { path } else { path.parent().unwrap_or(path) };
    system(&dir.to_string_lossy())
}
