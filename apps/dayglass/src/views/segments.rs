//! Date and time fields split into parts, like the browser's. A click picks a part, digits fill
//! it and jump to the next part, arrows step it. The value stays a plain string in the form:
//! `YYYY-MM-DD` or `HH:MM`.

use chrono::{Datelike, NaiveDate, NaiveTime, Timelike};
use eframe::egui::{
    Align2, CornerRadius, CursorIcon, Event, EventFilter, FocusDirection, Id, Key, Rect, Sense,
    StrokeKind, Ui, pos2, vec2,
};

use crate::theme::parts;
use crate::theme::{Theme, W};

const SIZE: f32 = 13.0;
const PAD_X: f32 = 10.0;
const HEIGHT: f32 = 33.0;

#[derive(Clone, Copy)]
struct Part {
    min: u32,
    max: u32,
    digits: usize,
}

const DATE: [Part; 3] = [
    Part {
        min: 1900,
        max: 2100,
        digits: 4,
    },
    Part {
        min: 1,
        max: 12,
        digits: 2,
    },
    Part {
        min: 1,
        max: 31,
        digits: 2,
    },
];
const TIME: [Part; 2] = [
    Part {
        min: 0,
        max: 23,
        digits: 2,
    },
    Part {
        min: 0,
        max: 59,
        digits: 2,
    },
];

/// Which part has the keyboard, and the digits typed into it so far.
#[derive(Clone, Default)]
struct State {
    part: usize,
    typed: String,
}

/// A `YYYY-MM-DD` field. Returns true when Enter was pressed in it.
pub fn date(ui: &mut Ui, t: &Theme, salt: &str, text: &mut String) -> bool {
    let d = NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d")
        .unwrap_or_else(|_| chrono::Local::now().date_naive());
    let mut v = [d.year().max(0) as u32, d.month(), d.day()];
    let enter = field(ui, t, salt, &DATE, "-", &mut v);
    // A day past the month's end becomes its last day, as in the browser.
    let last = (28..=31)
        .rev()
        .find(|&day| NaiveDate::from_ymd_opt(v[0] as i32, v[1], day).is_some())
        .unwrap_or(28);
    let next = format!("{:04}-{:02}-{:02}", v[0], v[1], v[2].min(last));
    if *text != next {
        *text = next;
    }
    enter
}

/// An `HH:MM` field. Returns true when Enter was pressed in it.
pub fn time(ui: &mut Ui, t: &Theme, salt: &str, text: &mut String) -> bool {
    let tm = NaiveTime::parse_from_str(text.trim(), "%H:%M").unwrap_or(NaiveTime::MIN);
    let mut v = [tm.hour(), tm.minute()];
    let enter = field(ui, t, salt, &TIME, ":", &mut v);
    let next = format!("{:02}:{:02}", v[0], v[1]);
    if *text != next {
        *text = next;
    }
    enter
}

fn step(p: Part, v: u32, up: bool) -> u32 {
    match (up, v) {
        (true, v) if v >= p.max => p.min,
        (true, v) => v + 1,
        (false, v) if v <= p.min => p.max,
        (false, v) => v - 1,
    }
}

/// Adds a digit to the part. Returns the new value and whether the part is full.
fn type_digit(p: Part, typed: &mut String, c: char) -> (u32, bool) {
    typed.push(c);
    let v: u32 = typed.parse().unwrap_or(0);
    // A part is full when no further digit could keep it in range: "3" fills an hour, "1" not.
    let full = typed.len() >= p.digits || v * 10 > p.max;
    let v = if full { v.clamp(p.min, p.max) } else { v };
    (v, full)
}

