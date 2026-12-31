//! Crash reports to Soroi Errors, bug reports and ideas to Soroi Issues. Shared by the Soroi Desktop apps.
//!
//! Crash reports follow the app's "Send crash reports" setting (`crash_reports`, on by default).
//! Bug reports and ideas are written and sent by hand, so they need no setting.

#[cfg(feature = "ui")]
mod dialog;
#[cfg(feature = "ui")]
mod feedback;
#[cfg(feature = "ui")]
mod rows;

use std::error::Error;
use std::path::PathBuf;
#[cfg(feature = "ui")]
use std::sync::OnceLock;

#[cfg(feature = "ui")]
pub use dialog::BugDialog;
#[cfg(feature = "ui")]
pub use rows::{Rows, bug_row, crash_toggle, rows, switch_row};

/// The app's folder name and version, from [`init`].
#[cfg(feature = "ui")]
static APP: OnceLock<(String, String)> = OnceLock::new();

fn environment() -> &'static str {
    if cfg!(debug_assertions) { "development" } else { "production" }
}

/// Like `std::println!`, but a reader that is gone (`lookout --list | head`) is no panic and no crash report.
///
/// Every app takes these macros over the ones in `std` for all its modules, at the top of `main.rs`:
/// `#[macro_use] extern crate soroi_desktop_report;`
#[macro_export]
macro_rules! println {
    ($($arg:tt)*) => {{
        use ::std::io::Write as _;
        let _ = ::std::writeln!(::std::io::stdout(), $($arg)*);
    }};
}

/// Like `std::print!`, but a reader that is gone is no panic.
#[macro_export]
macro_rules! print {
    ($($arg:tt)*) => {{
        use ::std::io::Write as _;
        let _ = ::std::write!(::std::io::stdout(), $($arg)*);
    }};
}

/// Like `std::eprintln!`, but a reader that is gone is no panic.
#[macro_export]
macro_rules! eprintln {
    ($($arg:tt)*) => {{
        use ::std::io::Write as _;
        let _ = ::std::writeln!(::std::io::stderr(), $($arg)*);
    }};
}

/// Where the panic hook keeps reports until the next start sends them: `~/.local/state/<app>/`.
fn state_dir(app: &str) -> Option<PathBuf> {
    Some(dirs::state_dir().or_else(dirs::data_local_dir)?.join(app))
}

/// Starts crash reporting. Call it first in `main`, with the app's folder name (`lookout`, `soroi-notes`)
/// and its version. Reports from an earlier crash go out now when `enabled` is on.
/// Also picks the TLS provider for every connection the app makes.
pub fn init(app: &str, dsn: &str, version: &str, enabled: bool) {
    // ureq falls back to ring, which has no post-quantum key exchange. It uses the process default when one is set.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    #[cfg(feature = "ui")]
    let _ = APP.set((app.into(), version.into()));
    // Debug builds only: lets a test send to a local server.
    let test_dsn = std::env::var("SOROI_ERRORS_DSN").ok().filter(|_| cfg!(debug_assertions));
    let Some(state_dir) = state_dir(app) else {
        return;
    };
    // Before init, so a crash report from the last run is not sent when the setting is off.
    soroi_errors::set_enabled(enabled);
    soroi_errors::init(soroi_errors::Options {
        dsn: test_dsn.unwrap_or_else(|| dsn.into()),
        release: Some(version.into()),
        environment: Some(environment().into()),
        state_dir,
    });
    // Debug builds only: lets a test check the whole path, from the panic to the event in Errors.
    if cfg!(debug_assertions) && std::env::var_os("SOROI_CRASH_TEST").is_some() {
        panic!("crash test: SOROI_CRASH_TEST is set");
    }
}

/// Turns automatic reports on or off at once, when the person flips the setting.
pub fn set_enabled(on: bool) {
    soroi_errors::set_enabled(on);
}

/// Reports a real failure the app already logs, like a failed sync or a file it cannot write.
pub fn capture(e: &dyn Error) {
    soroi_errors::capture_error(e);
}

/// Like [`capture`], for failures that only exist as text.
pub fn capture_message(message: &str) {
    soroi_errors::capture_message(message, soroi_errors::Level::Error);
}
