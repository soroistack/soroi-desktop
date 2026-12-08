//! Painted parts the views share. Panels and inputs are told apart by fill tone, never by a border.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, Id, Painter, Pos2, Rect, Response, Sense,
    Shape, Stroke, TextEdit, Ui, Vec2, pos2, vec2,
};

use super::{Theme, W, font, motion};

pub fn text(p: &Painter, pos: Pos2, anchor: Align2, s: &str, w: W, size: f32, c: Color32) -> Rect {
    p.text(pos, anchor, s, font(w, size), c)
}

pub fn text_size(p: &Painter, s: &str, w: W, size: f32) -> Vec2 {
    p.layout_no_wrap(s.to_string(), font(w, size), Color32::PLACEHOLDER)
        .size()
}

/// Cuts `s` to `max` px with an ellipsis.
pub fn fit(p: &Painter, s: &str, w: W, size: f32, max: f32) -> String {
    if text_size(p, s, w, size).x <= max {
        return s.to_string();
    }
    let mut out: String = s.to_string();
    while !out.is_empty() && text_size(p, &format!("{out}…"), w, size).x > max {
        out.pop();
    }
    format!("{out}…")
}

pub fn small(ui: &mut Ui, t: &Theme, s: &str) {
    ui.label(
        egui::RichText::new(s)
            .font(font(W::Regular, 12.0))
            .color(t.subtle),
    );
}

