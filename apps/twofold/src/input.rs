//! The keys of Twofold, and what the mouse and the keyboard do in a pane.

use eframe::egui::{
    self, Context, CursorGrab, Event, Key, Modifiers, MouseWheelUnit, PointerButton, Rect, TouchPhase, ViewportCommand,
};

use crate::app::{App, Placed, Zoom};
use crate::desk::{Cursor, Desk};
use crate::notes::Verdict;
use crate::review::Side;
use crate::settings::WIDTHS;

/// How far one step of a mouse wheel scrolls, by the habit of Wayland desktops.
const WHEEL_STEP: f64 = 15.0;

impl App {
    /// Takes the keys for the focused pane away from egui. With Alt they stay keys of Twofold.
    pub fn take_input(&mut self, ctx: &Context, raw: &mut egui::RawInput) {
        if !raw.focused {
            self.halves.iter().for_each(|h| h.desk.release_keys());
        }
        let changed = raw.events.iter().rev().find_map(|e| match e {
            Event::ModifiersChanged(now) => Some(*now),
            _ => None,
        });
        let modifiers = changed.unwrap_or_else(|| ctx.input(|i| i.modifiers));
        if self.focus.is_none() || self.note.is_some() || modifiers.alt {
            return;
        }
        let is_key = |e: &Event| {
            matches!(e, Event::Key { .. } | Event::Text(_) | Event::Copy | Event::Cut | Event::Paste(_) | Event::Ime(_))
        };
        let (mine, rest) = std::mem::take(&mut raw.events).into_iter().partition(is_key);
        raw.events = rest;
        self.queue.extend::<Vec<Event>>(mine);
    }

    pub fn keys(&mut self, ctx: &Context) {
        if ctx.input(|i| i.modifiers.ctrl && i.modifiers.alt) && self.focus.is_some() {
            self.leave_pane();
            self.say("The keyboard is back in Twofold.");
        }
        if let Some(side) = self.focus {
            for event in std::mem::take(&mut self.queue) {
                for side in self.sides_for(side) {
                    send_key(&self.halves[side as usize].desk, &event);
                }
            }
        }
        if ctx.memory(|m| m.focused().is_some()) || self.review.is_none() {
            return;
        }
        // Outside of a pane, a key works with Alt too, so one habit is enough.
        let plain = self.focus.is_none();
        let press = |key: Key| {
            ctx.input_mut(|i| i.consume_key(Modifiers::ALT, key) || (plain && i.consume_key(Modifiers::NONE, key)))
        };
        if press(Key::Escape) {
            (self.list_open, self.flip) = (false, None);
        }
        if press(Key::ArrowRight) || press(Key::J) {
            self.step(1);
        }
        if press(Key::ArrowLeft) || press(Key::K) {
            self.step(-1);
        }
        if press(Key::Home) {
            self.go(0);
        }
        if press(Key::End) {
            self.go(self.count().saturating_sub(1));
        }
        if press(Key::L) {
            self.list_open = !self.list_open;
        }
        if press(Key::F) {
            self.flip = if self.flip.is_some() { None } else { Some(Side::After) };
        }
        if press(Key::Space) {
            self.flip = Some(self.flip.map_or(Side::Before, Side::other));
        }
        if press(Key::H) {
            self.set_boxes(!self.settings.boxes);
        }
        if press(Key::S) {
            self.settings.scroll_together = !self.settings.scroll_together;
            self.settings.save();
        }
        if press(Key::M) {
            self.both = Some(!self.on_both());
        }
        if press(Key::D) {
            self.design = !self.design;
        }
        if press(Key::X) {
            self.want_compare = true;
        }
        if press(Key::W) {
            self.next_width();
        }
        if press(Key::R) {
            self.reload();
        }
        if press(Key::Y) {
            self.copy_notes(ctx);
        }
        if press(Key::G) {
            self.judge(Verdict::Good);
        }
        if press(Key::C) {
            self.open_note();
        }
    }

    pub fn next_width(&mut self) {
        let at = WIDTHS.iter().position(|w| *w == self.settings.width).unwrap_or(0);
        self.settings.width = WIDTHS[(at + 1) % WIDTHS.len()];
        self.settings.save();
        // Boxes that were found in the old size are in the wrong place now.
        self.found.clear();
    }

    pub fn open_note(&mut self) {
        self.leave_pane();
        let title = self.change().map(|c| c.title.clone()).unwrap_or_default();
        self.note = Some(match self.notes.of(&title) {
            Verdict::Fix(note) => note,
            _ => String::new(),
        });
    }

