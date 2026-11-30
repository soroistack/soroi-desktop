mod catalog;
mod hypr;
mod packages;
mod setup;
mod term;
mod theme;

use std::path::PathBuf;

const USAGE: &str = "usage: soroi-setup [options]

Sets up Soroi Desktop in three steps: installs the apps, writes the Hyprland autostart, binds
and window rules, and sets one theme in every app. Without options it asks which apps and
which theme, shows the plan and asks before it changes anything.

  --apps <a,b>     Set up these apps, for example --apps lookout,beacon,latch
  --all            Set up every app
  --theme <name>   system, rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
                   catppuccin-latte, tokyo-night, gruvbox-dark, nord, dracula, or keep
  --source <dir>   Build from a soroi-desktop checkout with scripts/install.sh, not the AUR
  --reinstall      Install apps that are installed already
  --no-install     Skip the install step
  --no-hypr        Skip the Hyprland step
  --no-theme       Skip the theme step
  -n, --dry-run    Show the plan and the Hyprland file, change nothing
  -y, --yes        Do not ask. Needs --apps or --all
  --list           List the apps and what setup does for each
  --remove-hypr    Delete ~/.config/hypr/soroi.lua and its require line
  -h, --help       Show this help
  -V, --version    Show the version

Hyprland: writes ~/.config/hypr/soroi.lua and adds require(\"soroi\") to hyprland.lua, once.
It skips a bind when your config binds that key already, and a daemon your config starts.
Theme: sets theme=<name> in ~/.config/<app>/settings.";

#[derive(Default)]
pub struct Options {
    pub apps: Option<Vec<&'static catalog::App>>,
    /// Some(None) keeps each app's theme.
    pub theme: Option<Option<&'static str>>,
    pub source: Option<PathBuf>,
    pub reinstall: bool,
    pub no_install: bool,
    pub no_hypr: bool,
    pub no_theme: bool,
    pub dry_run: bool,
    pub yes: bool,
}

enum Mode {
    Setup(Options),
    List,
    RemoveHypr,
}

fn parse(args: &[String]) -> Result<Mode, String> {
    let mut o = Options::default();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = || it.next().cloned().ok_or(format!("{a} needs a value"));
        match a.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            "-V" | "--version" => {
                println!("soroi-setup {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "--list" => return Ok(Mode::List),
            "--remove-hypr" => return Ok(Mode::RemoveHypr),
            "--all" => o.apps = Some(catalog::APPS.iter().collect()),
            "--apps" => {
                let v = value()?;
                let apps = v
                    .split(',')
                    .filter(|n| !n.trim().is_empty())
                    .map(|n| catalog::find(n).ok_or(format!("unknown app {n}. See soroi-setup --list.")))
                    .collect::<Result<Vec<_>, _>>()?;
                o.apps = Some(apps);
            }
            "--theme" => {
                let v = value()?;
                o.theme = Some(if v == "keep" {
                    None
                } else {
                    Some(catalog::theme_key(&v).ok_or(format!("unknown theme {v}"))?)
                });
            }
            "--source" => o.source = Some(PathBuf::from(value()?)),
            "--reinstall" => o.reinstall = true,
            "--no-install" => o.no_install = true,
            "--no-hypr" => o.no_hypr = true,
            "--no-theme" => o.no_theme = true,
            "-n" | "--dry-run" => o.dry_run = true,
            "-y" | "--yes" => o.yes = true,
            _ => return Err(format!("unknown argument {a}")),
        }
    }
    Ok(Mode::Setup(o))
}

fn main() {
    // Rust ignores SIGPIPE, so `soroi-setup --list | head` panicked. The default ends the process quietly.
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = parse(&args).unwrap_or_else(|e| {
        eprintln!("soroi-setup: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    let r = match mode {
        Mode::List => {
            setup::list();
            Ok(())
        }
        Mode::RemoveHypr => setup::remove_hypr(),
        Mode::Setup(o) => setup::run(o),
    };
    if let Err(e) = r {
        eprintln!("{} {e}", term::red("soroi-setup:"));
        std::process::exit(1);
    }
}
