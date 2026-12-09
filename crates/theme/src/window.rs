//! A title bar in the app's theme. GNOME, KDE, Xfce and other desktops that frame windows would
//! draw their own title bar, which ignores the theme. Tiling compositors and macOS get none.
//!
//! The choice is shared by every Soroi Desktop app in `~/.config/soroi-desktop/window`.
//! A right click on the bar or Tailor's Appearance page changes it. The other apps pick it up within seconds.

use std::path::PathBuf;
use std::time::SystemTime;

use eframe::egui::{
    self, Align2, Color32, Context, CornerRadius, CursorIcon, Frame, Id, Painter, PointerButton, Pos2, Rect, ResizeDirection, Sense,
    Stroke, Ui, ViewportBuilder, ViewportCommand, pos2, vec2,
};

use crate::{Theme, W, font};

pub const HEIGHT: f32 = 38.0;
/// How close to the window edge the pointer starts a resize.
const EDGE: f32 = 5.0;
const CORNER: f32 = 14.0;
/// Seconds between checks of the shared file.
const RECHECK: f64 = 2.0;

/// Who draws the title bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bar {
    /// Soroi's own bar, except on tiling compositors and macOS.
    Auto,
    Own,
    /// The desktop's frame.
    System,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Buttons {
    Circles,
    Dots,
    Squares,
    Plain,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// Like GNOME's button-layout setting, else right.
    Auto,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prefs {
    pub bar: Bar,
    pub buttons: Buttons,
    pub side: Side,
}

impl Default for Prefs {
    fn default() -> Prefs {
        Prefs { bar: Bar::Auto, buttons: Buttons::Circles, side: Side::Auto }
    }
}

impl Buttons {
    pub const ALL: [Buttons; 4] = [Buttons::Circles, Buttons::Dots, Buttons::Squares, Buttons::Plain];

    pub fn key(self) -> &'static str {
        match self {
            Buttons::Circles => "circles",
            Buttons::Dots => "dots",
            Buttons::Squares => "squares",
            Buttons::Plain => "plain",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Buttons::Circles => "Circles",
            Buttons::Dots => "Colored dots",
            Buttons::Squares => "Squares",
            Buttons::Plain => "Icons only",
        }
    }
}

pub fn path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("SOROI_WINDOW_FILE") {
        return Some(PathBuf::from(p));
    }
    Some(dirs::config_dir()?.join("soroi-desktop").join("window"))
}

pub fn parse(s: &str) -> Prefs {
    let mut p = Prefs::default();
    for line in s.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim();
        match k.trim() {
            "title_bar" => {
                p.bar = match v {
                    "own" => Bar::Own,
                    "system" => Bar::System,
                    _ => Bar::Auto,
                }
            }
            "buttons" => p.buttons = Buttons::ALL.into_iter().find(|b| b.key() == v).unwrap_or(Buttons::Circles),
            "side" => {
                p.side = match v {
                    "left" => Side::Left,
                    "right" => Side::Right,
                    _ => Side::Auto,
                }
            }
            _ => {}
        }
    }
    p
}

pub fn render(p: &Prefs) -> String {
    let bar = match p.bar {
        Bar::Auto => "auto",
        Bar::Own => "own",
        Bar::System => "system",
    };
    let side = match p.side {
        Side::Auto => "auto",
        Side::Left => "left",
        Side::Right => "right",
    };
    format!(
        "# Soroi Desktop windows. title_bar: auto, own or system. buttons: circles, dots, squares or plain. side: auto, left or right.\n\
         title_bar = {bar}\nbuttons = {}\nside = {side}\n",
        p.buttons.key()
    )
}

pub fn load() -> Prefs {
    path().and_then(|p| std::fs::read_to_string(p).ok()).map(|s| parse(&s)).unwrap_or_default()
}

pub fn save(p: &Prefs) {
    let Some(path) = path() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, render(p));
}

fn modified() -> Option<SystemTime> {
    std::fs::metadata(path()?).ok()?.modified().ok()
}

