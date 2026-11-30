//! `tidings daemon`: receives notifications over D-Bus and shows the popups.

pub mod bus;
pub mod core;
pub mod draw;
pub mod icon;
mod paint;
mod popups;
pub mod preview;
mod text;

pub use popups::run;
