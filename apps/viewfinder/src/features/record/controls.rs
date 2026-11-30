//! The Wayland side of the recording controls: a layer surface for the pill, and one for the frame around the area.
//! Both run on their own thread until the handle drops.

use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use resvg::tiny_skia::Pixmap;
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState, Region};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay_client_toolkit::reexports::calloop::{
    EventLoop, LoopHandle, RegistrationToken, channel,
};
use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::seat::pointer::{
    BTN_LEFT, CursorIcon, PointerEvent, PointerEventKind, PointerHandler, ThemeSpec, ThemedPointer,
};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
    LayerSurfaceConfigure,
};
use smithay_client_toolkit::shm::slot::SlotPool;
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{
    delegate_compositor, delegate_layer, delegate_output, delegate_pointer, delegate_registry,
    delegate_seat, delegate_shm, registry_handlers,
};
use wayland_client::globals::registry_queue_init;
use wayland_client::protocol::{wl_output, wl_pointer, wl_seat, wl_shm, wl_surface};
use wayland_client::{Connection, QueueHandle};

use super::pill::{self, Hit, Pill, SHADOW, State};
use super::place::{self, Area, DOCK, Place};
use crate::theme::Theme;

/// How long a pill inside the recorded area stays after the pointer leaves it.
const LINGER: Duration = Duration::from_millis(1200);
/// Height of the strip at the screen edge that brings a hidden pill back.
const STRIP: i32 = 4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Stop,
    Trim,
    Discard,
}

enum Msg {
    Recording,
    Saving,
    Close,
}

/// The open controls. They close when this drops.
pub struct Controls {
    tx: channel::Sender<Msg>,
    thread: Option<JoinHandle<()>>,
    /// The pill covers the recorded area, so the recording should wait until the user saw how to stop it.
    pub inside: bool,
}

impl Controls {
    /// Fails on desktops without wlr-layer-shell. `act` runs on the controls thread.
    pub fn open(
        area: Area,
        theme: Theme,
        key: Option<String>,
        only_output: Option<String>,
        act: impl Fn(Action) + Send + 'static,
    ) -> Result<Controls, String> {
        let (tx, rx) = channel::channel();
        let (ready_tx, ready_rx) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            let pill = Pill::new(theme, key);
            if let Err(e) = run(area, pill, only_output, Box::new(act), rx, &ready_tx) {
                let _ = ready_tx.send(Err(e));
            }
        });
        let inside = ready_rx
            .recv()
            .map_err(|_| "the controls thread ended".to_string())??;
        Ok(Controls {
            tx,
            thread: Some(thread),
            inside,
        })
    }

    pub fn recording(&self) {
        let _ = self.tx.send(Msg::Recording);
    }

    pub fn saving(&self) {
        let _ = self.tx.send(Msg::Saving);
    }
}

impl Drop for Controls {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Close);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Surface {
    layer: LayerSurface,
    w: u32,
    h: u32,
    scale: u32,
    configured: bool,
}

struct App {
    conn: Connection,
    qh: QueueHandle<App>,
    registry: RegistryState,
    outputs: OutputState,
    compositor: CompositorState,
    shm: Shm,
    seats: SeatState,
    pool: SlotPool,
    loop_handle: LoopHandle<'static, App>,
    pill: Pill,
    place: Place,
    /// The recorded area, relative to its screen.
    local: Area,
    bar: Option<Surface>,
    frame: Option<Surface>,
    state: State,
    began: Option<Instant>,
    /// When the pointer was last on a pill that can hide.
    seen: Instant,
    hover: Option<Hit>,
    pointer: Option<ThemedPointer>,
    pointer_at: Option<(f64, f64)>,
    timer: Option<RegistrationToken>,
    act: Box<dyn Fn(Action) + Send>,
    quit: bool,
}

