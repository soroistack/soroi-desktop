//! Short ease-out transitions. They never block input and turn back mid-way when the target changes.

use eframe::egui::{Context, Id, emath::easing};

/// Duration of every transition, in seconds.
pub const SNAP: f32 = 0.14;

/// 0 to 1 toward `on`, eased out.
pub fn toggle(ctx: &Context, id: Id, on: bool) -> f32 {
    ctx.animate_bool_with_time_and_easing(id, on, SNAP, easing::cubic_out)
}
