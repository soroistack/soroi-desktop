use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::epaint::RectShape;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, Event, Key, Layout, Painter, Pos2,
    Rect, Sense, Stroke, StrokeKind, TextureHandle, Ui, UiBuilder, ViewportCommand, pos2, vec2,
};

use super::marks::{self, Mark, Shape, Size, Tool};
use super::paint::{self, View};
use super::render;
use crate::image::Image;
use crate::shell::{self, Look, Shot};
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, layout};

/// Mark colors from the Rosé Pine palette of the Soroi apps, iris first. Keys 1 to 8 pick them.
pub const COLORS: [Color32; 8] = [
    Color32::from_rgb(0xc4, 0xa7, 0xe7),
    Color32::from_rgb(0xeb, 0x6f, 0x92),
    Color32::from_rgb(0xf6, 0xc1, 0x77),
    Color32::from_rgb(0x9c, 0xcf, 0xd8),
    Color32::from_rgb(0x3e, 0x8f, 0xb0),
    Color32::from_rgb(0xeb, 0xbc, 0xba),
    Color32::from_rgb(0x19, 0x17, 0x24),
    Color32::from_rgb(0xe0, 0xde, 0xf4),
];

const COLOR_KEYS: [Key; 8] = [
    Key::Num1,
    Key::Num2,
    Key::Num3,
    Key::Num4,
    Key::Num5,
    Key::Num6,
    Key::Num7,
    Key::Num8,
];

const TOOLS: [(Tool, Icon, &str, Key); 11] = [
    (Tool::Pointer, Icon::Pointer, "Select and move (V)", Key::V),
    (Tool::Arrow, Icon::Arrow, "Arrow (A)", Key::A),
    (Tool::Box, Icon::Box, "Box (R)", Key::R),
    (Tool::Ellipse, Icon::Ellipse, "Ellipse (E)", Key::E),
    (Tool::Pen, Icon::Pen, "Pen (P)", Key::P),
    (Tool::Marker, Icon::Marker, "Marker (M)", Key::M),
    (
        Tool::Highlight,
        Icon::Highlight,
        "Highlight: lighter or darker (H)",
        Key::H,
    ),
    (Tool::Text, Icon::Text, "Text (T)", Key::T),
    (Tool::Step, Icon::Step, "Numbered step (N)", Key::N),
    (Tool::Pixelate, Icon::Pixelate, "Pixelate (X)", Key::X),
    (Tool::Crop, Icon::Crop, "Crop (C)", Key::C),
];

const BAR_H: f32 = 64.0;
/// The height of the bar with two rows.
const BAR2_H: f32 = 108.0;
/// The width the tools, Copy and Save need in one row.
const ONE_ROW: f32 = 780.0;
/// The room for Copy and Save.
const ACTIONS_W: f32 = 212.0;

/// One mark of each kind, for screenshots and the export test.
pub fn sample_marks(w: f32, h: f32) -> Vec<Mark> {
    let p = |x: f32, y: f32| pos2(w * x, h * y);
    let m = |shape, color, size| Mark { shape, color, size };
    vec![
        m(
            Shape::Pixelate(Rect::from_min_max(p(0.36, 0.45), p(0.51, 0.81))),
            COLORS[0],
            Size::M,
        ),
        m(
            Shape::Box(Rect::from_min_max(p(0.72, 0.145), p(0.97, 0.33))),
            COLORS[0],
            Size::M,
        ),
        m(
            Shape::Arrow {
                from: p(0.6, 0.4),
                to: p(0.705, 0.3),
            },
            COLORS[0],
            Size::M,
        ),
        m(
            Shape::Text {
                at: p(0.42, 0.37),
                text: "Late orders".into(),
            },
            COLORS[0],
            Size::M,
        ),
        m(
            Shape::Step {
                at: p(0.965, 0.065),
                n: 1,
            },
            COLORS[4],
            Size::M,
        ),
        m(
            Shape::Ellipse(Rect::from_min_max(p(0.69, 0.74), p(0.81, 0.82))),
            COLORS[3],
            Size::M,
        ),
        m(
            Shape::Marker(Rect::from_min_max(p(0.205, 0.075), p(0.305, 0.125))),
            COLORS[2],
            Size::M,
        ),
        m(
            Shape::Highlight {
                rect: Rect::from_min_max(p(0.06, 0.285), p(0.35, 0.42)),
                dark: false,
            },
            COLORS[0],
            Size::M,
        ),
    ]
}