fn run(
    area: Area,
    pill: Pill,
    only_output: Option<String>,
    act: Box<dyn Fn(Action) + Send>,
    rx: channel::Channel<Msg>,
    ready: &mpsc::Sender<Result<bool, String>>,
) -> Result<(), String> {
    let err = |e: &dyn std::fmt::Display| e.to_string();
    let conn = Connection::connect_to_env().map_err(|e| format!("no Wayland display: {e}"))?;
    let (globals, mut queue) = registry_queue_init(&conn).map_err(|e| err(&e))?;
    let qh: QueueHandle<App> = queue.handle();
    let mut event_loop: EventLoop<App> = EventLoop::try_new().map_err(|e| err(&e))?;
    let compositor = CompositorState::bind(&globals, &qh).map_err(|e| err(&e))?;
    let layer_shell = LayerShell::bind(&globals, &qh).map_err(|_| "no wlr-layer-shell here")?;
    let shm = Shm::bind(&globals, &qh).map_err(|e| err(&e))?;
    let pool = SlotPool::new(1 << 18, &shm).map_err(|e| err(&e))?;

    let mut app = App {
        conn: conn.clone(),
        qh: qh.clone(),
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        compositor,
        shm,
        seats: SeatState::new(&globals, &qh),
        pool,
        loop_handle: event_loop.handle(),
        pill,
        place: Place {
            screen: 0,
            x: 0,
            y: 0,
            inside: false,
        },
        local: area,
        bar: None,
        frame: None,
        state: State::Recording { seconds: 0 },
        began: None,
        seen: Instant::now(),
        hover: None,
        pointer: None,
        pointer_at: None,
        timer: None,
        act,
        quit: false,
    };
    // The first answer names the outputs, the second one has their place in the layout.
    for _ in 0..2 {
        queue.roundtrip(&mut app).map_err(|e| err(&e))?;
    }
    app.open(&layer_shell, area, only_output)?;
    let _ = ready.send(Ok(app.place.inside));

    WaylandSource::new(conn, queue)
        .insert(event_loop.handle())
        .map_err(|e| err(&e))?;
    event_loop
        .handle()
        .insert_source(rx, |event, _, app| match event {
            channel::Event::Msg(Msg::Recording) => app.start(),
            channel::Event::Msg(Msg::Saving) => app.set(State::Saving),
            channel::Event::Msg(Msg::Close) | channel::Event::Closed => app.quit = true,
        })
        .map_err(|e| err(&e))?;
    while !app.quit {
        event_loop.dispatch(None, &mut app).map_err(|e| err(&e))?;
    }
    app.bar = None;
    app.frame = None;
    let _ = app.conn.roundtrip();
    Ok(())
}

impl App {
    fn open(
        &mut self,
        shell: &LayerShell,
        area: Area,
        only_output: Option<String>,
    ) -> Result<(), String> {
        let mut screens = Vec::new();
        for o in self.outputs.outputs() {
            let Some(i) = self.outputs.info(&o) else {
                continue;
            };
            if only_output.is_some() && i.name != only_output {
                continue;
            }
            if let (Some((x, y)), Some((w, h))) = (i.logical_position, i.logical_size) {
                let scale = i.scale_factor.max(1) as u32;
                screens.push((o, Area { x, y, w, h }, scale));
            }
        }
        let rects: Vec<Area> = screens.iter().map(|s| s.1).collect();
        let home = place::screen_of(&area, &rects).ok_or("the area is on no screen")?;
        let (w, h) = (self.pill.width(), pill::H);
        self.place = place::place(&area, &rects, (w, h)).ok_or("the area is on no screen")?;
        if self.place.inside {
            self.state = State::Intro;
        }

        let (output, rect, scale) = &screens[home];
        self.local = Area {
            x: area.x - rect.x,
            y: area.y - rect.y,
            ..area
        };
        if self.local.w < rect.w || self.local.h < rect.h {
            let layer = self.surface(shell, output);
            layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
            layer.set_size(0, 0);
            if let Ok(none) = Region::new(&self.compositor) {
                layer.wl_surface().set_input_region(Some(none.wl_region()));
            }
            layer.commit();
            self.frame = Some(Surface {
                layer,
                w: rect.w as u32,
                h: rect.h as u32,
                scale: *scale,
                configured: false,
            });
        }

        let (output, _, scale) = &screens[self.place.screen];
        let layer = self.surface(shell, output);
        // A pill that hides reaches down to the screen edge, for the strip that brings it back.
        let below = if self.place.inside { DOCK } else { SHADOW };
        let (w, h) = ((w + 2 * SHADOW) as u32, (h + SHADOW + below) as u32);
        layer.set_anchor(Anchor::TOP | Anchor::LEFT);
        layer.set_size(w, h);
        layer.set_margin(self.place.y - SHADOW, 0, 0, self.place.x - SHADOW);
        layer.commit();
        self.bar = Some(Surface {
            layer,
            w,
            h,
            scale: *scale,
            configured: false,
        });
        Ok(())
    }

