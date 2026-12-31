//! Closes a popover on a click outside it, like a menu.

#[cfg(target_os = "linux")]
mod grab;

use eframe::egui::{Context, Event};

#[derive(Default)]
pub struct Popover {
    had_focus: bool,
    /// The inner value is None on a desktop without focus grabs.
    #[cfg(target_os = "linux")]
    grab: Option<Option<grab::Grab>>,
}

impl Popover {
    /// True when the popover must close. Call it on each frame. `keep_open` lets the user work in another window, for example to copy a link.
    pub fn clicked_outside(
        &mut self,
        ctx: &Context,
        frame: &eframe::Frame,
        keep_open: bool,
    ) -> bool {
        let focused = ctx.input(|i| i.viewport().focused);
        self.had_focus |= focused == Some(true);
        if !self.had_focus {
            return false;
        }
        let grab_ended = self.update_grab(frame, keep_open);
        !keep_open && (focused == Some(false) || grab_ended || pressed_outside(ctx))
    }

    /// Hyprland moves the focus with the mouse. The grab holds it here until a click outside.
    #[cfg(target_os = "linux")]
    fn update_grab(&mut self, frame: &eframe::Frame, keep_open: bool) -> bool {
        let Some(grab) = self.grab.get_or_insert_with(|| grab::Grab::new(frame)) else {
            return false;
        };
        if keep_open {
            grab.release();
        } else {
            grab.hold();
        }
        grab.ended()
    }

    #[cfg(not(target_os = "linux"))]
    fn update_grab(&mut self, _frame: &eframe::Frame, _keep_open: bool) -> bool {
        false
    }
}

/// With the Hyprland rules `stay_focused` and `dim_around`, clicks anywhere on the screen go to this window.
fn pressed_outside(ctx: &Context) -> bool {
    ctx.input(|i| {
        i.events.iter().any(|e| {
            matches!(e, Event::PointerButton { pos, pressed: true, .. } if !i.content_rect().contains(*pos))
        })
    })
}
