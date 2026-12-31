mod catalog;
mod desktop;
mod packages;
mod settings;
mod setup;
mod term;
mod theme;

use std::path::PathBuf;

const USAGE: &str = "usage: soroi-setup [options]

Sets up Soroi Desktop in three steps: installs the apps, adds their autostart, shortcuts and
window rules to your desktop, and sets one theme in every app. Without options it asks which
desktop, apps and theme, shows the plan and asks before it changes anything.

  --desktop <name> hyprland, sway, i3, niri, gnome, kde, other or macos. Default: the one it detects
  --apps <a,b>     Set up these apps, for example --apps lookout,beacon,latch
  --all            Set up every app that fits the desktop
  --theme <name>   system, rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
                   catppuccin-latte, tokyo-night, gruvbox-dark, nord, dracula, or keep
  --source <dir>   Build from a soroi-desktop checkout with scripts/install.sh, not the AUR
  --reinstall      Install apps that are installed already
  --no-install     Skip the install step
  --no-desktop     Skip the desktop step
  --no-theme       Skip the theme step
  -n, --dry-run    Show the plan and the files it would write, change nothing
  -y, --yes        Do not ask. Needs --apps or --all
  --list           List the apps and what setup does for each
  --remove-config  Remove what setup added to the desktop config
  -h, --help       Show this help
  -V, --version    Show the version

Hyprland, Sway, i3 and niri: writes a soroi file next to the main config and includes it, once.
GNOME: shortcuts in gsettings. GNOME, KDE and others: autostart files in ~/.config/autostart.
macOS: installs with Homebrew and adds LaunchAgents in ~/Library/LaunchAgents.
It skips a shortcut your config has already, and a program your session starts already.
Theme: sets theme=<name> in ~/.config/<app>/settings (on macOS ~/Library/Application Support/<app>/settings).";

#[derive(Default)]
pub struct Options {
    pub apps: Option<Vec<&'static catalog::App>>,
    /// Every app that fits the desktop.
    pub all: bool,
    pub desktop: Option<desktop::Desktop>,
    /// Some(None) keeps each app's theme.
    pub theme: Option<Option<&'static str>>,
    pub source: Option<PathBuf>,
    pub reinstall: bool,
    pub no_install: bool,
    pub no_desktop: bool,
    pub no_theme: bool,
    pub dry_run: bool,
    pub yes: bool,
}

enum Mode {
    Setup(Options),
    List,
    RemoveConfig(Option<desktop::Desktop>),
}

fn parse(args: &[String]) -> Result<Mode, String> {
    let mut o = Options::default();
    let mut remove = false;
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
            "--remove-config" => remove = true,
            "--all" => o.all = true,
            "--desktop" => {
                let v = value()?;
                o.desktop = Some(desktop::Desktop::from_key(&v).ok_or(format!("unknown desktop {v}"))?);
            }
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
            "--no-desktop" => o.no_desktop = true,
            "--no-theme" => o.no_theme = true,
            "-n" | "--dry-run" => o.dry_run = true,
            "-y" | "--yes" => o.yes = true,
            _ => return Err(format!("unknown argument {a}")),
        }
    }
    Ok(if remove { Mode::RemoveConfig(o.desktop) } else { Mode::Setup(o) })
}

/// Where crash and bug reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://09095933018ba8e7946e784053977109@monitor.soroi.dev/desktop-setup";

fn main() {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("soroi-setup", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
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
        Mode::RemoveConfig(d) => setup::remove_config(d),
        Mode::Setup(o) => setup::run(o),
    };
    if let Err(e) = r {
        eprintln!("{} {e}", term::red("soroi-setup:"));
        std::process::exit(1);
    }
}