/// Tiling compositors give windows no frame, so a bar would only take room.
fn tiling(var: &dyn Fn(&str) -> String) -> bool {
    let set = |k: &str| !var(k).is_empty();
    if ["HYPRLAND_INSTANCE_SIGNATURE", "SWAYSOCK", "I3SOCK", "NIRI_SOCKET"].into_iter().any(set) {
        return true;
    }
    let desk = var("XDG_CURRENT_DESKTOP").to_ascii_lowercase();
    const TILING: [&str; 13] =
        ["hyprland", "sway", "i3", "niri", "river", "dwl", "dwm", "bspwm", "qtile", "awesome", "xmonad", "herbstluftwm", "mango"];
    desk.split(':').any(|d| TILING.contains(&d))
}

pub fn own_bar(p: &Prefs) -> bool {
    if cfg!(target_os = "macos") {
        return false;
    }
    match p.bar {
        Bar::Own => true,
        Bar::System => false,
        Bar::Auto => !tiling(&|k| std::env::var(k).unwrap_or_default()),
    }
}

/// Turns the desktop's frame off when Soroi draws its own bar. Call it on the main window.
pub fn viewport(b: ViewportBuilder) -> ViewportBuilder {
    if own_bar(&load()) { b.with_decorations(false) } else { b }
}

/// GNOME's `button-layout` puts the buttons after the colon when they sit on the right.
fn gnome_side() -> Option<Side> {
    let out = std::process::Command::new("gsettings").args(["get", "org.gnome.desktop.wm.preferences", "button-layout"]).output().ok()?;
    let s = String::from_utf8_lossy(&out.stdout);
    let (left, _) = s.trim().trim_matches('\'').split_once(':')?;
    Some(if left.contains("close") { Side::Left } else { Side::Right })
}

#[derive(Clone)]
struct State {
    prefs: Prefs,
    stamp: Option<SystemTime>,
    checked: f64,
    own: bool,
    left: bool,
}

fn state(ctx: &Context) -> State {
    let id = Id::unique("soroi-window-prefs");
    let now = ctx.input(|i| i.time);
    let old: Option<State> = ctx.data(|d| d.get_temp(id));
    let st = match old {
        Some(s) if now - s.checked < RECHECK => return s,
        Some(s) if modified() == s.stamp => State { checked: now, ..s },
        old => {
            let prefs = load();
            let left = match prefs.side {
                Side::Left => true,
                Side::Right => false,
                Side::Auto => gnome_side() == Some(Side::Left),
            };
            let own = own_bar(&prefs);
            // The frame was set when the window opened. A change since then needs a command.
            match old {
                Some(o) if o.own != own => ctx.send_viewport_cmd(ViewportCommand::Decorations(!own)),
                None if own => ctx.send_viewport_cmd(ViewportCommand::Decorations(false)),
                _ => {}
            }
            State { prefs, stamp: modified(), checked: now, own, left }
        }
    };
    ctx.data_mut(|d| d.insert_temp(id, st.clone()));
    ctx.request_repaint_after(std::time::Duration::from_secs_f64(RECHECK));
    st
}

/// Draws the bar at the top of the root `ui` and handles window resizing at the edges.
/// Does nothing when the desktop draws the frame. Call it first in `App::ui`.
pub fn title_bar(ui: &mut Ui, t: &Theme, title: &str) {
    let ctx = ui.ctx().clone();
    let st = state(&ctx);
    if !st.own || ctx.input(|i| i.viewport().fullscreen.unwrap_or(false)) {
        return;
    }
    resize_edges(&ctx);
    egui::Panel::top("soroi-title-bar")
        .exact_size(HEIGHT)
        .resizable(false)
        .show_separator_line(false)
        .frame(Frame::NONE.fill(t.base))
        .show(ui, |ui| draw(ui, t, title, &st));
}

#[derive(Clone, Copy, PartialEq)]
enum Btn {
    Close,
    Max,
    Min,
}