fn field(ui: &mut Ui, t: &Theme, salt: &str, ps: &[Part], sep: &str, v: &mut [u32]) -> bool {
    let id = Id::unique(("dayglass-segments", salt));
    let painter = ui.painter().clone();
    let digit_w = parts::text_size(&painter, "0", W::Medium, SIZE).x;
    let sep_w = parts::text_size(&painter, sep, W::Medium, SIZE).x;
    let width = PAD_X * 2.0
        + ps.iter()
            .map(|p| p.digits as f32 * digit_w + 2.0)
            .sum::<f32>()
        + sep_w * (ps.len() - 1) as f32;
    let mut st: State = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    // Tab past the last part, or Shift+Tab before the first, leaves the field. egui moves the
    // focus only when asked before the widget registers, so this runs before `interact`.
    let leave = ui
        .memory(|m| m.has_focus(id))
        .then(|| {
            ui.input(|i| {
                i.events.iter().find_map(|e| match e {
                    Event::Key {
                        key: Key::Tab,
                        pressed: true,
                        modifiers,
                        ..
                    } => Some(modifiers.shift),
                    _ => None,
                })
            })
        })
        .flatten()
        .and_then(|back| match back {
            true if st.part == 0 => Some(FocusDirection::Previous),
            false if st.part + 1 == ps.len() => Some(FocusDirection::Next),
            _ => None,
        });
    if let Some(dir) = leave {
        ui.memory_mut(|m| m.move_focus(dir));
    }
    let (rect, _) = ui.allocate_exact_size(vec2(width, HEIGHT), Sense::hover());
    let resp = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::Text);

    // Part rectangles, left to right.
    let mut x = rect.min.x + PAD_X;
    let boxes: Vec<Rect> = ps
        .iter()
        .map(|p| {
            let w = p.digits as f32 * digit_w + 2.0;
            let r = Rect::from_min_size(pos2(x, rect.center().y - 10.0), vec2(w, 20.0));
            x += w + sep_w;
            r
        })
        .collect();

    if resp.clicked() {
        resp.request_focus();
        if let Some(pos) = resp.interact_pointer_pos() {
            st.part = boxes
                .iter()
                .enumerate()
                .min_by(|a, b| {
                    let da = (a.1.center().x - pos.x).abs();
                    let db = (b.1.center().x - pos.x).abs();
                    da.total_cmp(&db)
                })
                .map_or(0, |(i, _)| i);
        }
        st.typed.clear();
    }
    let focused = resp.has_focus();
    let mut enter = false;
    // Focus that came by Tab forward lands in the same frame as the Tab press. That press must
    // not also step to the next part.
    let tabbed_in = resp.gained_focus() && !resp.clicked();
    if tabbed_in {
        // egui hands focus back (Shift+Tab) one frame after the key, so no Tab in this frame
        // means the focus came from below.
        let back = ui
            .input(|i| {
                i.events.iter().find_map(|e| match e {
                    Event::Key {
                        key: Key::Tab,
                        pressed: true,
                        modifiers,
                        ..
                    } => Some(modifiers.shift),
                    _ => None,
                })
            })
            .unwrap_or(true);
        st.part = if back { ps.len() - 1 } else { 0 };
        st.typed.clear();
    }
    if focused {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: false,
                },
            )
        });
        let events = ui.input(|i| i.events.clone());
        for ev in events {
            let part = ps[st.part];
            match ev {
                Event::Text(s) => {
                    for c in s.chars().filter(char::is_ascii_digit) {
                        let (val, full) = type_digit(ps[st.part], &mut st.typed, c);
                        v[st.part] = val;
                        if full {
                            st.typed.clear();
                            if st.part + 1 < ps.len() {
                                st.part += 1;
                            }
                        }
                    }
                }
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => match key {
                    Key::ArrowUp | Key::ArrowDown => {
                        v[st.part] = step(
                            part,
                            v[st.part].clamp(part.min, part.max),
                            key == Key::ArrowUp,
                        );
                        st.typed.clear();
                    }
                    Key::ArrowLeft => {
                        st.part = st.part.saturating_sub(1);
                        st.typed.clear();
                    }
                    Key::ArrowRight => {
                        st.part = (st.part + 1).min(ps.len() - 1);
                        st.typed.clear();
                    }
                    Key::Tab if tabbed_in || leave.is_some() => st.typed.clear(),
                    Key::Tab if modifiers.shift => {
                        st.typed.clear();
                        st.part -= 1;
                    }
                    Key::Tab => {
                        st.typed.clear();
                        st.part += 1;
                    }
                    Key::Backspace => {
                        st.typed.pop();
                        if !st.typed.is_empty() {
                            v[st.part] = st.typed.parse().unwrap_or(part.min);
                        }
                    }
                    Key::Enter => enter = true,
                    _ => {}
                },
                _ => {}
            }
        }
    }
    // A half-typed part counts as soon as the field lets go of the keyboard.
    if !focused && !st.typed.is_empty() {
        st.typed.clear();
    }
    for (i, p) in ps.iter().enumerate() {
        if !(focused && i == st.part && !st.typed.is_empty()) {
            v[i] = v[i].clamp(p.min, p.max);
        }
    }
    ui.data_mut(|d| d.insert_temp(id, st.clone()));

    let fill = ui.visuals().extreme_bg_color;
    let stroke = if focused {
        ui.visuals().selection.stroke
    } else {
        ui.visuals().widgets.inactive.bg_stroke
    };
    painter.rect(
        rect,
        CornerRadius::same(6),
        fill,
        stroke,
        StrokeKind::Inside,
    );
    for (i, (p, r)) in ps.iter().zip(&boxes).enumerate() {
        let on = focused && i == st.part;
        if on {
            painter.rect_filled(
                r.expand2(vec2(2.0, 0.0)),
                CornerRadius::same(4),
                Theme::tint(t.iris, 0.35),
            );
        }
        let shown = if on && !st.typed.is_empty() {
            format!("{:0>w$}", st.typed, w = p.digits)
        } else {
            format!("{:0w$}", v[i], w = p.digits)
        };
        parts::text(
            &painter,
            r.center(),
            Align2::CENTER_CENTER,
            &shown,
            W::Medium,
            SIZE,
            t.text,
        );
        if i + 1 < ps.len() {
            parts::text(
                &painter,
                pos2(r.max.x + sep_w / 2.0, r.center().y),
                Align2::CENTER_CENTER,
                sep,
                W::Medium,
                SIZE,
                t.subtle,
            );
        }
    }
    enter
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_fill_a_part_and_move_on() {
        let mut typed = String::new();
        assert_eq!(type_digit(TIME[0], &mut typed, '1'), (1, false));
        assert_eq!(type_digit(TIME[0], &mut typed, '4'), (14, true));
        let mut typed = String::new();
        // 3 cannot start an hour of two digits, so it is 03 at once.
        assert_eq!(type_digit(TIME[0], &mut typed, '3'), (3, true));
        let mut typed = String::new();
        assert_eq!(type_digit(TIME[1], &mut typed, '7'), (7, true));
        let mut typed = String::new();
        type_digit(TIME[0], &mut typed, '2');
        assert_eq!(type_digit(TIME[0], &mut typed, '9'), (23, true));
        let mut typed = String::new();
        type_digit(DATE[1], &mut typed, '0');
        assert_eq!(type_digit(DATE[1], &mut typed, '0'), (1, true));
    }

    #[test]
    fn arrows_wrap() {
        assert_eq!(step(TIME[0], 23, true), 0);
        assert_eq!(step(TIME[1], 0, false), 59);
        assert_eq!(step(DATE[1], 12, true), 1);
    }
}