    fn surface(&self, shell: &LayerShell, output: &wl_output::WlOutput) -> LayerSurface {
        let s = self.compositor.create_surface(&self.qh);
        let layer = shell.create_layer_surface(
            &self.qh,
            s,
            Layer::Overlay,
            Some("viewfinder-recording"),
            Some(output),
        );
        // Over the bars of the desktop, which reserve their space.
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer
    }

    fn start(&mut self) {
        self.began = Some(Instant::now());
        if let Some(past) = Instant::now().checked_sub(LINGER) {
            self.seen = past;
        }
        self.state = State::Recording { seconds: 0 };
        self.tick();
    }

    fn set(&mut self, state: State) {
        self.state = state;
        self.aim();
        self.draw_bar();
    }

    /// Shows the new second, then waits for the next one.
    fn tick(&mut self) {
        let Some(began) = self.began else { return };
        if let Some(t) = self.timer.take() {
            self.loop_handle.remove(t);
        }
        let run = began.elapsed();
        if matches!(self.state, State::Recording { .. }) {
            self.state = State::Recording {
                seconds: run.as_secs(),
            };
        }
        self.draw_bar();
        let mut wait = Duration::from_secs(1) - Duration::from_nanos(run.subsec_nanos() as u64);
        if self.place.inside && self.shown() {
            wait = wait.min(Duration::from_millis(200));
        }
        self.timer = self
            .loop_handle
            .insert_source(Timer::from_duration(wait), |_, _, app| {
                app.timer = None;
                app.tick();
                TimeoutAction::Drop
            })
            .ok();
    }

    fn shown(&self) -> bool {
        !self.place.inside
            || !matches!(self.state, State::Recording { .. })
            || self.pointer_at.is_some()
            || self.seen.elapsed() < LINGER
    }

    fn draw_bar(&mut self) {
        let Some(s) = &self.bar else { return };
        if !s.configured {
            return;
        }
        let shown = self.shown();
        let pix = if shown {
            self.pill.draw(
                self.state,
                self.hover,
                (SHADOW, SHADOW),
                (s.w, s.h),
                s.scale,
            )
        } else {
            Pixmap::new(s.w * s.scale, s.h * s.scale)
        };
        let Some(pix) = pix else { return };
        if let Ok(region) = Region::new(&self.compositor) {
            // Clicks on the shadow go to the window below.
            if shown {
                region.add(SHADOW, SHADOW, self.pill.width(), pill::H);
            }
            if self.place.inside {
                let h = s.h as i32;
                // While the pill shows, the way from the edge up to it counts as well.
                let strip = if shown { DOCK } else { STRIP };
                region.add(SHADOW, h - strip, self.pill.width(), strip);
            }
            s.layer
                .wl_surface()
                .set_input_region(Some(region.wl_region()));
        }
        attach(&mut self.pool, s, &pix);
    }

    fn draw_frame(&mut self) {
        let Some(s) = &self.frame else { return };
        if !s.configured {
            return;
        }
        if let Some(pix) = pill::draw_frame(&self.pill.theme, &self.local, (s.w, s.h), s.scale) {
            attach(&mut self.pool, s, &pix);
        }
    }

    /// Finds the button under the pointer. Returns whether that changed.
    fn aim(&mut self) -> bool {
        let hit = self.pointer_at.and_then(|(x, y)| {
            let s = SHADOW as f64;
            self.pill.hit(self.state, x - s, y - s)
        });
        let changed = hit != self.hover;
        self.hover = hit;
        if let Some(p) = &self.pointer {
            let icon = match hit {
                Some(_) => CursorIcon::Pointer,
                None => CursorIcon::Default,
            };
            let _ = p.set_cursor(&self.conn, icon);
        }
        changed
    }

