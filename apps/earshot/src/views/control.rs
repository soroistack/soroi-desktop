use eframe::egui::{Align2, CornerRadius, Id, Rect, Sense, Ui, pos2, vec2};

use super::widgets::{self, Tile};
use crate::app::{App, Item};
use crate::audio::{self, Cmd, NORM, Target};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W};

/// A dropdown on a card: the port of a device, or the device of a stream.
pub struct Chip {
    pub label: String,
    pub icon: Option<Icon>,
    pub width: f32,
    pub items: Vec<Item>,
}

/// Everything one card shows. Devices and app streams both use it.
pub struct Control<'a> {
    pub target: Target,
    pub tile: Tile<'a>,
    pub name: &'a str,
    pub detail: &'a str,
    pub volume: &'a [u32],
    pub channels: &'a [String],
    pub muted: bool,
    pub has_volume: bool,
    /// A paused stream.
    pub paused: bool,
    pub chip: Option<Chip>,
    /// Devices: whether it is the default, and the command that makes it the default.
    pub default: Option<(bool, Cmd)>,
    pub input: bool,
}

const PAD: f32 = 14.0;
const ROW: f32 = 30.0;
pub const HEIGHT: f32 = 90.0;

pub fn card(ui: &mut Ui, t: &Theme, app: &mut App, c: Control) {
    let ctx = ui.ctx().clone();
    let id = Id::unique(("control", c.target));
    let multi = c.channels.len() > 1 && c.has_volume;
    let expanded = multi && app.expanded.contains(&c.target);
    let extra = if expanded {
        c.channels.len() as f32 * ROW + 6.0
    } else {
        0.0
    };
    let (rect, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT + extra), Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(rect, CornerRadius::same(12), t.surface);
    let hovered = ui.rect_contains_pointer(rect);

    let row1 = rect.min.y + PAD + 15.0;
    let row2 = row1 + 34.0;
    let is_default = c.default.as_ref().is_some_and(|d| d.0);
    let tile = Rect::from_center_size(pos2(rect.min.x + PAD + 20.0, row1 + 14.0), vec2(40.0, 40.0));
    widgets::tile(&p, t, tile, &c.tile, is_default, c.paused);
    let x = tile.max.x + 14.0;
    let right = rect.max.x - PAD;

    // The buttons at the right end of the first row, from right to left.
    let mut rx = right;
    let btn = |rx: f32| Rect::from_min_size(pos2(rx - 29.0, row1 - 14.5), vec2(29.0, 29.0));
    let mute_ic = match (c.input, c.muted) {
        (false, false) => Icon::Speaker,
        (false, true) => Icon::Muted,
        (true, false) => Icon::Mic,
        (true, true) => Icon::MicOff,
    };
    let tip = if c.muted { "Unmute" } else { "Mute" };
    if parts::icon_button(ui, t, id.with("mute"), btn(rx), mute_ic, false, c.muted)
        .on_hover_text(tip)
        .clicked()
    {
        app.send(Cmd::Mute(c.target, !c.muted));
    }
    rx -= 29.0 + 4.0;
    if multi {
        let tip = if expanded {
            "One slider"
        } else {
            "A slider per channel"
        };
        if parts::icon_button(
            ui,
            t,
            id.with("channels"),
            btn(rx),
            Icon::Channels,
            expanded,
            false,
        )
        .on_hover_text(tip)
        .clicked()
        {
            if expanded {
                app.expanded.remove(&c.target);
            } else {
                app.expanded.insert(c.target);
            }
        }
        rx -= 29.0 + 4.0;
    }
    if let Some(chip) = c.chip {
        rx -= 4.0;
        let r = Rect::from_min_size(pos2(rx - chip.width, row1 - 14.0), vec2(chip.width, 28.0));
        let key = id.with("chip");
        let open = app.menu_open(key);
        let mut clicked = widgets::chip(ui, t, key, r, chip.icon, &chip.label, open).clicked();
        if app.open_request.as_deref() == Some("output") && c.target.kind == audio::Kind::Playback {
            app.open_request = None;
            clicked = true;
        }
        if clicked {
            app.toggle_menu(key, r, 320.0, chip.items);
        } else if open {
            app.update_menu(key, r, || chip.items);
        }
        rx -= chip.width + 8.0;
    }
    if c.paused {
        let w = parts::text_size(&p, "Paused", W::SemiBold, 11.0).x + 16.0;
        parts::tag(&p, t, pos2(rx - w, row1), "Paused", t.subtle);
        rx -= w + 8.0;
    }
    if let Some((on, cmd)) = c.default {
        let set_w = parts::text_size(&p, "Set default", W::SemiBold, 12.0).x + 24.0;
        if on {
            let w = parts::text_size(&p, "Default", W::SemiBold, 11.0).x + 16.0;
            parts::tag(&p, t, pos2(rx - w, row1), "Default", t.iris);
        } else if hovered {
            let r = Rect::from_min_size(pos2(rx - set_w, row1 - 14.5), vec2(set_w, 29.0));
            // A child ui takes no room in the column, so the cards below do not move on hover.
            let mut child = ui.new_child(eframe::egui::UiBuilder::new().max_rect(r));
            if parts::button(&mut child, t, "Set default", Btn::Ghost, None).clicked() {
                app.send(cmd);
            }
        }
        rx -= set_w + 8.0;
    }

    // Name and detail share the room left of the buttons.
    let room = (rx - x).max(20.0);
    let name_c = if c.paused { t.subtle } else { t.text };
    let name = parts::fit(&p, c.name, W::SemiBold, 14.0, room);
    let n = parts::text(
        &p,
        pos2(x, row1),
        Align2::LEFT_CENTER,
        &name,
        W::SemiBold,
        14.0,
        name_c,
    );
    if !c.detail.is_empty() && n.max.x + 40.0 < rx {
        let detail = parts::fit(&p, c.detail, W::Medium, 12.0, rx - n.max.x - 10.0);
        parts::text(
            &p,
            pos2(n.max.x + 10.0, row1 + 0.5),
            Align2::LEFT_CENTER,
            &detail,
            W::Medium,
            12.0,
            t.muted,
        );
    }

    // The volume row. The track starts under the name, the percent sits at the right edge.
    let pct_w = 52.0;
    let level = audio::level(c.volume) as f32 / NORM as f32;
    let srect = Rect::from_min_max(pos2(x - 8.0, row2 - 10.0), pos2(right - pct_w, row2 + 18.0));
    let meter = Some(app.meter(&ctx, c.target));
    if let Some(v) = widgets::slider(
        ui,
        t,
        id.with("vol"),
        srect,
        level,
        c.muted,
        c.has_volume,
        meter,
    ) {
        app.set_volume(
            c.target,
            audio::scale(c.volume, (v * NORM as f32).round() as u32),
        );
    }
    let pct = if c.has_volume {
        format!("{:.0}%", level * 100.0)
    } else {
        "Fixed".into()
    };
    let pct_c = if c.muted || !c.has_volume {
        t.muted
    } else {
        t.text
    };
    parts::text(
        &p,
        pos2(right, row2),
        Align2::RIGHT_CENTER,
        &pct,
        W::MonoMedium,
        13.0,
        pct_c,
    );

    if expanded {
        for (i, ch) in c.channels.iter().enumerate() {
            let y = row2 + 6.0 + ROW * (i + 1) as f32;
            parts::text(
                &p,
                pos2(x, y),
                Align2::LEFT_CENTER,
                ch,
                W::MonoMedium,
                11.0,
                t.muted,
            );
            let r = Rect::from_min_max(
                pos2(x + 30.0 - 8.0, y - 10.0),
                pos2(right - pct_w, y + 12.0),
            );
            let v = c.volume.get(i).copied().unwrap_or(0) as f32 / NORM as f32;
            if let Some(nv) = widgets::slider(ui, t, id.with(("ch", i)), r, v, c.muted, true, None)
            {
                let mut vol = c.volume.to_vec();
                if let Some(slot) = vol.get_mut(i) {
                    *slot = (nv * NORM as f32).round() as u32;
                }
                app.set_volume(c.target, vol);
            }
            parts::text(
                &p,
                pos2(right, y),
                Align2::RIGHT_CENTER,
                &format!("{:.0}%", v * 100.0),
                W::MonoMedium,
                12.0,
                t.subtle,
            );
        }
    }
}
