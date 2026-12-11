use std::sync::{Arc, Mutex};

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, Key, Order, Pos2, Rect, Sense, Stroke,
    StrokeKind, TextureHandle, Ui, Vec2, ViewportCommand, pos2, vec2,
};

use super::Pending;
use crate::cli::Options;
use crate::image::{Image, PxRect};
use crate::platform::hypr::WindowRect;
use crate::shell::{self, Look, Shot};
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Handle {
    N,
    S,
    E,
    W,
    NE,
    NW,
    SE,
    SW,
}

impl Handle {
    const ALL: [Handle; 8] = [
        Handle::NW,
        Handle::N,
        Handle::NE,
        Handle::E,
        Handle::SE,
        Handle::S,
        Handle::SW,
        Handle::W,
    ];

    fn pos(self, r: Rect) -> Pos2 {
        let (x, y) = match self {
            Handle::N => (r.center().x, r.top()),
            Handle::S => (r.center().x, r.bottom()),
            Handle::E => (r.right(), r.center().y),
            Handle::W => (r.left(), r.center().y),
            Handle::NE => (r.right(), r.top()),
            Handle::NW => (r.left(), r.top()),
            Handle::SE => (r.right(), r.bottom()),
            Handle::SW => (r.left(), r.bottom()),
        };
        pos2(x, y)
    }

    fn cursor(self) -> CursorIcon {
        match self {
            Handle::N | Handle::S => CursorIcon::ResizeVertical,
            Handle::E | Handle::W => CursorIcon::ResizeHorizontal,
            Handle::NE | Handle::SW => CursorIcon::ResizeNeSw,
            Handle::NW | Handle::SE => CursorIcon::ResizeNwSe,
        }
    }

    /// The rectangle after this handle moves to `p`. Dragging past the other side flips it.
    fn apply(self, r: Rect, p: Pos2) -> Rect {
        let (mut a, mut b) = (r.min, r.max);
        match self {
            Handle::N => a.y = p.y,
            Handle::S => b.y = p.y,
            Handle::E => b.x = p.x,
            Handle::W => a.x = p.x,
            Handle::NE => (b.x, a.y) = (p.x, p.y),
            Handle::NW => a = p,
            Handle::SE => b = p,
            Handle::SW => (a.x, b.y) = (p.x, p.y),
        }
        Rect::from_two_pos(a, b)
    }
}

#[derive(Clone, Copy, Debug)]
enum Drag {
    None,
    /// Pressed on free space. It becomes a new area at the first move, or a click on release.
    Press(Pos2),
    New(Pos2),
    Move(Vec2),
    Resize(Handle, Rect),
}

pub struct Overlay {
    look: Look,
    shot: Option<Shot>,
    tex: TextureHandle,
    px_size: Vec2,
    windows: Vec<Rect>,
    sel: Option<Rect>,
    drag: Drag,
    preset: Option<[f32; 4]>,
    bar_size: Vec2,
    pending: Arc<Mutex<Option<Pending>>>,
    /// Input time of the first frame.
    opened: Option<f64>,
    /// How far the dim and the hint have faded in, from 0 to 1.
    shown: f32,
}

/// The dim fades in, so the overlay does not darken the screen in one frame.
/// A launcher that dims the screen fades that dim out just before, and a hard cut then looks like a blink.
const FADE_IN: f64 = 0.16;

/// A press that moves less than this, in points, is a click.
const SLOP: f32 = 2.0;

fn fade_in(since: f64) -> f32 {
    let x = (since / FADE_IN).clamp(0.0, 1.0) as f32;
    1.0 - (1.0 - x).powi(3)
}

impl Overlay {
    pub fn new(
        ctx: &egui::Context,
        opts: Options,
        image: Arc<Image>,
        windows: Vec<WindowRect>,
        pending: Arc<Mutex<Option<Pending>>>,
    ) -> Overlay {
        crate::theme::install(ctx);
        Overlay {
            look: Look::new(opts.theme),
            shot: Shot::new(opts.screenshot),
            tex: shell::texture(ctx, "frozen", &image),
            px_size: vec2(image.w as f32, image.h as f32),
            windows: windows
                .iter()
                .map(|w| Rect::from_min_size(pos2(w.x, w.y), vec2(w.w, w.h)))
                .collect(),
            sel: None,
            drag: Drag::None,
            preset: opts.area,
            bar_size: vec2(420.0, 46.0),
            pending,
            opened: None,
            shown: 1.0,
        }
    }

