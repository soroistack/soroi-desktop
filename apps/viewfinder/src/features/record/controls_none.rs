//! Desktops without wlr-layer-shell, such as macOS, get no recording pill. The notice and a second
//! run of Viewfinder stop the recording.

use super::place::Area;
use crate::theme::Theme;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Stop,
    Discard,
}

pub struct Controls {
    pub inside: bool,
}

impl Controls {
    pub fn open(
        _area: Area,
        _theme: Theme,
        _key: Option<String>,
        _only_output: Option<String>,
        _act: impl Fn(Action) + Send + 'static,
    ) -> Result<Controls, String> {
        Err("this desktop has no layer surfaces".into())
    }

    pub fn recording(&self) {}

    pub fn saving(&self) {}
}

/// The Linux controls close on drop, and the recorder drops them on purpose. This keeps one shape.
impl Drop for Controls {
    fn drop(&mut self) {}
}
