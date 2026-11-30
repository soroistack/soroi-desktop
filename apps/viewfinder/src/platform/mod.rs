pub mod clipboard;
pub mod files;
pub mod hypr;
pub mod notify;
pub mod paths;
pub mod pidfile;
pub mod stopkey;

/// Test runs set VIEWFINDER_DRY=1. Then nothing touches the clipboard, the notices, the user's
/// folders or the screen. Each such step prints what it would do.
pub fn dry() -> bool {
    std::env::var_os("VIEWFINDER_DRY").is_some()
}
