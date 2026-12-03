//! `tidings daemon`: receives notifications over D-Bus and shows the popups.
#![cfg_attr(target_os = "macos", allow(dead_code))]

#[cfg(not(target_os = "macos"))]
pub mod bus;
pub mod core;
pub mod draw;
pub mod icon;
#[cfg(target_os = "macos")]
mod mac;
mod paint;
#[cfg(not(target_os = "macos"))]
mod popups;
pub mod preview;
mod text;

#[cfg(target_os = "macos")]
pub use mac::run;
#[cfg(not(target_os = "macos"))]
pub use popups::run;