    /// Gives the mouse over a window to the app in it.
    pub fn pane_mouse(&mut self, ctx: &Context, side: Side, placed: Placed, response: &egui::Response) {
        let inside = response.contains_pointer() && placed.rect.contains(ctx.pointer_hover_pos().unwrap_or_default());
        let events = ctx.input(|i| i.raw.events.clone());
        let sides = self.sides_for(side);
        let desks: Vec<_> = sides.iter().map(|s| self.halves[*s as usize].desk.clone()).collect();
        let held = self.mouse_is_held && self.focus == Some(side);
        let was_inside = std::mem::replace(&mut self.halves[side as usize].inside, inside);
        if !inside && !held {
            let still_down =
                ctx.input(|i| i.pointer.any_down()) && self.focus == Some(side) && response.is_pointer_button_down_on();
            if was_inside && !still_down {
                desks.iter().for_each(|d| d.move_mouse(-1.0, -1.0));
            } else if still_down && let Some(pos) = ctx.pointer_latest_pos() {
                let (x, y) = placed.to_app(pos);
                desks.iter().for_each(|d| d.move_mouse(x, y));
            }
            self.release_buttons(&events, &desks, still_down);
            return;
        }
        for event in &events {
            match event {
                Event::PointerMoved(pos) if !held => {
                    let (x, y) = placed.to_app(*pos);
                    desks.iter().for_each(|d| d.move_mouse(x, y));
                }
                Event::MouseMoved(by) if held => {
                    desks.iter().for_each(|d| d.turn_mouse(by.x.into(), by.y.into()));
                }
                Event::PointerButton { pos, button, pressed, .. } => {
                    let (x, y) = placed.to_app(*pos);
                    for desk in &desks {
                        if !held {
                            desk.move_mouse(x, y);
                        }
                        desk.press_mouse(button_code(*button), *pressed);
                    }
                    if *pressed && self.focus != Some(side) {
                        self.leave_pane();
                        self.focus = Some(side);
                    }
                }
                Event::MouseWheel { unit, delta, phase, .. } => {
                    let lines = *unit != MouseWheelUnit::Point;
                    let step = if lines { WHEEL_STEP } else { f64::from(1.0 / placed.zoom()) };
                    let (x, y) = (-f64::from(delta.x) * step, -f64::from(delta.y) * step);
                    if (x, y) != (0.0, 0.0) || matches!(phase, TouchPhase::End | TouchPhase::Cancel) {
                        desks.iter().for_each(|d| d.wheel(x, y, lines));
                    }
                }
                _ => {}
            }
        }
        if inside {
            match self.halves[side as usize].desk.cursor() {
                Cursor::Named(icon) => ctx.set_cursor_icon(cursor_icon(icon.name())),
                Cursor::Hidden | Cursor::Drawn => ctx.set_cursor_icon(egui::CursorIcon::None),
            }
        }
    }

    /// A button that went down in the pane can come up outside of it.
    fn release_buttons(&self, events: &[Event], desks: &[std::sync::Arc<Desk>], was_down: bool) {
        for event in events {
            if let Event::PointerButton { button, pressed: false, .. } = event
                && (was_down || self.focus.is_some())
            {
                desks.iter().for_each(|d| d.press_mouse(button_code(*button), false));
            }
        }
    }

    /// Games with a camera keep the mouse in place. Ctrl and Alt together give it back.
    pub fn hold_mouse(&mut self, ctx: &Context) {
        let wants = self.focus.is_some_and(|side| self.halves[side as usize].desk.holds_mouse());
        if wants != self.mouse_is_held {
            self.mouse_is_held = wants;
            ctx.send_viewport_cmd(ViewportCommand::CursorGrab(if wants {
                CursorGrab::Locked
            } else {
                CursorGrab::None
            }));
            ctx.send_viewport_cmd(ViewportCommand::CursorVisible(!wants));
            if wants {
                self.say("Press Ctrl and Alt to get the mouse back.");
            }
        }
    }

    /// The wheel zooms both pictures at the mouse, and a drag moves both.
    pub fn picture_mouse(&mut self, ctx: &Context, shown: Rect, response: &egui::Response) {
        if response.double_clicked() {
            self.zoom = Zoom::default();
            return;
        }
        let old = self.zoom.factor;
        if let Some(pos) = response.hover_pos() {
            let turn = ctx.input(|i| i.smooth_scroll_delta().y) / 240.0 + ctx.input(|i| i.zoom_delta()).ln();
            self.zoom.factor = (old * turn.exp()).clamp(1.0, 40.0);
            let at = (pos - shown.min) / shown.size();
            self.zoom.center = pos_of(at) + (self.zoom.center - pos_of(at)) * (old / self.zoom.factor);
        }
        if response.dragged() {
            self.zoom.center -= response.drag_delta() / shown.size();
        }
        let edge = 0.5 / self.zoom.factor;
        self.zoom.center = self.zoom.center.clamp(egui::pos2(edge, edge), egui::pos2(1.0 - edge, 1.0 - edge));
    }
}

fn pos_of(v: egui::Vec2) -> egui::Pos2 {
    v.to_pos2()
}

fn send_key(desk: &Desk, event: &Event) {
    let tap = |code| {
        desk.press_key(code, true);
        desk.press_key(code, false);
    };
    match event {
        // Apps repeat a key themselves.
        Event::Key { key, physical_key, pressed, repeat: false, .. } => {
            if let Some(code) = key_code(physical_key.unwrap_or(*key)) {
                desk.press_key(code, *pressed);
            }
        }
        // egui makes these from Ctrl and a letter, and Ctrl is down in the app already.
        Event::Copy => tap(46),
        Event::Cut => tap(45),
        Event::Paste(text) => desk.paste(text.clone(), 47),
        _ => {}
    }
}

