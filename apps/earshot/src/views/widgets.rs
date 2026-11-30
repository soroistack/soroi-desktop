use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Event, Id, MouseWheelUnit, Painter, Rect, Response,
    Sense, Stroke, Ui, Vec2, pos2, vec2,
};

use crate::audio::DeviceIcon;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, motion};

/// The slider ends at 150 percent, like pavucontrol.
pub const MAX: f32 = 1.5;
/// Mouse wheel pixels per 5 percent step.
const WHEEL_STEP: f32 = 40.0;

/// A volume slider from 0 to 150 percent with a mark at 100. `meter` draws the live level under the track.
/// Drag or click to set, scroll for 5 percent steps, double-click for 100 percent. Returns the new value.
#[allow(clippy::too_many_arguments)]
pub fn slider(
    ui: &mut Ui,
    t: &Theme,
    id: Id,
    rect: Rect,
    value: f32,
    muted: bool,
    enabled: bool,
    meter: Option<f32>,
) -> Option<f32> {
    let sense = if enabled {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    };
    let resp = ui.interact(rect, id, sense);
    let resp = if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    };
    let cy = rect.min.y + 10.0;
    let track = Rect::from_min_max(
        pos2(rect.min.x + 8.0, cy - 3.0),
        pos2(rect.max.x - 8.0, cy + 3.0),
    );
    let x_of = |v: f32| track.min.x + track.width() * (v / MAX).clamp(0.0, 1.0);
    let v_of = |x: f32| ((x - track.min.x) / track.width() * MAX).clamp(0.0, MAX);

    let mut out = None;
    if enabled {
        if (resp.dragged() || resp.clicked())
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let mut v = v_of(pos.x);
            // A drag sticks to 100 percent near it, so it is easy to hit.
            if (v - 1.0).abs() < 0.03 {
                v = 1.0;
            }
            out = Some((v * 100.0).round() / 100.0);
        }
        if resp.double_clicked() {
            out = Some(1.0);
        }
        if resp.hovered() {
            // A mouse notch is one step. Touchpads send pixels, which add up to steps.
            let dy: f32 = ui.input(|i| {
                i.events
                    .iter()
                    .map(|e| match e {
                        Event::MouseWheel {
                            unit: MouseWheelUnit::Point,
                            delta,
                            ..
                        } => delta.y,
                        Event::MouseWheel {
                            unit: MouseWheelUnit::Line,
                            delta,
                            ..
                        } => delta.y * WHEEL_STEP,
                        Event::MouseWheel {
                            unit: MouseWheelUnit::Page,
                            delta,
                            ..
                        } => delta.y * WHEEL_STEP * 4.0,
                        _ => 0.0,
                    })
                    .sum()
            });
            if dy != 0.0 {
                let acc_id = id.with("wheel");
                let mut acc: f32 = ui.data(|d| d.get_temp(acc_id)).unwrap_or(0.0) + dy;
                let steps = (acc / WHEEL_STEP).trunc();
                acc -= steps * WHEEL_STEP;
                ui.data_mut(|d| d.insert_temp(acc_id, acc));
                if steps != 0.0 {
                    let base = out.unwrap_or(value);
                    let snapped = ((base * 20.0).round() + steps) / 20.0;
                    out = Some(snapped.clamp(0.0, MAX));
                }
                // The column under the slider must not scroll at the same time.
                ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
            }
        }
    }

    let p = ui.painter();
    let shown = out.unwrap_or(value);
    let r = CornerRadius::same(3);
    p.rect_filled(track, r, t.hl_low.lerp_to_gamma(t.overlay, 0.7));
    let x100 = x_of(1.0);
    p.vline(x100, (cy - 7.0)..=(cy + 7.0), Stroke::new(1.5, t.hl_high));
    if enabled {
        let fill_c = if muted { t.hl_high } else { t.iris };
        let x = x_of(shown);
        if x > track.min.x + 0.5 {
            p.rect_filled(
                Rect::from_min_max(track.min, pos2(x.min(x100), track.max.y)),
                r,
                fill_c,
            );
        }
        if x > x100 {
            let over = if muted { t.hl_high } else { t.gold };
            p.rect_filled(
                Rect::from_min_max(pos2(x100, track.min.y), pos2(x, track.max.y)),
                r,
                over,
            );
        }
        let grow = motion::toggle(ui.ctx(), id.with("knob"), resp.hovered() || resp.dragged());
        let knob_c = if muted { t.subtle } else { t.text };
        p.circle(pos2(x, cy), 7.0 + grow, knob_c, Stroke::new(3.0, t.surface));
    }
    if let Some(m) = meter {
        meter_bar(
            p,
            t,
            Rect::from_min_max(
                pos2(track.min.x, track.max.y + 6.0),
                pos2(x100, track.max.y + 9.0),
            ),
            m,
        );
    }
    out.filter(|v| (v - value).abs() > 0.0001)
}