fn draw(ui: &mut Ui, t: &Theme, title: &str, st: &State) {
    let ctx = ui.ctx().clone();
    let rect = ui.max_rect();
    let bar = ui.interact(rect, Id::unique("soroi-title-bar-drag"), Sense::click_and_drag());
    let (focused, maximized) = ctx.input(|i| (i.viewport().focused.unwrap_or(true), i.viewport().maximized.unwrap_or(false)));
    let p = ui.painter().clone();
    let color = if focused { t.subtle } else { t.muted };
    p.text(rect.center(), Align2::CENTER_CENTER, title, font(W::SemiBold, 13.0), color);

    let style = st.prefs.buttons;
    let (w, gap) = match style {
        Buttons::Circles => (24.0, 10.0),
        Buttons::Dots => (14.0, 9.0),
        Buttons::Squares => (34.0, 2.0),
        Buttons::Plain => (26.0, 4.0),
    };
    let order = if st.left { [Btn::Close, Btn::Min, Btn::Max] } else { [Btn::Min, Btn::Max, Btn::Close] };
    let total = 3.0 * w + 2.0 * gap;
    let pad = if style == Buttons::Squares { 4.0 } else { 12.0 };
    let mut x = if st.left { rect.min.x + pad } else { rect.max.x - pad - total };
    let group = Rect::from_min_size(pos2(x, rect.min.y), vec2(total, rect.height()));
    let group_hot = ui.rect_contains_pointer(group);
    for b in order {
        let h = if style == Buttons::Squares { HEIGHT - 8.0 } else { w };
        let r = Rect::from_center_size(pos2(x + w / 2.0, rect.center().y), vec2(w, h.max(w.min(HEIGHT - 8.0))));
        let resp = ui.interact(r.expand(if style == Buttons::Dots { 4.0 } else { 0.0 }), Id::unique(("soroi-title-btn", b as u8)), Sense::click());
        let hot = resp.hovered();
        let down = resp.is_pointer_button_down_on();
        paint_button(&p, t, style, b, r, hot, down, group_hot, focused, maximized);
        if resp.clicked() {
            ctx.send_viewport_cmd(match b {
                Btn::Close => ViewportCommand::Close,
                Btn::Max => ViewportCommand::Maximized(!maximized),
                Btn::Min => ViewportCommand::Minimized(true),
            });
        }
        x += w + gap;
    }

    if bar.double_clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    } else if bar.drag_started_by(PointerButton::Primary) {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
    bar.context_menu(|ui| menu(ui, st));
}

#[allow(clippy::too_many_arguments)]
fn paint_button(p: &Painter, t: &Theme, style: Buttons, b: Btn, r: Rect, hot: bool, down: bool, group_hot: bool, focused: bool, maximized: bool) {
    let c = r.center();
    let danger = b == Btn::Close;
    let glyph_size = match style {
        Buttons::Dots => 3.2,
        Buttons::Squares | Buttons::Plain => 5.0,
        Buttons::Circles => 4.0,
    };
    let (fill, ink) = match style {
        Buttons::Circles => {
            let fill = if hot && danger {
                t.love
            } else if down {
                t.hl_high
            } else if hot {
                t.hl_med
            } else {
                t.hl_low
            };
            let ink = if hot && danger { t.on_accent(t.love) } else { t.text };
            (Some(fill), Some(ink))
        }
        Buttons::Dots => {
            let accent = match b {
                Btn::Close => t.love,
                Btn::Min => t.gold,
                Btn::Max => t.pine,
            };
            let fill = if focused || group_hot { accent } else { t.hl_med };
            let fill = if down { fill.gamma_multiply(0.8) } else { fill };
            (Some(fill), group_hot.then(|| t.on_accent(accent).gamma_multiply(0.85)))
        }
        Buttons::Squares => {
            let fill = if hot && danger {
                Some(t.love)
            } else if down {
                Some(t.hl_med)
            } else if hot {
                Some(t.hl_low)
            } else {
                None
            };
            (fill, Some(if hot && danger { t.on_accent(t.love) } else { t.subtle }))
        }
        Buttons::Plain => {
            let ink = if hot && danger {
                t.love
            } else if hot {
                t.text
            } else {
                t.subtle
            };
            (None, Some(ink))
        }
    };
    if let Some(f) = fill {
        match style {
            Buttons::Squares => p.rect_filled(r, CornerRadius::same(6), f),
            _ => p.circle_filled(c, r.width().min(r.height()) / 2.0, f),
        };
    }
    let Some(ink) = ink else { return };
    let ink = if focused || hot { ink } else { ink.gamma_multiply(0.7) };
    glyph(p, b, c, glyph_size, ink, maximized);
}

