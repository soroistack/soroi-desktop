//! Everything the pages show, read in one go on the worker thread.

use crate::sys::apps::{self, App, Choice};
use crate::sys::cursor::{self, CursorTheme};
use crate::sys::fonts::{self, Family};
use crate::sys::gtk::{self, Theme};
use crate::sys::hypr::{self, Input, Provider, Sidecar};
use crate::sys::icons::{self, IconTheme};
use crate::sys::light::{self, Night, Screen};
use crate::sys::network::{self, Network};
use crate::sys::qt::{self, KvTheme};
use crate::sys::shortcuts::{self, Bind, Shortcut};
use crate::sys::xkb::Catalog;
use crate::sys::Paths;

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub gtk: gtk::Current,
    pub qt: qt::Current,
    pub gtk_themes: Vec<Theme>,
    pub icon_themes: Vec<IconTheme>,
    pub kv_themes: Vec<KvTheme>,
    pub cursors: Vec<CursorTheme>,
    /// The Hyprland-only cursor theme, or "" for the same as apps.
    pub hyprcursor: String,
    pub families: Vec<Family>,
    pub input: Input,
    pub touchpad: bool,
    pub provider: Provider,
    /// True when hyprland.lua requires tailor.lua.
    pub wired: bool,
    pub screens: Vec<Screen>,
    pub night: Night,
    pub sunset_installed: bool,
    pub sunset_running: bool,
    pub apps: Vec<Choice>,
    /// True when Hyprland runs with a hyprland.lua, so shortcuts can be saved.
    pub can_bind: bool,
    pub shortcuts: Vec<Shortcut>,
    /// Keys the rest of the Hyprland config binds.
    pub binds: Vec<Bind>,
    pub installed: std::sync::Arc<Vec<App>>,
    pub xkb: std::sync::Arc<Catalog>,
    /// The error text when NetworkManager does not answer.
    pub network: Result<Network, String>,
}

impl Snapshot {
    pub fn sidecar(&self) -> Sidecar {
        Sidecar {
            input: self.input.clone(),
            cursor: self.gtk.cursor.clone(),
            cursor_size: self.gtk.cursor_size,
            hyprcursor: self.hyprcursor.clone(),
            qt_style: self.qt.style.key().into(),
            night_light: self.night.mode != light::Mode::Off,
            shortcuts: self.shortcuts.clone(),
        }
    }

    pub fn has_hyprcursor(&self) -> bool {
        self.cursors.iter().any(|c| c.hyprcursor)
    }
}

/// The env value tailor.lua sets, if Tailor wrote it.
fn sidecar_env(paths: &Paths, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(hypr::hypr_dir(&paths.config).join(hypr::FILE)).ok()?;
    let head = format!("hl.env(\"{key}\", \"");
    text.lines().find_map(|l| l.strip_prefix(&head)?.strip_suffix("\")").map(String::from))
}

pub fn read(paths: &Paths) -> Snapshot {
    let gtk = gtk::current(paths);
    let provider = if paths.live { hypr::provider() } else { Provider::Missing };
    let hc_env = sidecar_env(paths, "HYPRCURSOR_THEME").or_else(|| std::env::var("HYPRCURSOR_THEME").ok()).unwrap_or_default();
    let hyprcursor = if hc_env == gtk.cursor { String::new() } else { hc_env };
    let main = std::fs::read_to_string(hypr::hypr_dir(&paths.config).join("hyprland.lua")).unwrap_or_default();
    let can_bind = !main.is_empty() && (provider == Provider::Lua || !paths.live);
    let shortcuts = shortcuts::read(&paths.config);
    let live_keys = if can_bind && paths.live { shortcuts::live_keys() } else { None };
    let all_apps = apps::desktop_apps();
    Snapshot {
        qt: qt::current(paths),
        gtk_themes: gtk::themes(paths),
        icon_themes: icons::themes(&paths.home),
        kv_themes: qt::kvantum_themes(paths),
        cursors: cursor::themes(&paths.home),
        hyprcursor,
        families: fonts::families(),
        input: if provider == Provider::Missing { Input::default() } else { hypr::input() },
        touchpad: provider != Provider::Missing && hypr::has_touchpad(),
        provider,
        wired: main.lines().any(|l| l.trim() == "require(\"tailor\")"),
        screens: light::panels(),
        night: light::read_night(paths),
        sunset_installed: light::sunset_installed(),
        sunset_running: light::sunset_running(),
        apps: apps::choices(paths, &all_apps),
        can_bind,
        binds: if can_bind { shortcuts::others(&paths.config, live_keys.as_deref(), &shortcuts) } else { Vec::new() },
        shortcuts,
        installed: std::sync::Arc::new(apps::launchable(&all_apps)),
        xkb: std::sync::Arc::new(Catalog::load()),
        network: network::read(),
        gtk,
    }
}
