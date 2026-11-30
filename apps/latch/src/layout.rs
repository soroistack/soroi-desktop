//! Where things sit on screen, in logical pixels. The clock and quote values copy hyprlock.conf.

pub const CLOCK_PT: f32 = 55.0;
pub const CLOCK_RIGHT: f32 = 100.0;
pub const CLOCK_BOTTOM: f32 = 40.0;

pub const QUOTE_PT: f32 = 12.0;
pub const QUOTE_BOTTOM: f32 = 50.0;

/// hyprlock put the field center 20 px below the screen center.
pub const FIELD_DROP: i32 = 20;
pub const PILL_W: f32 = 300.0;
pub const PILL_H: f32 = 52.0;

/// The field subsurface. It has room for the shake, the shadow and the message line.
pub const BOX_W: i32 = 480;
pub const BOX_H: i32 = 150;
/// The pill center inside the box.
pub const PILL_CX: f32 = BOX_W as f32 / 2.0;
pub const PILL_CY: f32 = 50.0;

/// Top-left corner of the field box on a screen of this logical size.
pub fn box_origin(w: i32, h: i32) -> (i32, i32) {
    (w / 2 - BOX_W / 2, h / 2 + FIELD_DROP - PILL_CY as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pill_center_sits_below_screen_center() {
        let (x, y) = box_origin(2560, 1440);
        assert_eq!(x + PILL_CX as i32, 1280);
        assert_eq!(y + PILL_CY as i32, 720 + FIELD_DROP);
    }
}