/// What the window hands back when it closes.
pub enum Outcome {
    Save(Image),
    Discard,
}

#[derive(Clone, Copy, Debug)]
enum Drag {
    Draw,
    Move(Pos2),
    Crop(Pos2),
}

#[derive(Clone, PartialEq)]
struct Snapshot {
    marks: Vec<Mark>,
    crop: Option<Rect>,
}

pub struct Editor {
    look: Look,
    shot: Option<Shot>,
    base: Image,
    texture: TextureHandle,
    shown_pixelation: Vec<(Rect, Size)>,
    marks: Vec<Mark>,
    crop: Option<Rect>,
    history: Vec<Snapshot>,
    at: usize,
    tool: Tool,
    before_crop: Tool,
    color: Color32,
    /// New highlights darken instead of lighten.
    dark: bool,
    size: Size,
    selected: Option<usize>,
    drawing: Option<Mark>,
    drag: Option<Drag>,
    editing: Option<usize>,
    crop_draft: Option<Rect>,
    toast: Option<(String, Instant)>,
    /// The color and size popover is open.
    palette: bool,
    pill_w: f32,
    confirm_until: Option<Instant>,
    saved: bool,
    out: Arc<Mutex<Option<Outcome>>>,
}

impl Editor {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        base: Image,
        opts: &crate::cli::Options,
        out: Arc<Mutex<Option<Outcome>>>,
    ) -> Editor {
        crate::theme::install(&cc.egui_ctx);
        let mut e = Editor {
            look: Look::new(opts.theme),
            shot: Shot::new(opts.screenshot.clone()),
            texture: shell::texture(&cc.egui_ctx, "picture", &base),
            base,
            shown_pixelation: Vec::new(),
            marks: Vec::new(),
            crop: None,
            history: vec![Snapshot {
                marks: Vec::new(),
                crop: None,
            }],
            at: 0,
            tool: Tool::Arrow,
            before_crop: Tool::Arrow,
            color: COLORS[0],
            dark: false,
            size: Size::M,
            selected: None,
            drawing: None,
            drag: None,
            editing: None,
            crop_draft: None,
            toast: None,
            palette: false,
            pill_w: 520.0,
            confirm_until: None,
            saved: false,
            out,
        };
        if opts.sample {
            e.sample();
        }
        e
    }

    /// Marks for screenshots of the editor.
    fn sample(&mut self) {
        self.marks = sample_marks(self.base.w as f32, self.base.h as f32);
        self.commit();
        self.selected = Some(2);
        self.tool = Tool::Pointer;
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            marks: self.marks.clone(),
            crop: self.crop,
        }
    }

    fn commit(&mut self) {
        let s = self.snapshot();
        if self.history.get(self.at) == Some(&s) {
            return;
        }
        self.history.truncate(self.at + 1);
        self.history.push(s);
        self.at = self.history.len() - 1;
        self.saved = false;
    }

    fn restore(&mut self, to: usize) {
        self.finish_text();
        if let Some(s) = self.history.get(to).cloned() {
            self.at = to;
            self.marks = s.marks;
            self.crop = s.crop;
            self.selected = None;
        }
    }

    fn dirty(&self) -> bool {
        self.at > 0 && !self.saved
    }

    fn next_step(&self) -> u32 {
        self.marks
            .iter()
            .filter_map(|m| {
                if let Shape::Step { n, .. } = m.shape {
                    Some(n)
                } else {
                    None
                }
            })
            .max()
            .unwrap_or(0)
            + 1
    }

    fn set_tool(&mut self, tool: Tool) {
        self.finish_text();
        if tool == Tool::Crop && self.tool != Tool::Crop {
            self.before_crop = self.tool;
            self.crop_draft = self.crop;
        }
        if tool != Tool::Pointer {
            self.selected = None;
        }
        self.tool = tool;
    }

    fn finish_text(&mut self) {
        if let Some(i) = self.editing.take() {
            if self.marks.get(i).is_some_and(|m| m.is_empty()) {
                self.marks.remove(i);
                self.selected = None;
            } else {
                self.commit();
            }
        }
    }

    fn apply_crop(&mut self) {
        let full = Rect::from_min_size(Pos2::ZERO, vec2(self.base.w as f32, self.base.h as f32));
        self.crop = self
            .crop_draft
            .map(|r| r.intersect(full))
            .filter(|r| r.width() >= 4.0 && r.height() >= 4.0 && *r != full);
        self.commit();
        self.tool = self.before_crop;
    }

    /// Keeps the shown picture in step with the pixelated areas.
    fn refresh_texture(&mut self, ctx: &egui::Context) {
        let now: Vec<(Rect, Size)> = self
            .marks
            .iter()
            .filter_map(|m| {
                if let Shape::Pixelate(r) = m.shape {
                    Some((r, m.size))
                } else {
                    None
                }
            })
            .collect();
        if now != self.shown_pixelation {
            let img = render::pixelated(&self.base, &self.marks);
            self.texture = shell::texture(ctx, "picture", &img);
            self.shown_pixelation = now;
        }
    }

    fn rendered(&self, painter: &Painter) -> Result<Image, String> {
        let measure = paint::measurer(painter);
        render::render(&self.base, &self.marks, self.crop, &measure)
    }

    fn copy(&mut self, painter: &Painter) {
        let result = self
            .rendered(painter)
            .and_then(|img| img.png_bytes())
            .and_then(|png| crate::platform::clipboard::copy_png(&png));
        self.toast = Some((
            match result {
                Ok(()) => "Copied to the clipboard".into(),
                Err(e) => format!("Copy failed: {e}"),
            },
            Instant::now(),
        ));
    }

    fn save(&mut self, ctx: &egui::Context, painter: &Painter) {
        self.finish_text();
        match self.rendered(painter) {
            Ok(img) => {
                self.saved = true;
                self.close(ctx, Outcome::Save(img));
            }
            Err(e) => self.toast = Some((format!("Save failed: {e}"), Instant::now())),
        }
    }

    fn close(&mut self, ctx: &egui::Context, outcome: Outcome) {
        if let Ok(mut o) = self.out.lock() {
            *o = Some(outcome);
        }
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    /// Esc closes. With unsaved marks, the first Esc only asks.
    fn try_discard(&mut self, ctx: &egui::Context) {
        let asked = self.confirm_until.is_some_and(|t| Instant::now() < t);
        if !self.dirty() || asked {
            self.saved = true;
            self.close(ctx, Outcome::Discard);
        } else {
            self.confirm_until = Some(Instant::now() + Duration::from_secs(3));
            self.toast = Some((
                "Unsaved marks. Press Esc again to discard, Enter to save".into(),
                Instant::now(),
            ));
        }
    }

    fn text_input(&mut self, ctx: &egui::Context) {
        let Some(i) = self.editing else { return };
        let events = ctx.input(|inp| inp.events.clone());
        let mut done = false;
        for ev in events {
            let Some(Mark {
                shape: Shape::Text { text, .. },
                ..
            }) = self.marks.get_mut(i)
            else {
                return;
            };
            match ev {
                Event::Text(s) | Event::Paste(s) => text.push_str(&s),
                Event::Key {
                    key: Key::Backspace,
                    pressed: true,
                    ..
                } => {
                    text.pop();
                }
                Event::Key {
                    key: Key::Enter,
                    pressed: true,
                    modifiers,
                    ..
                } if modifiers.shift => text.push('\n'),
                Event::Key {
                    key: Key::Enter | Key::Escape,
                    pressed: true,
                    ..
                } => done = true,
                _ => {}
            }
        }
        if done {
            self.finish_text();
        }
        ctx.request_repaint_after(Duration::from_millis(500));
    }

    fn keys(&mut self, ctx: &egui::Context, painter: &Painter) {
        let (cmd, shift, copy) = ctx.input(|i| {
            (
                i.modifiers.command,
                i.modifiers.shift,
                i.events.iter().any(|e| matches!(e, Event::Copy)),
            )
        });
        let pressed = |k: Key| ctx.input(|i| i.key_pressed(k));
        if self.palette && pressed(Key::Escape) {
            self.palette = false;
            return;
        }
        if copy || (cmd && pressed(Key::C)) {
            self.copy(painter);
        } else if cmd && pressed(Key::S) {
            self.save(ctx, painter);
        } else if cmd && (pressed(Key::Y) || (shift && pressed(Key::Z))) {
            if self.at + 1 < self.history.len() {
                self.restore(self.at + 1);
            }
        } else if cmd && pressed(Key::Z) {
            if self.at > 0 {
                self.restore(self.at - 1);
            }
        } else if pressed(Key::Enter) {
            if self.tool == Tool::Crop {
                self.apply_crop();
            } else {
                self.save(ctx, painter);
            }
        } else if pressed(Key::Escape) {
            if self.tool == Tool::Crop {
                self.crop_draft = None;
                self.tool = self.before_crop;
            } else if self.selected.is_some() {
                self.selected = None;
            } else {
                self.try_discard(ctx);
            }
        } else if pressed(Key::Delete) || pressed(Key::Backspace) {
            if let Some(i) = self.selected.take() {
                self.marks.remove(i);
                self.commit();
            }
        } else if !cmd && let Some(&(tool, ..)) = TOOLS.iter().find(|(.., k)| pressed(*k)) {
            // H on the highlight tool switches between lighter and darker.
            if tool == Tool::Highlight && self.tool == Tool::Highlight {
                self.set_dark(!self.dark);
            }
            self.set_tool(tool);
        } else if !cmd && let Some(i) = COLOR_KEYS.iter().position(|k| pressed(*k)) {
            if !self.shading() {
                self.set_color(COLORS[i]);
            } else if i < 2 {
                self.set_dark(i == 1);
            }
        }
    }

    fn view(&self, canvas: Rect, ppp: f32) -> (View, Rect) {
        let full = Rect::from_min_size(Pos2::ZERO, vec2(self.base.w as f32, self.base.h as f32));
        let region = if self.tool == Tool::Crop {
            full
        } else {
            self.crop.unwrap_or(full)
        };
        let room = canvas.shrink(24.0);
        // Never larger than one picture pixel per screen pixel. Upscaled screenshots look blurry.
        let zoom = (room.width() / region.width())
            .min(room.height() / region.height())
            .min(1.0 / ppp)
            .max(0.01);
        let origin = canvas.center() - region.center().to_vec2() * zoom;
        (View { origin, zoom }, region)
    }

    fn top_mark(&self, p: Pos2, v: &View, painter: &Painter) -> Option<usize> {
        let measure = paint::measurer(painter);
        let slack = 6.0 / v.zoom;
        (0..self.marks.len())
            .rev()
            .find(|&i| self.marks[i].hit(p, slack, &measure))
    }

    fn canvas(&mut self, ui: &mut Ui, t: &Theme, canvas: Rect) {
        let (v, region) = self.view(canvas, ui.ctx().pixels_per_point());
        let resp = ui.interact(
            canvas,
            egui::Id::unique("editor-canvas"),
            Sense::click_and_drag(),
        );
        let painter = ui.painter().with_clip_rect(canvas);
        let pos = ui.ctx().pointer_latest_pos().map(|p| v.to_image(p));
        let origin = ui
            .input(|i| i.pointer.press_origin())
            .map(|p| v.to_image(p));
        let shift = ui.input(|i| i.modifiers.shift);

        if resp.drag_started()
            && let Some(o) = origin
        {
            self.finish_text();
            self.drag = match self.tool {
                Tool::Pointer => match self.top_mark(o, &v, &painter) {
                    Some(i) => {
                        self.selected = Some(i);
                        Some(Drag::Move(o))
                    }
                    None => {
                        self.selected = None;
                        None
                    }
                },
                Tool::Crop => Some(Drag::Crop(o)),
                Tool::Arrow
                | Tool::Box
                | Tool::Ellipse
                | Tool::Pen
                | Tool::Marker
                | Tool::Highlight
                | Tool::Pixelate => {
                    let shape = match self.tool {
                        Tool::Arrow => Shape::Arrow { from: o, to: o },
                        Tool::Box => Shape::Box(Rect::from_two_pos(o, o)),
                        Tool::Ellipse => Shape::Ellipse(Rect::from_two_pos(o, o)),
                        Tool::Pen => Shape::Pen(vec![o]),
                        Tool::Marker => Shape::Marker(Rect::from_two_pos(o, o)),
                        Tool::Highlight => Shape::Highlight {
                            rect: Rect::from_two_pos(o, o),
                            dark: self.dark,
                        },
                        _ => Shape::Pixelate(Rect::from_two_pos(o, o)),
                    };
                    self.drawing = Some(Mark {
                        shape,
                        color: self.color,
                        size: self.size,
                    });
                    Some(Drag::Draw)
                }
                Tool::Text | Tool::Step => None,
            };
        }
        if let (Some(p), true) = (pos, resp.dragged()) {
            match self.drag {
                Some(Drag::Move(last)) => {
                    if let Some(m) = self.selected.and_then(|i| self.marks.get_mut(i)) {
                        m.translate(p - last);
                    }
                    self.drag = Some(Drag::Move(p));
                }
                Some(Drag::Crop(o)) => self.crop_draft = Some(Rect::from_two_pos(o, p)),
                Some(Drag::Draw) => {
                    if let Some(m) = &mut self.drawing {
                        if let Some(r) = m.area_mut() {
                            let o = origin.unwrap_or(p);
                            *r = if shift {
                                marks::square(o, p)
                            } else {
                                Rect::from_two_pos(o, p)
                            };
                        }
                        match &mut m.shape {
                            Shape::Arrow { from, to } => {
                                *to = if shift {
                                    marks::snap_angle(*from, p)
                                } else {
                                    p
                                }
                            }
                            Shape::Pen(pts)
                                if pts.last().is_none_or(|l| l.distance(p) * v.zoom > 1.5) =>
                            {
                                pts.push(p);
                            }
                            _ => {}
                        }
                    }
                }
                None => {}
            }
        }
        if resp.drag_stopped() {
            match self.drag.take() {
                Some(Drag::Draw) => {
                    if let Some(m) = self.drawing.take().filter(|m| !m.is_empty()) {
                        self.marks.push(m);
                        self.commit();
                    }
                }
                Some(Drag::Move(_)) => self.commit(),
                _ => {}
            }
        }
        // A click has no press origin any more in the frame of the release.
        if resp.clicked()
            && let Some(p) = origin.or(resp.interact_pointer_pos().map(|p| v.to_image(p)))
        {
            self.click(p, &v, &painter);
        }
        if resp.double_clicked()
            && self.tool == Tool::Pointer
            && let Some(i) = self
                .selected
                .filter(|&i| matches!(self.marks[i].shape, Shape::Text { .. }))
        {
            self.editing = Some(i);
        }

        self.paint(&painter, t, &v, region, canvas);
        let hover_cursor = match self.tool {
            Tool::Pointer => match (self.drag, pos.and_then(|p| self.top_mark(p, &v, &painter))) {
                (Some(Drag::Move(_)), _) => CursorIcon::Grabbing,
                (_, Some(_)) => CursorIcon::Grab,
                _ => CursorIcon::Default,
            },
            Tool::Text => CursorIcon::Text,
            _ => CursorIcon::Crosshair,
        };
        if resp.hovered() || self.drag.is_some() {
            ui.ctx().set_cursor_icon(hover_cursor);
        }
    }

    fn click(&mut self, p: Pos2, v: &View, painter: &Painter) {
        let was_editing = self.editing.is_some();
        self.finish_text();
        match self.tool {
            Tool::Pointer => self.selected = self.top_mark(p, v, painter),
            Tool::Text if !was_editing => {
                let hit = self
                    .top_mark(p, v, painter)
                    .filter(|&i| matches!(self.marks[i].shape, Shape::Text { .. }));
                let i = hit.unwrap_or_else(|| {
                    let at = p - vec2(self.size.font() * 0.45, self.size.font() * 0.7);
                    self.marks.push(Mark {
                        shape: Shape::Text {
                            at,
                            text: String::new(),
                        },
                        color: self.color,
                        size: self.size,
                    });
                    self.marks.len() - 1
                });
                self.editing = Some(i);
            }
            Tool::Step => {
                let n = self.next_step();
                self.marks.push(Mark {
                    shape: Shape::Step { at: p, n },
                    color: self.color,
                    size: self.size,
                });
                self.commit();
            }
            _ => {}
        }
    }

    fn paint(&self, p: &Painter, t: &Theme, v: &View, region: Rect, canvas: Rect) {
        let full = Rect::from_min_size(Pos2::ZERO, vec2(self.base.w as f32, self.base.h as f32));
        let shown = v.rect(region);
        let corner = CornerRadius::same(8);
        p.add(t.shadow().as_shape(shown, corner));
        let uv = Rect::from_min_max(
            (region.min.to_vec2() / full.size()).to_pos2(),
            (region.max.to_vec2() / full.size()).to_pos2(),
        );
        p.add(RectShape::filled(shown, corner, Color32::WHITE).with_texture(self.texture.id(), uv));
        let pic = p.with_clip_rect(shown.intersect(canvas));
        for (i, m) in self.marks.iter().enumerate() {
            paint::mark(&pic, *v, m, self.editing == Some(i));
        }
        if let Some(m) = &self.drawing {
            paint::mark(&pic, *v, m, false);
            if let Shape::Pixelate(r) = m.shape {
                pic.rect_filled(v.rect(r), CornerRadius::ZERO, Color32::from_black_alpha(60));
                paint::dashed(&pic, v.rect(r), Color32::WHITE);
            }
        }
        if let Some(m) = self.selected.and_then(|i| self.marks.get(i)) {
            paint::selection(p, *v, m, t.iris);
        }
        if self.tool == Tool::Crop {
            let keep = v.rect(self.crop_draft.unwrap_or(full).intersect(full));
            let dim = Color32::from_black_alpha(150);
            for r in [
                Rect::from_min_max(shown.min, pos2(shown.right(), keep.top())),
                Rect::from_min_max(pos2(shown.left(), keep.bottom()), shown.max),
                Rect::from_min_max(
                    pos2(shown.left(), keep.top()),
                    pos2(keep.left(), keep.bottom()),
                ),
                Rect::from_min_max(
                    pos2(keep.right(), keep.top()),
                    pos2(shown.right(), keep.bottom()),
                ),
            ] {
                if r.is_positive() {
                    pic.rect_filled(r, CornerRadius::ZERO, dim);
                }
            }
            p.rect_stroke(
                keep,
                CornerRadius::ZERO,
                Stroke::new(1.5, Color32::WHITE),
                StrokeKind::Inside,
            );
            // Rule of thirds, like a camera finder.
            for k in [1.0 / 3.0, 2.0 / 3.0] {
                let x = keep.left() + keep.width() * k;
                let y = keep.top() + keep.height() * k;
                p.vline(
                    x,
                    keep.y_range(),
                    Stroke::new(1.0, Color32::from_white_alpha(70)),
                );
                p.hline(
                    keep.x_range(),
                    y,
                    Stroke::new(1.0, Color32::from_white_alpha(70)),
                );
            }
        }
    }

    /// The mark that a color or size change applies to: the one being typed, else the selected one.
    fn target(&self) -> Option<usize> {
        self.editing.or(self.selected)
    }

    fn set_color(&mut self, c: Color32) {
        self.color = c;
        if let Some(m) = self.target().and_then(|i| self.marks.get_mut(i)) {
            m.color = c;
            if self.editing.is_none() {
                self.commit();
            }
        }
    }

    /// True when the color slot picks lighter or darker: for the highlight tool or a selected highlight.
    fn shading(&self) -> bool {
        match self.target().and_then(|i| self.marks.get(i)) {
            Some(m) => matches!(m.shape, Shape::Highlight { .. }),
            None => self.tool == Tool::Highlight,
        }
    }

    fn set_dark(&mut self, d: bool) {
        self.dark = d;
        if let Some(Mark {
            shape: Shape::Highlight { dark, .. },
            ..
        }) = self.target().and_then(|i| self.marks.get_mut(i))
        {
            *dark = d;
            self.commit();
        }
    }

    fn set_size(&mut self, s: Size) {
        self.size = s;
        if let Some(m) = self.target().and_then(|i| self.marks.get_mut(i)) {
            m.size = s;
            if self.editing.is_none() {
                self.commit();
            }
        }
    }

    /// The floating tool bar in the middle, and Copy and Save on the right.
    fn bar(&mut self, ui: &mut Ui, t: &Theme, bar: Rect, painter: &Painter) {
        let cur = self.target().and_then(|i| self.marks.get(i));
        let (cur_color, cur_size) = cur
            .map(|m| (m.color, m.size))
            .unwrap_or((self.color, self.size));
        let shade = self.shading().then(|| match cur.map(|m| &m.shape) {
            Some(Shape::Highlight { dark, .. }) => *dark,
            _ => self.dark,
        });
        let (tools, actions) = if bar.width() < ONE_ROW {
            bar.split_top_bottom_at_fraction(0.5)
        } else {
            (bar, bar)
        };
        let two_rows = tools != actions;
        // In the middle, or further left when Copy and Save need the room.
        let keep = if two_rows { 0.0 } else { ACTIONS_W };
        let x = tools
            .center()
            .x
            .min(tools.right() - keep - self.pill_w / 2.0);
        let place = Rect::from_center_size(pos2(x, tools.center().y), vec2(self.pill_w, 46.0));
        let mut swatch_btn = Rect::NOTHING;
        let mut colors = |e: &mut Editor, ui: &mut Ui| {
            let r = match shade {
                Some(dark) => parts::shade_button(ui, t, dark, cur_size, e.palette),
                None => parts::color_button(ui, t, cur_color, cur_size, e.palette),
            };
            swatch_btn = r.rect;
            if r.clicked() {
                e.palette = !e.palette;
            }
            parts::divider(ui, t);
            let undo = parts::tool(ui, t, Icon::Undo, false, "Undo (Ctrl+Z)");
            if undo.clicked() && e.at > 0 {
                e.restore(e.at - 1);
            }
            let redo = parts::tool(ui, t, Icon::Redo, false, "Redo (Ctrl+Shift+Z)");
            if redo.clicked() && e.at + 1 < e.history.len() {
                e.restore(e.at + 1);
            }
        };
        let used = pill(ui, t, place, |ui| {
            for (tool, ic, tip, _) in TOOLS {
                if parts::tool(ui, t, ic, self.tool == tool, tip).clicked() {
                    self.set_tool(tool);
                }
            }
            if !two_rows {
                parts::divider(ui, t);
                colors(self, ui);
            }
        });
        self.pill_w = used.width();
        if two_rows {
            let left = Rect::from_min_size(
                pos2(used.left(), actions.center().y - 23.0),
                vec2(140.0, 46.0),
            );
            pill(ui, t, left, |ui| colors(self, ui));
        }

        let right = Rect::from_min_max(
            pos2(actions.right() - ACTIONS_W, actions.top()),
            pos2(actions.right() - 16.0, actions.bottom()),
        );
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(right)
                .layout(Layout::right_to_left(Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                let crop = self.tool == Tool::Crop;
                if parts::action(
                    ui,
                    t,
                    Icon::Check,
                    if crop { "Apply" } else { "Save" },
                    "",
                    true,
                )
                .on_hover_text(if crop {
                    "Apply the crop (Enter)"
                } else {
                    "Save and copy (Enter)"
                })
                .clicked()
                {
                    if crop {
                        self.apply_crop();
                    } else {
                        self.save(ui.ctx(), painter);
                    }
                }
                if parts::action(ui, t, Icon::Copy, "Copy", "", false)
                    .on_hover_text("Copy to the clipboard (Ctrl+C)")
                    .clicked()
                {
                    self.copy(painter);
                }
            },
        );

        if self.palette {
            self.palette_popover(ui.ctx(), t, swatch_btn, cur_color, cur_size, shade);
        }
    }

    fn palette_popover(
        &mut self,
        ctx: &egui::Context,
        t: &Theme,
        below: Rect,
        cur_color: Color32,
        cur_size: Size,
        shade: Option<bool>,
    ) {
        let at = pos2(below.center().x, below.bottom() + 12.0);
        let area = egui::Area::new(egui::Id::unique("palette"))
            .order(egui::Order::Foreground)
            .pivot(Align2::CENTER_TOP)
            .fixed_pos(at)
            .constrain_to(ctx.content_rect().shrink(12.0))
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(t.surface)
                    .stroke(Stroke::new(1.0, t.hl_med))
                    .corner_radius(CornerRadius::same(12))
                    .shadow(t.shadow())
                    .inner_margin(8)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
                        ui.horizontal(|ui| {
                            if let Some(dark) = shade {
                                for (d, tip) in [(false, "Lighter (1)"), (true, "Darker (2)")] {
                                    if parts::shade_swatch(ui, t, d, dark == d)
                                        .on_hover_text(tip)
                                        .clicked()
                                    {
                                        self.set_dark(d);
                                    }
                                }
                            } else {
                                for (i, c) in COLORS.into_iter().enumerate() {
                                    let tip = format!("Color {} ({})", i + 1, i + 1);
                                    if parts::swatch(ui, t, c, cur_color == c)
                                        .on_hover_text(tip)
                                        .clicked()
                                    {
                                        self.set_color(c);
                                    }
                                }
                            }
                            parts::divider(ui, t);
                            let tips = if shade.is_some() {
                                ["Soft", "Medium", "Strong"]
                            } else {
                                ["Thin", "Medium", "Thick"]
                            };
                            for (s, r, tip) in [
                                (Size::S, 2.0, tips[0]),
                                (Size::M, 3.5, tips[1]),
                                (Size::L, 5.5, tips[2]),
                            ] {
                                if parts::width_button(ui, t, r, cur_size == s, tip).clicked() {
                                    self.set_size(s);
                                }
                            }
                        });
                    });
            });
        // A click anywhere else closes it, like a menu.
        let clicked_out = ctx.input(|i| i.pointer.any_pressed())
            && ctx
                .pointer_interact_pos()
                .is_some_and(|p| !area.response.rect.contains(p) && !below.contains(p));
        if clicked_out || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.palette = false;
        }
    }

    /// A small chip over the bottom of the canvas: a toast, or what to do now.
    fn hint(&self, ui: &Ui, t: &Theme, canvas: Rect) {
        let toast = self
            .toast
            .as_ref()
            .filter(|(_, at)| at.elapsed() < Duration::from_secs(3))
            .map(|(s, _)| s.as_str());
        let text = match (toast, self.editing, self.tool) {
            (Some(s), ..) => s,
            (_, Some(_), _) => "Enter finishes the text. Shift+Enter adds a line.",
            (_, _, Tool::Crop) => "Drag the area to keep. Enter applies, Esc cancels.",
            _ => return,
        };
        let p = ui.painter();
        let line = layout::cut(p, text, W::Medium, 12.5, t.text, canvas.width() - 48.0);
        let size = line.size() + vec2(24.0, 14.0);
        let chip = Rect::from_center_size(pos2(canvas.center().x, canvas.bottom() - 28.0), size);
        p.add(t.shadow_sm().as_shape(chip, CornerRadius::same(10)));
        p.rect_filled(chip, CornerRadius::same(10), t.surface);
        p.rect_stroke(
            chip,
            CornerRadius::same(10),
            Stroke::new(1.0, t.hl_med),
            StrokeKind::Inside,
        );
        p.galley(chip.min + vec2(12.0, 7.0), line, t.text);
    }
}