    fn finish(&mut self, ctx: &egui::Context, screen: Rect, action: Option<Action>) {
        let pending = match (action, self.sel) {
            (Some(Action::Edit), Some(s)) => Some(Pending::Edit(self.px_rect(screen, s))),
            (Some(Action::Copy), Some(s)) => Some(Pending::Copy(self.px_rect(screen, s))),
            (Some(Action::Record), Some(s)) => Some(Pending::Record {
                x: s.left() - screen.left(),
                y: s.top() - screen.top(),
                w: s.width(),
                h: s.height(),
            }),
            _ => None,
        };
        if let Ok(mut p) = self.pending.lock() {
            *p = pending;
        }
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    /// Converts a selection in points to pixels of the frozen picture.
    fn px_rect(&self, screen: Rect, s: Rect) -> PxRect {
        let k = self.px_size.x / screen.width().max(1.0);
        let x0 = ((s.left() - screen.left()) * k).round().max(0.0);
        let y0 = ((s.top() - screen.top()) * k).round().max(0.0);
        let x1 = ((s.right() - screen.left()) * k)
            .round()
            .min(self.px_size.x);
        let y1 = ((s.bottom() - screen.top()) * k)
            .round()
            .min(self.px_size.y);
        PxRect {
            x: x0 as u32,
            y: y0 as u32,
            w: (x1 - x0).max(1.0) as u32,
            h: (y1 - y0).max(1.0) as u32,
        }
    }

    fn window_at(&self, screen: Rect, p: Pos2) -> Rect {
        let local = p - screen.min.to_vec2();
        self.windows
            .iter()
            .find(|w| w.contains(local))
            .map(|w| w.translate(screen.min.to_vec2()).intersect(screen))
            .unwrap_or(screen)
    }

    fn handle_at(&self, p: Pos2) -> Option<Handle> {
        let s = self.sel?;
        Handle::ALL
            .into_iter()
            .find(|h| h.pos(s).distance(p) <= 10.0)
    }

    fn pointer(&mut self, ui: &mut Ui, screen: Rect) {
        let resp = ui.interact(screen, egui::Id::unique("canvas"), Sense::click_and_drag());
        let hover = ui.ctx().pointer_hover_pos();
        let (origin, down) = ui.input(|i| (i.pointer.press_origin(), i.pointer.primary_down()));
        let pos = ui
            .ctx()
            .pointer_latest_pos()
            .map(|p| p.clamp(screen.min, screen.max));

        // egui starts a drag only after 6 points or a long hold, so the area would jump into view.
        // Track the press here instead: the area follows the pointer from the first move.
        if down && matches!(self.drag, Drag::None) && resp.is_pointer_button_down_on() {
            let o = origin.unwrap_or_default();
            self.drag = match (self.handle_at(o), self.sel) {
                (Some(h), Some(s)) => Drag::Resize(h, s),
                (None, Some(s)) if s.contains(o) => Drag::Move(o - s.min),
                _ => Drag::Press(o),
            };
        }
        if let Some(p) = pos.filter(|_| down) {
            match self.drag {
                Drag::Press(o) if p.distance(o) >= SLOP => {
                    self.drag = Drag::New(o);
                    self.sel = Some(Rect::from_two_pos(o, p));
                }
                Drag::New(o) => self.sel = Some(Rect::from_two_pos(o, p)),
                Drag::Move(grab) => {
                    if let Some(s) = self.sel {
                        let max = (screen.max - s.size()).max(screen.min);
                        let min = (p - grab).clamp(screen.min, max);
                        self.sel = Some(Rect::from_min_size(min, s.size()));
                    }
                }
                Drag::Resize(h, start) => self.sel = Some(h.apply(start, p).intersect(screen)),
                Drag::Press(_) | Drag::None => {}
            }
        }
        if !down {
            let p = pos.or(hover).unwrap_or_default();
            match self.drag {
                // A tiny area is a slip of the hand during a click.
                Drag::New(o)
                    if self
                        .sel
                        .is_some_and(|s| s.width() < 4.0 || s.height() < 4.0) =>
                {
                    self.sel = Some(self.window_at(screen, o));
                }
                Drag::Press(_) if !self.sel.is_some_and(|s| s.contains(p)) => {
                    self.sel = Some(self.window_at(screen, p));
                }
                Drag::Resize(..)
                    if self
                        .sel
                        .is_some_and(|s| s.width() < 4.0 || s.height() < 4.0) =>
                {
                    self.sel = None;
                }
                _ => {}
            }
            self.drag = Drag::None;
        }
        if resp.double_clicked() && self.sel.is_some() {
            self.finish(ui.ctx(), screen, Some(Action::Edit));
        }
        if resp.secondary_clicked() {
            self.finish(ui.ctx(), screen, None);
        }

        let cursor = match (self.drag, hover) {
            (Drag::Move(_), _) => CursorIcon::Grabbing,
            (Drag::Resize(h, _), _) => h.cursor(),
            (Drag::New(_), _) => CursorIcon::Crosshair,
            (Drag::None | Drag::Press(_), Some(p)) => match (self.handle_at(p), self.sel) {
                (Some(h), _) => h.cursor(),
                (None, Some(s)) if s.contains(p) => CursorIcon::Grab,
                _ => CursorIcon::Crosshair,
            },
            (Drag::None | Drag::Press(_), None) => CursorIcon::Crosshair,
        };
        ui.ctx().set_cursor_icon(cursor);
    }

    fn keys(&mut self, ctx: &egui::Context, screen: Rect) {
        let (esc, enter, c, r, a) = ctx.input(|i| {
            (
                i.key_pressed(Key::Escape),
                i.key_pressed(Key::Enter) || i.key_pressed(Key::Space),
                i.key_pressed(Key::C),
                i.key_pressed(Key::R),
                i.key_pressed(Key::A),
            )
        });
        if esc {
            self.finish(ctx, screen, None);
        } else if a {
            self.sel = Some(screen);
        } else if self.sel.is_some() && matches!(self.drag, Drag::None) {
            let action = if enter {
                Some(Action::Edit)
            } else if c {
                Some(Action::Copy)
            } else if r {
                Some(Action::Record)
            } else {
                None
            };
            if action.is_some() {
                self.finish(ctx, screen, action);
            }
        }
    }

    fn paint(&self, ui: &Ui, t: &Theme, screen: Rect) {
        ui.painter().image(
            self.tex.id(),
            screen,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        let mut p = ui.painter().clone();
        p.multiply_opacity(self.shown);
        let p = &p;
        let dim = Color32::from_black_alpha(120);
        let hover = ui.ctx().pointer_hover_pos();
        let focus = match (self.sel, self.drag, hover) {
            (Some(s), _, _) => Some(s),
            (None, Drag::None | Drag::Press(_), Some(h)) if !self.windows.is_empty() => {
                Some(self.window_at(screen, h))
            }
            _ => None,
        };
        let Some(f) = focus else {
            p.rect_filled(screen, CornerRadius::ZERO, dim);
            self.hint(p, t, screen);
            return;
        };
        for r in [
            Rect::from_min_max(screen.min, pos2(screen.right(), f.top())),
            Rect::from_min_max(pos2(screen.left(), f.bottom()), screen.max),
            Rect::from_min_max(pos2(screen.left(), f.top()), pos2(f.left(), f.bottom())),
            Rect::from_min_max(pos2(f.right(), f.top()), pos2(screen.right(), f.bottom())),
        ] {
            if r.is_positive() {
                p.rect_filled(r, CornerRadius::ZERO, dim);
            }
        }
        let Some(s) = self.sel else {
            // Window under the pointer, before anything is selected.
            p.rect_stroke(
                f,
                CornerRadius::ZERO,
                Stroke::new(2.0, t.iris),
                StrokeKind::Inside,
            );
            self.hint(p, t, screen);
            return;
        };
        p.rect_stroke(
            s,
            CornerRadius::ZERO,
            Stroke::new(1.0, Color32::from_black_alpha(160)),
            StrokeKind::Outside,
        );
        p.rect_stroke(
            s,
            CornerRadius::ZERO,
            Stroke::new(1.5, Color32::WHITE),
            StrokeKind::Inside,
        );
        if matches!(self.drag, Drag::None | Drag::Press(_)) {
            for h in Handle::ALL {
                let c = h.pos(s);
                p.circle_filled(c, 5.0, Color32::WHITE);
                p.circle_stroke(c, 5.0, Stroke::new(1.5, t.iris));
            }
        }
        let px = self.px_rect(screen, s);
        let label = format!("{} × {}", px.w, px.h);
        let size = parts::text_size(p, &label, W::MonoMedium, 12.0) + vec2(16.0, 10.0);
        let above = s.top() - size.y - 8.0 >= screen.top();
        let at = if above {
            pos2(s.left(), s.top() - size.y - 8.0)
        } else {
            pos2(s.left() + 8.0, s.top() + 8.0)
        };
        let chip = Rect::from_min_size(at, size);
        p.rect_filled(chip, CornerRadius::same(6), t.surface.gamma_multiply(0.92));
        parts::text(
            p,
            chip.center(),
            Align2::CENTER_CENTER,
            &label,
            W::MonoMedium,
            12.0,
            t.text,
        );
    }

    fn hint(&self, p: &egui::Painter, t: &Theme, screen: Rect) {
        let line = "Drag to select an area or click a window.   A  whole screen    Esc  cancel";
        let size = parts::text_size(p, line, W::Medium, 13.0) + vec2(28.0, 18.0);
        let chip = Rect::from_center_size(pos2(screen.center().x, screen.top() + 40.0), size);
        p.rect_filled(chip, CornerRadius::same(10), t.surface.gamma_multiply(0.94));
        p.rect_stroke(
            chip,
            CornerRadius::same(10),
            Stroke::new(1.0, t.hl_med),
            StrokeKind::Inside,
        );
        parts::text(
            p,
            chip.center(),
            Align2::CENTER_CENTER,
            line,
            W::Medium,
            13.0,
            t.text,
        );
    }

    fn bar(&mut self, ctx: &egui::Context, t: &Theme, screen: Rect) -> Option<Option<Action>> {
        let s = self.sel?;
        if !matches!(self.drag, Drag::None | Drag::Press(_)) {
            return None;
        }
        let gap = 12.0;
        let below = s.bottom() + gap + self.bar_size.y <= screen.bottom();
        let above = s.top() - gap - self.bar_size.y >= screen.top();
        let y = if below {
            s.bottom() + gap
        } else if above {
            s.top() - gap - self.bar_size.y
        } else {
            s.bottom() - gap - self.bar_size.y
        };
        let x = (s.center().x - self.bar_size.x / 2.0).clamp(
            screen.left() + 8.0,
            (screen.right() - self.bar_size.x - 8.0).max(8.0),
        );
        let mut clicked = None;
        let resp = egui::Area::new(egui::Id::unique("bar"))
            .order(Order::Foreground)
            .fixed_pos(pos2(x, y))
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(t.surface)
                    .stroke(Stroke::new(1.0, t.hl_med))
                    .corner_radius(CornerRadius::same(12))
                    .shadow(t.shadow_sm())
                    .inner_margin(6)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
                        ui.horizontal(|ui| {
                            if parts::action(ui, t, Icon::Markup, "Mark up", "Enter", true)
                                .clicked()
                            {
                                clicked = Some(Some(Action::Edit));
                            }
                            if parts::action(ui, t, Icon::Copy, "Copy", "C", false).clicked() {
                                clicked = Some(Some(Action::Copy));
                            }
                            if parts::action(ui, t, Icon::Record, "Record", "R", false).clicked() {
                                clicked = Some(Some(Action::Record));
                            }
                            parts::divider(ui, t);
                            if parts::tool(ui, t, Icon::X, false, "Cancel (Esc)").clicked() {
                                clicked = Some(None);
                            }
                        });
                    });
            });
        self.bar_size = resp.response.rect.size();
        clicked
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Edit,
    Copy,
    Record,
}

