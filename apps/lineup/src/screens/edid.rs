//! Fills screen data from the EDID where the desktop's tool left it empty.

use soroi_desktop_brightness::edid::of_connector;

use crate::hypr::model::Monitor;

/// Fills make, model, serial and size where the desktop's tool left them empty.
pub fn fill(m: &mut Monitor) {
    if !m.make.is_empty() && !m.model.is_empty() && m.phys_mm != (0, 0) {
        return;
    }
    let Some(e) = of_connector(&m.name) else { return };
    if m.make.is_empty() {
        m.make = e.make;
    }
    if m.model.is_empty() {
        m.model = e.model;
    }
    if m.serial.is_empty() {
        m.serial = e.serial;
    }
    if m.phys_mm == (0, 0) {
        m.phys_mm = e.mm;
    }
    if m.description.is_empty() {
        m.description = format!("{} {} {}", m.make, m.model, m.serial).trim().to_string();
    }
}
