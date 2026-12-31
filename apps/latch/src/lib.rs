#[macro_use]
extern crate soroi_desktop_report;

pub mod auth;
pub mod clock;
pub mod field;
#[cfg(not(target_os = "macos"))]
pub mod keys;
pub mod layout;
#[cfg(not(target_os = "macos"))]
pub mod lock;
#[cfg(target_os = "macos")]
#[path = "lock_mac.rs"]
pub mod lock;
pub mod password;
pub mod render;
pub mod settings;

use settings::Settings;

/// Where crash and bug reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://60a615b0815b4e553f0628996edf91bc@monitor.soroi.dev/desktop-latch";

pub fn init_reports() {
    soroi_desktop_report::init("latch", ERRORS_DSN, env!("CARGO_PKG_VERSION"), Settings::load().crash_reports);
}

fn quote_for(settings: &Settings, yday: u32) -> Option<String> {
    settings.quotes.as_ref().and_then(|p| clock::quote_of_day(p, yday))
}

pub fn load_assets_for(settings: &Settings, yday: u32) -> render::Assets {
    render::Assets::load(settings, quote_for(settings, yday))
}