/// The codes of linux/input-event-codes.h.
fn button_code(button: PointerButton) -> u32 {
    match button {
        PointerButton::Primary => 0x110,
        PointerButton::Secondary => 0x111,
        PointerButton::Middle => 0x112,
        PointerButton::Extra1 => 0x113,
        PointerButton::Extra2 => 0x114,
    }
}

fn key_code(key: Key) -> Option<u32> {
    let rows: [(u32, &[Key]); 6] = [
        (
            1,
            &[
                Key::Escape,
                Key::Num1,
                Key::Num2,
                Key::Num3,
                Key::Num4,
                Key::Num5,
                Key::Num6,
                Key::Num7,
                Key::Num8,
                Key::Num9,
                Key::Num0,
                Key::Minus,
                Key::Equals,
                Key::Backspace,
                Key::Tab,
            ],
        ),
        (
            16,
            &[
                Key::Q,
                Key::W,
                Key::E,
                Key::R,
                Key::T,
                Key::Y,
                Key::U,
                Key::I,
                Key::O,
                Key::P,
                Key::OpenBracket,
                Key::CloseBracket,
                Key::Enter,
                Key::ControlLeft,
            ],
        ),
        (
            30,
            &[
                Key::A,
                Key::S,
                Key::D,
                Key::F,
                Key::G,
                Key::H,
                Key::J,
                Key::K,
                Key::L,
                Key::Semicolon,
                Key::Quote,
                Key::Backtick,
                Key::ShiftLeft,
                Key::Backslash,
            ],
        ),
        (
            44,
            &[
                Key::Z,
                Key::X,
                Key::C,
                Key::V,
                Key::B,
                Key::N,
                Key::M,
                Key::Comma,
                Key::Period,
                Key::Slash,
                Key::ShiftRight,
            ],
        ),
        (
            56,
            &[
                Key::AltLeft,
                Key::Space,
                Key::CapsLock,
                Key::F1,
                Key::F2,
                Key::F3,
                Key::F4,
                Key::F5,
                Key::F6,
                Key::F7,
                Key::F8,
                Key::F9,
                Key::F10,
                Key::NumLock,
                Key::ScrollLock,
            ],
        ),
        (
            102,
            &[
                Key::Home,
                Key::ArrowUp,
                Key::PageUp,
                Key::ArrowLeft,
                Key::ArrowRight,
                Key::End,
                Key::ArrowDown,
                Key::PageDown,
                Key::Insert,
                Key::Delete,
            ],
        ),
    ];
    let single = match key {
        Key::IntlBackslash => 86,
        Key::F11 => 87,
        Key::F12 => 88,
        Key::ControlRight => 97,
        Key::AltRight => 100,
        Key::Pause => 119,
        Key::SuperLeft => 125,
        Key::SuperRight => 126,
        Key::Menu => 127,
        _ => 0,
    };
    let of_row = || rows.iter().find_map(|(first, keys)| Some(first + keys.iter().position(|k| *k == key)? as u32));
    if single > 0 { Some(single) } else { of_row() }
}

/// Both sides use the names of CSS.
fn cursor_icon(name: &str) -> egui::CursorIcon {
    use egui::CursorIcon as C;
    match name {
        "pointer" => C::PointingHand,
        "text" => C::Text,
        "vertical-text" => C::VerticalText,
        "crosshair" => C::Crosshair,
        "cell" => C::Cell,
        "move" => C::Move,
        "all-scroll" => C::AllScroll,
        "grab" => C::Grab,
        "grabbing" => C::Grabbing,
        "help" => C::Help,
        "wait" => C::Wait,
        "progress" => C::Progress,
        "not-allowed" => C::NotAllowed,
        "no-drop" => C::NoDrop,
        "copy" => C::Copy,
        "alias" => C::Alias,
        "zoom-in" => C::ZoomIn,
        "zoom-out" => C::ZoomOut,
        "ew-resize" | "e-resize" | "w-resize" => C::ResizeHorizontal,
        "ns-resize" | "n-resize" | "s-resize" => C::ResizeVertical,
        "nesw-resize" | "ne-resize" | "sw-resize" => C::ResizeNeSw,
        "nwse-resize" | "nw-resize" | "se-resize" => C::ResizeNwSe,
        "col-resize" => C::ResizeColumn,
        "row-resize" => C::ResizeRow,
        _ => C::Default,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_the_codes_of_linux() {
        let codes = [
            (Key::Escape, 1),
            (Key::Tab, 15),
            (Key::ControlLeft, 29),
            (Key::Backslash, 43),
            (Key::Slash, 53),
            (Key::Space, 57),
            (Key::F10, 68),
            (Key::Delete, 111),
        ];
        for (key, code) in codes {
            assert_eq!(key_code(key), Some(code), "{key:?}");
        }
    }
}