/// A floating group of tools. Returns the place it took.
fn pill(ui: &mut Ui, t: &Theme, place: Rect, add: impl FnOnce(&mut Ui)) -> Rect {
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(place)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            egui::Frame::NONE
                .fill(t.surface)
                .stroke(Stroke::new(1.0, t.hl_med))
                .corner_radius(CornerRadius::same(12))
                .shadow(t.shadow_sm())
                .inner_margin(6)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
                    add(ui);
                })
                .response
                .rect
        },
    )
    .inner
}

impl eframe::App for Editor {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let t = self.look.apply(&ctx);
        crate::theme::window::title_bar(ui, &t, "Viewfinder");
        let painter = ui.painter().clone();
        if ctx.input(|i| i.viewport().close_requested()) && !self.saved && self.dirty() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.try_discard(&ctx);
        }
        // The Enter that ends text entry must not also save.
        let typing = self.editing.is_some();
        self.text_input(&ctx);
        if !typing {
            self.keys(&ctx, &painter);
        }
        self.refresh_texture(&ctx);

        let all = ui.available_rect_before_wrap();
        ui.painter().rect_filled(all, CornerRadius::ZERO, t.base);
        let bar_h = if all.width() < ONE_ROW { BAR2_H } else { BAR_H };
        let bar = Rect::from_min_max(all.min, pos2(all.right(), all.top() + bar_h));
        let canvas = Rect::from_min_max(pos2(all.left(), bar.bottom()), all.max);
        self.canvas(ui, &t, canvas);
        self.bar(ui, &t, bar, &painter);
        self.hint(ui, &t, canvas);
        if self
            .toast
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() < Duration::from_secs(3))
        {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        if let Some(shot) = &mut self.shot {
            shot.tick(&ctx, true);
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.look.clear()
    }
}