/// The live level. Full scale reaches the 100 percent mark. It turns gold near clipping and love at clipping.
fn meter_bar(p: &Painter, t: &Theme, rect: Rect, level: f32) {
    let r = CornerRadius::same(2);
    p.rect_filled(rect, r, t.hl_low.lerp_to_gamma(t.overlay, 0.4));
    let level = level.clamp(0.0, 1.0);
    if level < 0.005 {
        return;
    }
    let c = if level > 0.995 {
        t.love
    } else if level > 0.9 {
        t.gold
    } else {
        t.foam
    };
    let w = (rect.width() * level).max(rect.height());
    p.rect_filled(Rect::from_min_size(rect.min, vec2(w, rect.height())), r, c);
}

/// Width of a chip with this label, after `fit` cut it.
pub fn chip_width(p: &Painter, icon: bool, label: &str) -> f32 {
    parts::text_size(p, label, W::Medium, 12.0).x + if icon { 52.0 } else { 34.0 }
}

/// A dropdown button: an optional icon, the current choice and a chevron.
pub fn chip(
    ui: &mut Ui,
    t: &Theme,
    id: Id,
    rect: Rect,
    icon: Option<Icon>,
    label: &str,
    open: bool,
) -> Response {
    let resp = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), id.with("hover"), resp.hovered() || open);
    let p = ui.painter();
    let idle = t.surface.lerp_to_gamma(t.overlay, 0.55);
    p.rect_filled(
        rect,
        CornerRadius::same(7),
        idle.lerp_to_gamma(t.hl_med, hover * 0.8),
    );
    let c = t.subtle.lerp_to_gamma(t.text, hover);
    let mut x = rect.min.x + 10.0;
    if let Some(ic) = icon {
        parts::icon(p, pos2(x + 7.0, rect.center().y), ic, 14.0, c);
        x += 20.0;
    }
    parts::text(
        p,
        pos2(x, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        W::Medium,
        12.0,
        c,
    );
    parts::icon(
        p,
        pos2(rect.max.x - 14.0, rect.center().y + 0.5),
        Icon::Chevron,
        12.0,
        c,
    );
    resp
}

pub fn device_icon(icon: DeviceIcon) -> Icon {
    match icon {
        DeviceIcon::Speaker => Icon::Speaker,
        DeviceIcon::Headphones => Icon::Headphones,
        DeviceIcon::Headset => Icon::Headset,
        DeviceIcon::Mic => Icon::Mic,
        DeviceIcon::Hdmi => Icon::Screen,
        DeviceIcon::Monitor => Icon::Waves,
    }
}

pub enum Tile<'a> {
    Device(DeviceIcon),
    App(&'a str),
}

/// A device icon, iris when it is the default. An app gets its first letter in a color picked from its name.
pub fn tile(p: &Painter, t: &Theme, rect: Rect, tile: &Tile, on: bool, dim: bool) {
    let alpha = if dim { 0.55 } else { 1.0 };
    match tile {
        Tile::Device(icon) => {
            let (fill, c) = if on {
                (Theme::tint(t.iris, 0.16), t.iris)
            } else {
                (t.overlay, t.subtle)
            };
            p.rect_filled(rect, CornerRadius::same(9), fill);
            parts::icon(
                p,
                rect.center(),
                device_icon(*icon),
                18.0,
                c.gamma_multiply(alpha),
            );
        }
        Tile::App(name) => {
            let c = app_color(t, name);
            p.rect_filled(rect, CornerRadius::same(9), Theme::tint(c, 0.16 * alpha));
            let letter: String = name
                .chars()
                .find(|c| c.is_alphanumeric())
                .unwrap_or('?')
                .to_uppercase()
                .collect();
            let ink = t.readable(c, t.surface).gamma_multiply(alpha);
            parts::text(
                p,
                rect.center() + vec2(0.0, 0.5),
                Align2::CENTER_CENTER,
                &letter,
                W::Bold,
                15.0,
                ink,
            );
        }
    }
}

fn app_color(t: &Theme, name: &str) -> Color32 {
    let colors = [t.iris, t.foam, t.rose, t.gold, t.pine, t.love];
    let h = name
        .to_lowercase()
        .bytes()
        .fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    colors[h as usize % colors.len()]
}

/// Section name with its count after it.
pub fn heading(ui: &mut Ui, t: &Theme, name: &str, count: usize) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    let p = ui.painter();
    let r = parts::text(
        p,
        rect.left_center(),
        Align2::LEFT_CENTER,
        name,
        W::SemiBold,
        14.0,
        t.text,
    );
    parts::text(
        p,
        pos2(r.max.x + 8.0, rect.center().y + 0.5),
        Align2::LEFT_CENTER,
        &count.to_string(),
        W::MonoMedium,
        12.0,
        t.muted,
    );
}

/// A quiet card that says a list is empty.
pub fn empty(ui: &mut Ui, t: &Theme, icon: Icon, text: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::hover());
    let p = ui.painter();
    p.rect_stroke(
        rect.shrink(0.5),
        CornerRadius::same(10),
        Stroke::new(1.0, t.hl_med),
        eframe::egui::StrokeKind::Inside,
    );
    parts::icon(
        p,
        pos2(rect.min.x + 30.0, rect.center().y),
        icon,
        16.0,
        t.muted,
    );
    parts::text(
        p,
        pos2(rect.min.x + 50.0, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        W::Medium,
        13.0,
        t.muted,
    );
}