    fn press(&mut self) {
        // A hidden pill first shows itself. It must not take the click that found it.
        match self.hover {
            Some(Hit::Stop) => self.finish(Action::Stop),
            Some(Hit::Trim) => self.finish(Action::Trim),
            Some(Hit::ReallyDiscard) => self.finish(Action::Discard),
            Some(Hit::Discard) => self.set(State::Confirm),
            Some(Hit::Keep) => {
                let run = self.began.map(|b| b.elapsed().as_secs()).unwrap_or(0);
                self.set(State::Recording { seconds: run });
            }
            None => {}
        }
    }

    fn finish(&mut self, action: Action) {
        (self.act)(action);
        self.set(State::Saving);
    }
}

fn attach(pool: &mut SlotPool, s: &Surface, pix: &Pixmap) {
    let (w, h) = (pix.width() as i32, pix.height() as i32);
    let Ok((buffer, canvas)) = pool.create_buffer(w, h, w * 4, wl_shm::Format::Argb8888) else {
        eprintln!("viewfinder: cannot allocate a {w}x{h} buffer");
        return;
    };
    for (s, d) in pix
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .zip(canvas.as_chunks_mut::<4>().0)
    {
        *d = [s[2], s[1], s[0], s[3]];
    }
    let surface = s.layer.wl_surface();
    surface.set_buffer_scale(s.scale as i32);
    if buffer.attach_to(surface).is_err() {
        return;
    }
    surface.damage_buffer(0, 0, w, h);
    surface.commit();
}

impl LayerShellHandler for App {
    /// The output went away. The stop key and a second run still stop the recording.
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        if self.bar.as_ref().is_some_and(|s| &s.layer == layer) {
            self.bar = None;
            self.pointer_at = None;
        }
        if self.frame.as_ref().is_some_and(|s| &s.layer == layer) {
            self.frame = None;
        }
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        _: LayerSurfaceConfigure,
        _: u32,
    ) {
        if let Some(s) = self.bar.as_mut().filter(|s| &s.layer == layer) {
            s.configured = true;
            self.draw_bar();
        } else if let Some(s) = self.frame.as_mut().filter(|s| &s.layer == layer) {
            s.configured = true;
            self.draw_frame();
        }
    }
}

impl CompositorHandler for App {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        factor: i32,
    ) {
        let factor = factor.max(1) as u32;
        let mine = |s: &&mut Surface| s.layer.wl_surface() == surface && s.scale != factor;
        if let Some(s) = self.bar.as_mut().filter(mine) {
            s.scale = factor;
            self.draw_bar();
        } else if let Some(s) = self.frame.as_mut().filter(mine) {
            s.scale = factor;
            self.draw_frame();
        }
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}

    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer && self.pointer.is_none() {
            let surface = self.compositor.create_surface(qh);
            let shm = self.shm.wl_shm();
            self.pointer = self
                .seats
                .get_pointer_with_theme(qh, &seat, shm, surface, ThemeSpec::default())
                .ok();
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer
            && let Some(p) = self.pointer.take()
        {
            p.pointer().release();
            self.pointer_at = None;
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl PointerHandler for App {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        for e in events {
            if self
                .bar
                .as_ref()
                .is_none_or(|s| s.layer.wl_surface() != &e.surface)
            {
                continue;
            }
            let was_shown = self.shown();
            match e.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    self.pointer_at = Some(e.position);
                }
                PointerEventKind::Leave { .. } => {
                    self.pointer_at = None;
                    self.seen = Instant::now();
                }
                PointerEventKind::Press {
                    button: BTN_LEFT, ..
                } => {
                    self.press();
                    continue;
                }
                _ => continue,
            }
            if self.aim() || was_shown != self.shown() {
                // Also sets the timer that hides the pill again.
                if self.began.is_some() {
                    self.tick();
                } else {
                    self.draw_bar();
                }
            }
        }
    }
}

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

delegate_compositor!(App);
delegate_output!(App);
delegate_shm!(App);
delegate_seat!(App);
delegate_pointer!(App);
delegate_layer!(App);
delegate_registry!(App);