fn glyph(p: &Painter, b: Btn, c: Pos2, s: f32, ink: Color32, maximized: bool) {
    let st = Stroke::new(if s < 4.0 { 1.3 } else { 1.4 }, ink);
    match b {
        Btn::Close => {
            p.line_segment([c + vec2(-s, -s), c + vec2(s, s)], st);
            p.line_segment([c + vec2(-s, s), c + vec2(s, -s)], st);
        }
        Btn::Min => {
            p.line_segment([c + vec2(-s, 0.0), c + vec2(s, 0.0)], st);
        }
        Btn::Max if maximized => {
            let k = s * 0.8;
            let back = Rect::from_min_max(c + vec2(-k + 2.0, -k - 1.0), c + vec2(k + 1.0, k - 2.0));
            p.line_segment([back.left_top(), back.right_top()], st);
            p.line_segment([back.right_top(), back.right_bottom()], st);
            let front = Rect::from_min_max(c + vec2(-k - 1.0, -k + 2.0), c + vec2(k - 2.0, k + 1.0));
            p.rect_stroke(front, CornerRadius::same(1), st, egui::StrokeKind::Middle);
        }
        Btn::Max => {
            let r = Rect::from_center_size(c, vec2(s * 1.9, s * 1.9));
            p.rect_stroke(r, CornerRadius::same(1), st, egui::StrokeKind::Middle);
        }
    }
}

/// The prefs the bar uses now. Reads the shared file at most every few seconds.
pub fn prefs(ctx: &Context) -> Prefs {
    state(ctx).prefs
}

/// Saves the prefs. This app and the other open apps pick them up within seconds.
pub fn set(ctx: &Context, p: Prefs) {
    save(&p);
    // Marks the state old but keeps it, so state() sees a frame change and sends the command.
    let id = Id::unique("soroi-window-prefs");
    ctx.data_mut(|d| {
        if let Some(st) = d.get_temp::<State>(id) {
            d.insert_temp(id, State { checked: f64::NEG_INFINITY, stamp: None, ..st });
        }
    });
    ctx.request_repaint();
}

/// A sample of the window buttons in one style, for a settings page.
pub fn sample(p: &Painter, t: &Theme, style: Buttons, rect: Rect, left: bool) {
    let (w, gap) = match style {
        Buttons::Circles => (20.0, 8.0),
        Buttons::Dots => (12.0, 8.0),
        Buttons::Squares => (28.0, 2.0),
        Buttons::Plain => (22.0, 4.0),
    };
    let order = if left { [Btn::Close, Btn::Min, Btn::Max] } else { [Btn::Min, Btn::Max, Btn::Close] };
    let total = 3.0 * w + 2.0 * gap;
    let mut x = if left { rect.min.x + 10.0 } else { rect.max.x - 10.0 - total };
    for b in order {
        let h = if style == Buttons::Squares { rect.height() - 8.0 } else { w };
        let r = Rect::from_center_size(pos2(x + w / 2.0, rect.center().y), vec2(w, h));
        paint_button(p, t, style, b, r, false, false, false, true, false);
        x += w + gap;
    }
}