pub fn heading(ui: &mut Ui, t: &Theme, s: &str, size: f32) {
    ui.label(
        egui::RichText::new(s)
            .font(font(W::SemiBold, size))
            .color(t.text),
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Key,
    Lock,
    Eye,
    EyeOff,
    Copy,
    Plus,
    Trash,
    Gear,
    History,
    Globe,
    Note,
    Terminal,
    File,
    Check,
    X,
    Undo,
    Dice,
    Shield,
    Clock,
    Scan,
}

/// Paints an icon in a 16 px box scaled to `size`.
pub fn icon(p: &Painter, center: Pos2, ic: Icon, size: f32, c: Color32) {
    let k = size / 16.0;
    let pt = |x: f32, y: f32| center + vec2((x - 8.0) * k, (y - 8.0) * k);
    let st = Stroke::new(1.5, c);
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(
            pts.iter().map(|&(x, y)| pt(x, y)).collect(),
            st,
        ));
    };
    let closed = |pts: &[(f32, f32)]| {
        p.add(Shape::closed_line(
            pts.iter().map(|&(x, y)| pt(x, y)).collect(),
            st,
        ));
    };
    let arc = |cx: f32, cy: f32, r: f32, from: f32, to: f32| -> Vec<(f32, f32)> {
        (0..=24)
            .map(|i| {
                let a = (from + (to - from) * i as f32 / 24.0).to_radians();
                (cx + r * a.cos(), cy + r * a.sin())
            })
            .collect()
    };
    match ic {
        Icon::Key => {
            line(&arc(5.5, 10.5, 3.0, 0.0, 360.0));
            line(&[(7.6, 8.4), (13.5, 2.5)]);
            line(&[(11.0, 5.0), (13.0, 7.0)]);
            line(&[(12.5, 3.5), (14.0, 5.0)]);
        }
        Icon::Lock => {
            closed(&[(3.5, 7.5), (12.5, 7.5), (12.5, 14.0), (3.5, 14.0)]);
            line(&arc(8.0, 5.5, 3.0, 180.0, 360.0));
            line(&[(5.0, 5.5), (5.0, 7.5)]);
            line(&[(11.0, 5.5), (11.0, 7.5)]);
        }
        Icon::Eye | Icon::EyeOff => {
            line(&arc(8.0, 14.0, 9.0, 222.0, 318.0));
            line(&arc(8.0, 2.0, 9.0, 42.0, 138.0));
            line(&arc(8.0, 8.0, 2.0, 0.0, 360.0));
            if ic == Icon::EyeOff {
                line(&[(2.5, 2.5), (13.5, 13.5)]);
            }
        }
        Icon::Copy => {
            closed(&[(5.5, 5.5), (13.5, 5.5), (13.5, 13.5), (5.5, 13.5)]);
            line(&[
                (3.0, 10.5),
                (2.5, 10.5),
                (2.5, 2.5),
                (10.5, 2.5),
                (10.5, 3.0),
            ]);
        }
        Icon::Plus => {
            line(&[(8.0, 3.0), (8.0, 13.0)]);
            line(&[(3.0, 8.0), (13.0, 8.0)]);
        }
        Icon::Trash => {
            line(&[(2.5, 4.5), (13.5, 4.5)]);
            line(&[(6.0, 4.5), (6.0, 2.5), (10.0, 2.5), (10.0, 4.5)]);
            line(&[(4.0, 4.5), (4.8, 13.5), (11.2, 13.5), (12.0, 4.5)]);
        }
        Icon::Gear => {
            line(&arc(8.0, 8.0, 2.2, 0.0, 360.0));
            for i in 0..8 {
                let a = (i as f32 * 45.0).to_radians();
                line(&[
                    (8.0 + 4.3 * a.cos(), 8.0 + 4.3 * a.sin()),
                    (8.0 + 6.0 * a.cos(), 8.0 + 6.0 * a.sin()),
                ]);
            }
            line(&arc(8.0, 8.0, 4.3, 0.0, 360.0));
        }
        Icon::Scan => {
            line(&[(2.5, 5.5), (2.5, 2.5), (5.5, 2.5)]);
            line(&[(10.5, 2.5), (13.5, 2.5), (13.5, 5.5)]);
            line(&[(13.5, 10.5), (13.5, 13.5), (10.5, 13.5)]);
            line(&[(5.5, 13.5), (2.5, 13.5), (2.5, 10.5)]);
            line(&[(4.5, 8.0), (11.5, 8.0)]);
        }
        Icon::History | Icon::Clock => {
            line(&arc(
                8.0,
                8.0,
                5.5,
                if ic == Icon::History { -150.0 } else { 0.0 },
                if ic == Icon::History { 180.0 } else { 360.0 },
            ));
            line(&[(8.0, 4.8), (8.0, 8.0), (10.5, 9.5)]);
            if ic == Icon::History {
                line(&[(1.5, 6.0), (2.5, 8.0), (4.5, 6.8)]);
            }
        }
        Icon::Globe => {
            line(&arc(8.0, 8.0, 5.5, 0.0, 360.0));
            line(&[(2.5, 8.0), (13.5, 8.0)]);
            line(&arc(8.0 + 6.0, 8.0, 7.6, 136.0, 224.0));
            line(&arc(8.0 - 6.0, 8.0, 7.6, -44.0, 44.0));
        }
        Icon::Note => {
            closed(&[(3.5, 2.5), (12.5, 2.5), (12.5, 13.5), (3.5, 13.5)]);
            line(&[(6.0, 6.0), (10.0, 6.0)]);
            line(&[(6.0, 8.5), (10.0, 8.5)]);
            line(&[(6.0, 11.0), (8.5, 11.0)]);
        }
        Icon::Terminal => {
            closed(&[(2.0, 3.0), (14.0, 3.0), (14.0, 13.0), (2.0, 13.0)]);
            line(&[(4.5, 6.0), (6.5, 8.0), (4.5, 10.0)]);
            line(&[(8.0, 10.0), (11.0, 10.0)]);
        }
        Icon::File => {
            closed(&[
                (3.5, 2.0),
                (9.5, 2.0),
                (12.5, 5.0),
                (12.5, 14.0),
                (3.5, 14.0),
            ]);
            line(&[(9.5, 2.0), (9.5, 5.0), (12.5, 5.0)]);
            line(&[(5.5, 8.5), (10.5, 8.5)]);
            line(&[(5.5, 11.0), (10.5, 11.0)]);
        }
        Icon::Check => line(&[(3.5, 8.5), (6.5, 11.5), (12.5, 4.5)]),
        Icon::X => {
            line(&[(4.0, 4.0), (12.0, 12.0)]);
            line(&[(12.0, 4.0), (4.0, 12.0)]);
        }
        Icon::Undo => {
            line(&arc(9.0, 9.0, 4.0, -90.0, 90.0));
            line(&[(9.0, 5.0), (3.5, 5.0)]);
            line(&[(6.0, 2.5), (3.5, 5.0), (6.0, 7.5)]);
            line(&[(9.0, 13.0), (6.0, 13.0)]);
        }
        Icon::Dice => {
            closed(&[(2.5, 2.5), (13.5, 2.5), (13.5, 13.5), (2.5, 13.5)]);
            for (x, y) in [
                (5.5, 5.5),
                (10.5, 10.5),
                (8.0, 8.0),
                (10.5, 5.5),
                (5.5, 10.5),
            ] {
                p.circle_filled(pt(x, y), 0.9 * k, c);
            }
        }
        Icon::Shield => {
            closed(&[
                (8.0, 2.0),
                (13.0, 4.0),
                (12.5, 9.0),
                (8.0, 14.0),
                (3.5, 9.0),
                (3.0, 4.0),
            ]);
            line(&[(5.8, 8.0), (7.5, 9.7), (10.5, 6.3)]);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Btn {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

/// Button with an optional icon. No border: the kinds differ by fill.
pub fn button(ui: &mut Ui, t: &Theme, label: &str, kind: Btn, ic: Option<Icon>) -> Response {
    let p = ui.painter().clone();
    let ts = text_size(&p, label, W::SemiBold, 13.0);
    let iw = if ic.is_some() { 22.0 } else { 0.0 };
    let w = 28.0 + iw + ts.x;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 34.0), Sense::click());
    let enabled = ui.is_enabled();
    let resp = if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    };
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered() && enabled);
    let (fill, tc) = match kind {
        Btn::Primary => (
            t.iris.lerp_to_gamma(t.text, 0.12 * hover),
            t.on_accent(t.iris),
        ),
        Btn::Secondary => (t.overlay.lerp_to_gamma(t.hl_med, hover), t.text),
        Btn::Ghost => (
            t.hl_low.gamma_multiply(hover),
            t.subtle.lerp_to_gamma(t.text, hover),
        ),
        Btn::Danger => (
            Theme::tint(t.love, 0.14 + 0.1 * hover),
            t.readable(t.love, t.surface),
        ),
    };
    let (fill, tc) = if enabled {
        (fill, tc)
    } else {
        (fill.gamma_multiply(0.5), tc.gamma_multiply(0.5))
    };
    p.rect_filled(rect, CornerRadius::same(7), fill);
    let mut x = rect.min.x + 14.0;
    if let Some(ic) = ic {
        icon(&p, pos2(x + 7.0, rect.center().y), ic, 15.0, tc);
        x += iw;
    }
    text(
        &p,
        pos2(x, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        W::SemiBold,
        13.0,
        tc,
    );
    resp
}