impl eframe::App for Overlay {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let t = self.look.apply(&ctx);
        let screen = ui.max_rect();
        let now = ctx.input(|i| i.time);
        let since = now - *self.opened.get_or_insert(now);
        self.shown = if self.shot.is_some() {
            1.0
        } else {
            fade_in(since)
        };
        if self.shown < 1.0 {
            ctx.request_repaint();
        }
        if let Some([x, y, w, h]) = self.preset.take() {
            self.sel = Some(Rect::from_min_size(screen.min + vec2(x, y), vec2(w, h)));
        }
        self.keys(&ctx, screen);
        self.pointer(ui, screen);
        self.paint(ui, &t, screen);
        if let Some(action) = self.bar(&ctx, &t, screen) {
            self.finish(&ctx, screen, action);
        }
        if let Some(shot) = &mut self.shot {
            shot.tick(&ctx, true);
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 1.0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, RawInput};

    fn frame(ctx: &egui::Context, o: &mut Overlay, time: f64, events: Vec<Event>) {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0));
        let input = RawInput {
            screen_rect: Some(screen),
            time: Some(time),
            events,
            ..RawInput::default()
        };
        let mut out = ctx.run_ui(input, |ui| o.pointer(ui, screen));
        out.textures_delta.clear();
    }

    fn overlay(ctx: &egui::Context) -> Overlay {
        let windows = [
            WindowRect {
                x: 10.0,
                y: 40.0,
                w: 900.0,
                h: 1000.0,
            },
            WindowRect {
                x: 930.0,
                y: 40.0,
                w: 980.0,
                h: 1000.0,
            },
        ];
        let opts = Options::parse(&[]).unwrap();
        let image = Arc::new(Image {
            w: 1,
            h: 1,
            rgba: vec![0; 4],
        });
        Overlay::new(ctx, opts, image, windows.to_vec(), Arc::default())
    }

    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    /// Presses at `from` and releases at `to`, one frame each, as a real pointer does.
    fn press(from: Pos2, to: Pos2) -> Option<Rect> {
        let ctx = egui::Context::default();
        let mut o = overlay(&ctx);
        frame(&ctx, &mut o, 0.0, vec![Event::PointerMoved(from)]);
        frame(&ctx, &mut o, 0.02, vec![button(from, true)]);
        frame(&ctx, &mut o, 0.04, vec![Event::PointerMoved(to)]);
        frame(&ctx, &mut o, 0.06, vec![Event::PointerMoved(to)]);
        frame(&ctx, &mut o, 0.08, vec![button(to, false)]);
        o.sel
    }

    #[test]
    fn a_click_selects_the_window_under_it() {
        let at = pos2(1400.0, 500.0);
        assert_eq!(
            press(at, at),
            Some(Rect::from_min_size(pos2(930.0, 40.0), vec2(980.0, 1000.0)))
        );
        let bar = pos2(500.0, 10.0);
        assert_eq!(
            press(bar, bar),
            Some(Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0)))
        );
    }

    #[test]
    fn the_area_follows_the_pointer_from_the_first_move() {
        let ctx = egui::Context::default();
        let mut o = overlay(&ctx);
        let from = pos2(100.0, 100.0);
        frame(&ctx, &mut o, 0.0, vec![Event::PointerMoved(from)]);
        frame(&ctx, &mut o, 0.02, vec![button(from, true)]);
        assert_eq!(o.sel, None, "a press alone selects nothing yet");
        frame(
            &ctx,
            &mut o,
            0.04,
            vec![Event::PointerMoved(pos2(103.0, 104.0))],
        );
        assert_eq!(
            o.sel,
            Some(Rect::from_min_max(from, pos2(103.0, 104.0))),
            "no egui drag threshold"
        );
        frame(
            &ctx,
            &mut o,
            0.06,
            vec![Event::PointerMoved(pos2(300.0, 200.0))],
        );
        frame(&ctx, &mut o, 0.08, vec![button(pos2(300.0, 200.0), false)]);
        assert_eq!(o.sel, Some(Rect::from_min_max(from, pos2(300.0, 200.0))));
    }

    #[test]
    fn a_long_hold_without_moving_is_a_click() {
        let ctx = egui::Context::default();
        let mut o = overlay(&ctx);
        let at = pos2(1400.0, 500.0);
        frame(&ctx, &mut o, 0.0, vec![Event::PointerMoved(at)]);
        frame(&ctx, &mut o, 0.02, vec![button(at, true)]);
        frame(&ctx, &mut o, 1.5, vec![]);
        assert_eq!(o.sel, None, "holding still does not start an area");
        frame(&ctx, &mut o, 1.6, vec![button(at, false)]);
        assert_eq!(
            o.sel,
            Some(Rect::from_min_size(pos2(930.0, 40.0), vec2(980.0, 1000.0)))
        );
    }

    #[test]
    fn the_dim_fades_in_once() {
        assert_eq!(fade_in(0.0), 0.0);
        assert!(fade_in(FADE_IN / 2.0) > 0.5);
        assert_eq!(fade_in(FADE_IN), 1.0);
        assert_eq!(fade_in(10.0), 1.0);
    }

    #[test]
    fn a_drag_selects_its_area() {
        let r = press(pos2(100.0, 100.0), pos2(500.0, 400.0)).unwrap();
        assert_eq!(
            r,
            Rect::from_min_max(pos2(100.0, 100.0), pos2(500.0, 400.0))
        );
    }
}