fn menu(ui: &mut Ui, st: &State) {
    let mut p = st.prefs;
    ui.set_min_width(190.0);
    ui.label(egui::RichText::new("Window buttons").font(font(W::SemiBold, 12.0)).weak());
    for b in Buttons::ALL {
        if ui.selectable_label(p.buttons == b, b.label()).clicked() {
            p.buttons = b;
        }
    }
    ui.separator();
    ui.label(egui::RichText::new("Buttons on the").font(font(W::SemiBold, 12.0)).weak());
    for (side, label) in [(Side::Auto, "Same side as GNOME"), (Side::Left, "Left"), (Side::Right, "Right")] {
        if ui.selectable_label(p.side == side, label).clicked() {
            p.side = side;
        }
    }
    ui.separator();
    if ui.button("Use the desktop's title bar").on_hover_text("Set title_bar = auto in ~/.config/soroi-desktop/window to get this bar back").clicked() {
        p.bar = Bar::System;
    }
    if p != st.prefs {
        set(ui.ctx(), p);
        ui.close();
    }
}

/// Starts a resize when the pointer presses near the window edge. Without the desktop's frame,
/// the window has no other border to grab.
fn resize_edges(ctx: &Context) {
    let (maximized, pos, pressed) =
        ctx.input(|i| (i.viewport().maximized.unwrap_or(false), i.pointer.hover_pos(), i.pointer.primary_pressed()));
    let Some(pos) = pos.filter(|_| !maximized) else { return };
    let r = ctx.content_rect();
    let near = |d: f32, lim: f32| d <= lim;
    let (l, rt, top, bot) = (pos.x - r.min.x, r.max.x - pos.x, pos.y - r.min.y, r.max.y - pos.y);
    let dir = match (near(l, CORNER) && near(top, CORNER), near(rt, CORNER) && near(top, CORNER), near(l, CORNER) && near(bot, CORNER), near(rt, CORNER) && near(bot, CORNER)) {
        (true, ..) if near(l, EDGE) || near(top, EDGE) => Some(ResizeDirection::NorthWest),
        (_, true, ..) if near(rt, EDGE) || near(top, EDGE) => Some(ResizeDirection::NorthEast),
        (_, _, true, _) if near(l, EDGE) || near(bot, EDGE) => Some(ResizeDirection::SouthWest),
        (.., true) if near(rt, EDGE) || near(bot, EDGE) => Some(ResizeDirection::SouthEast),
        _ if near(top, EDGE) => Some(ResizeDirection::North),
        _ if near(bot, EDGE) => Some(ResizeDirection::South),
        _ if near(l, EDGE) => Some(ResizeDirection::West),
        _ if near(rt, EDGE) => Some(ResizeDirection::East),
        _ => None,
    };
    let Some(dir) = dir else { return };
    ctx.set_cursor_icon(match dir {
        ResizeDirection::North => CursorIcon::ResizeNorth,
        ResizeDirection::South => CursorIcon::ResizeSouth,
        ResizeDirection::East => CursorIcon::ResizeEast,
        ResizeDirection::West => CursorIcon::ResizeWest,
        ResizeDirection::NorthEast => CursorIcon::ResizeNorthEast,
        ResizeDirection::NorthWest => CursorIcon::ResizeNorthWest,
        ResizeDirection::SouthEast => CursorIcon::ResizeSouthEast,
        ResizeDirection::SouthWest => CursorIcon::ResizeSouthWest,
    });
    if pressed {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefs_round_trip() {
        let p = Prefs { bar: Bar::Own, buttons: Buttons::Squares, side: Side::Left };
        assert_eq!(parse(&render(&p)), p);
        assert_eq!(parse("buttons = nonsense\n"), Prefs::default());
    }

    #[test]
    fn spots_tiling_compositors() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |k: &str| pairs.iter().find(|(a, _)| *a == k).map(|(_, v)| v.to_string()).unwrap_or_default()
        };
        assert!(tiling(&env(&[("HYPRLAND_INSTANCE_SIGNATURE", "abc")])));
        assert!(tiling(&env(&[("XDG_CURRENT_DESKTOP", "niri")])));
        assert!(!tiling(&env(&[("XDG_CURRENT_DESKTOP", "GNOME")])));
        assert!(!tiling(&env(&[("XDG_CURRENT_DESKTOP", "KDE")])));
        assert!(!tiling(&env(&[("XDG_CURRENT_DESKTOP", "ubuntu:GNOME")])));
    }
}