/// Square icon button with a hover fill.
pub fn icon_button(ui: &mut Ui, t: &Theme, ic: Icon, tip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
    let resp = resp
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tip);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(7), t.hl_low.gamma_multiply(hover));
    icon(
        p,
        rect.center(),
        ic,
        15.0,
        t.subtle.lerp_to_gamma(t.text, hover),
    );
    resp
}

/// A one-line input on a filled background. Focus shows as a brighter fill.
pub fn input(
    ui: &mut Ui,
    t: &Theme,
    id: Id,
    value: &mut String,
    hint: &str,
    password: bool,
    width: f32,
) -> Response {
    input_sized(ui, t, id, value, hint, password, width, W::Regular)
}

#[allow(clippy::too_many_arguments)]
pub fn input_sized(
    ui: &mut Ui,
    t: &Theme,
    id: Id,
    value: &mut String,
    hint: &str,
    password: bool,
    width: f32,
    w: W,
) -> Response {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 36.0), Sense::hover());
    let focused = ui.memory(|m| m.has_focus(id));
    let lit = motion::toggle(ui.ctx(), id.with("focus"), focused);
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(7),
        t.overlay.lerp_to_gamma(t.hl_med, 0.55 * lit),
    );
    let inner = rect.shrink2(vec2(12.0, 8.0));
    let edit = TextEdit::singleline(value)
        .id(id)
        .frame(egui::Frame::NONE)
        .password(password)
        .font(font(w, 14.0))
        .text_color(t.text)
        .hint_text(
            egui::RichText::new(hint)
                .color(t.muted)
                .font(font(W::Regular, 14.0)),
        )
        .desired_width(inner.width());
    // A child Ui keeps the full 36 px row allocated above, so the item spacing stays.
    ui.new_child(egui::UiBuilder::new().max_rect(inner))
        .add(edit)
}

/// A multi-line input on a filled background.
pub fn area(
    ui: &mut Ui,
    t: &Theme,
    id: Id,
    value: &mut String,
    hint: &str,
    rows: usize,
    mono: bool,
) -> Response {
    let width = ui.available_width();
    let focused = ui.memory(|m| m.has_focus(id));
    let lit = motion::toggle(ui.ctx(), id.with("focus"), focused);
    egui::Frame::NONE
        .fill(t.overlay.lerp_to_gamma(t.hl_med, 0.55 * lit))
        .corner_radius(7)
        .inner_margin(egui::Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.add(
                TextEdit::multiline(value)
                    .id(id)
                    .frame(egui::Frame::NONE)
                    .font(font(if mono { W::Mono } else { W::Regular }, 13.0))
                    .text_color(t.text)
                    .hint_text(egui::RichText::new(hint).color(t.muted))
                    .desired_rows(rows)
                    .desired_width(width - 24.0),
            )
        })
        .inner
}

/// A two-state switch with its label on the right.
pub fn switch(ui: &mut Ui, t: &Theme, on: &mut bool, label: &str) -> Response {
    let p = ui.painter().clone();
    let ts = text_size(&p, label, W::Regular, 13.0);
    let (rect, mut resp) = ui.allocate_exact_size(vec2(40.0 + ts.x, 24.0), Sense::click());
    let resp2 = resp.clone().on_hover_cursor(CursorIcon::PointingHand);
    if resp2.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let k = motion::toggle(ui.ctx(), resp.id.with("on"), *on);
    let track = Rect::from_min_size(rect.min + vec2(0.0, 3.0), vec2(32.0, 18.0));
    p.rect_filled(
        track,
        CornerRadius::same(9),
        t.hl_med.lerp_to_gamma(t.iris, k),
    );
    let knob = pos2(track.min.x + 9.0 + 14.0 * k, track.center().y);
    p.circle_filled(knob, 6.5, if *on { t.on_accent(t.iris) } else { t.text });
    text(
        &p,
        pos2(rect.min.x + 40.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        W::Regular,
        13.0,
        t.text,
    );
    resp
}

/// The app mark, like assets/icon.svg: a key on a dark tile.
pub fn brand(p: &Painter, rect: Rect) {
    let k = rect.width() / 32.0;
    let gold = Color32::from_rgb(0xf6, 0xc1, 0x77);
    p.rect_filled(
        rect,
        CornerRadius::same((7.0 * k) as u8),
        Color32::from_rgb(0x19, 0x17, 0x24),
    );
    let at = |x: f32, y: f32| rect.min + vec2(x * k, y * k);
    let st = Stroke::new(2.4 * k, gold);
    p.circle_stroke(at(12.0, 19.0), 5.0 * k, st);
    p.line_segment([at(15.6, 15.4), at(24.0, 7.0)], st);
    p.line_segment([at(20.5, 10.5), at(23.5, 13.5)], st);
    p.line_segment([at(22.6, 8.4), at(25.0, 10.8)], st);
}

/// A row in a list: fills on hover, brighter fill when selected.
pub fn row(ui: &mut Ui, t: &Theme, id: Id, height: f32, selected: bool) -> (Rect, Response) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let resp = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .union(resp);
    let hover = motion::toggle(ui.ctx(), id.with("hover"), resp.hovered());
    let fill = if selected {
        t.hl_med
    } else {
        t.hl_low.gamma_multiply(hover)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    (rect, resp)
}
