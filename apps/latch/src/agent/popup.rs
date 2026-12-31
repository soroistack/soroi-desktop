use std::collections::VecDeque;
use std::time::{Duration, Instant};

use latch::auth::Outcome;
use latch::field::{Action, Field, Key};
use latch::keys;
use latch::render::paint::over_argb;
use latch::settings::Settings;
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::calloop::channel::{self, Sender};
use smithay_client_toolkit::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay_client_toolkit::reexports::calloop::{EventLoop, LoopHandle};
use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::seat::keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers};
use smithay_client_toolkit::seat::pointer::{
    BTN_LEFT, CursorIcon, PointerEvent, PointerEventKind, PointerHandler, ThemeSpec, ThemedPointer,
};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure,
};
use smithay_client_toolkit::shm::slot::SlotPool;
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{
    delegate_compositor, delegate_keyboard, delegate_layer, delegate_output, delegate_pointer, delegate_registry,
    delegate_seat, delegate_shm, registry_handlers,
};
use wayland_client::globals::registry_queue_init;
use wayland_client::protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface};
use wayland_client::{Connection, QueueHandle};

use crate::bus::{Bus, Request, Wake};
use crate::card::{self, Button, Card, Shown};
use crate::helper::{Event, Session};

const FRAME: Duration = Duration::from_millis(33);
const HOVER: Duration = Duration::from_millis(150);
const DIM: [u8; 4] = [0, 0, 0, 115];

struct Popup {
    request: Request,
    layer: LayerSurface,
    size: (u32, u32),
    scale: i32,
    card: Card,
    field: Field,
    hint: String,
    note: Option<String>,
    hover: Option<Button>,
    glow: [f32; 2],
    session: Option<Session>,
    submitted: bool,
    drawn: Option<Shown>,
}

struct Agent {
    conn: Connection,
    qh: QueueHandle<Agent>,
    registry: RegistryState,
    outputs: OutputState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    shm: Shm,
    seats: SeatState,
    pool: SlotPool,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    pointer: Option<ThemedPointer>,
    modifiers: Modifiers,
    loop_handle: LoopHandle<'static, Agent>,
    tx: Sender<Wake>,
    bus: Bus,
    waiting: VecDeque<Request>,
    popup: Option<Popup>,
    attempt: u64,
    ticking: bool,
}

pub fn run() -> Result<(), String> {
    let conn = Connection::connect_to_env().map_err(|e| format!("no Wayland display: {e}"))?;
    let (globals, queue) = registry_queue_init(&conn).map_err(|e| e.to_string())?;
    let qh: QueueHandle<Agent> = queue.handle();
    let mut event_loop: EventLoop<Agent> = EventLoop::try_new().map_err(|e| e.to_string())?;
    let compositor = CompositorState::bind(&globals, &qh).map_err(|e| e.to_string())?;
    let layer_shell = LayerShell::bind(&globals, &qh)
        .map_err(|_| "this desktop has no wlr-layer-shell, so it needs its own password window")?;
    let shm = Shm::bind(&globals, &qh).map_err(|e| e.to_string())?;
    let pool = SlotPool::new(1 << 20, &shm).map_err(|e| e.to_string())?;
    let (tx, rx) = channel::channel::<Wake>();
    let bus = Bus::serve(tx.clone())?;

    let mut agent = Agent {
        conn: conn.clone(),
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        compositor,
        layer_shell,
        shm,
        seats: SeatState::new(&globals, &qh),
        pool,
        qh,
        keyboard: None,
        pointer: None,
        modifiers: Modifiers::default(),
        loop_handle: event_loop.handle(),
        tx,
        bus,
        waiting: VecDeque::new(),
        popup: None,
        attempt: 0,
        ticking: false,
    };
    WaylandSource::new(conn, queue).insert(event_loop.handle()).map_err(|e| e.to_string())?;
    event_loop
        .handle()
        .insert_source(rx, |event, _, agent| {
            if let channel::Event::Msg(wake) = event {
                agent.wake(wake);
            }
        })
        .map_err(|e| e.to_string())?;
    loop {
        event_loop.dispatch(None, &mut agent).map_err(|e| e.to_string())?;
    }
}

impl Agent {
    fn wake(&mut self, wake: Wake) {
        match wake {
            Wake::Begin(request) => {
                self.waiting.push_back(request);
                self.open_next();
            }
            Wake::Cancel(cookie) => {
                self.waiting.retain(|r| r.cookie != cookie);
                if self.popup.as_ref().is_some_and(|p| p.request.cookie == cookie) {
                    self.close(false);
                }
            }
            Wake::PolkitGone => {
                self.waiting.clear();
                self.hide();
            }
            Wake::Helper(attempt, event) if attempt == self.attempt => self.helper(event),
            Wake::Helper(..) => {}
        }
    }

    fn open_next(&mut self) {
        if self.popup.is_some() {
            return;
        }
        let Some(request) = self.waiting.pop_front() else { return };
        let card = Card::new(&request.ask, &Settings::load().palette(), 1.0);
        let mut field = Field::new(Instant::now());
        field.caps = self.modifiers.caps_lock;
        self.popup = Some(Popup {
            hint: card::hint(&request.ask),
            layer: self.surface(),
            request,
            size: (0, 0),
            scale: 1,
            card,
            field,
            note: None,
            hover: None,
            glow: [0.0; 2],
            session: None,
            submitted: false,
            drawn: None,
        });
        self.start_check();
        if self.ticking {
            return;
        }
        let timer = self.loop_handle.insert_source(Timer::from_duration(FRAME), |_, _, agent| {
            let Some(p) = &mut agent.popup else {
                agent.ticking = false;
                return TimeoutAction::Drop;
            };
            p.field.update(Instant::now());
            let step = FRAME.as_secs_f32() / HOVER.as_secs_f32();
            for (glow, button) in p.glow.iter_mut().zip([Button::Cancel, Button::Confirm]) {
                *glow = (*glow + if p.hover == Some(button) { step } else { -step }).clamp(0.0, 1.0);
            }
            agent.draw();
            TimeoutAction::ToDuration(FRAME)
        });
        self.ticking = timer.is_ok();
    }

    fn surface(&self) -> LayerSurface {
        let surface = self.compositor.create_surface(&self.qh);
        let layer =
            self.layer_shell.create_layer_surface(&self.qh, surface, Layer::Overlay, Some("latch-agent"), None);
        layer.set_anchor(Anchor::all());
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        layer.commit();
        layer
    }

    fn hide(&mut self) -> Option<Request> {
        let popup = self.popup.take()?;
        if let Ok(pool) = SlotPool::new(1 << 20, &self.shm) {
            self.pool = pool;
        }
        Some(popup.request)
    }

    fn close(&mut self, passed: bool) {
        let Some(request) = self.hide() else { return };
        if passed {
            self.bus.passed(&request);
        } else {
            self.bus.cancelled(&request);
        }
        self.loop_handle.insert_idle(|agent| agent.open_next());
    }

    fn start_check(&mut self) {
        let Some(p) = &mut self.popup else { return };
        self.attempt += 1;
        let (attempt, tx) = (self.attempt, self.tx.clone());
        p.submitted = false;
        p.session = Session::start(&p.request.ask.user, &p.request.cookie, move |event| {
            let _ = tx.send(Wake::Helper(attempt, event));
        })
        .inspect_err(|e| eprintln!("latch-agent: cannot start polkit's password helper: {e}"))
        .ok();
    }

    fn helper(&mut self, event: Event) {
        let Some(p) = &mut self.popup else { return };
        match event {
            Event::Prompt(text) => {
                p.field.ask_again();
                p.hint = match text.trim_end_matches([':', ' ']) {
                    "" | "Password" => card::hint(&p.request.ask),
                    other => other.to_string(),
                };
            }
            Event::Info(text) => p.note = Some(text),
            Event::Passed => return self.close(true),
            Event::Failed(message) => {
                let retry = p.submitted;
                p.session = None;
                p.note = None;
                let message = message.or_else(|| (!retry).then(|| "The password check stopped. Try again.".into()));
                p.field.finish(Outcome { ok: false, message }, Instant::now());
                if retry {
                    self.start_check();
                }
            }
        }
        self.draw();
    }

    fn on_key(&mut self, event: KeyEvent) {
        if event.keysym == Keysym::Escape {
            return self.close(false);
        }
        self.press(keys::map(event.keysym, event.utf8.as_deref(), &self.modifiers));
    }

    fn press(&mut self, key: Key) {
        let Some(p) = &mut self.popup else { return };
        if let Action::Check(password) = p.field.key(key, Instant::now()) {
            if p.session.is_none() {
                self.start_check();
            }
            let Some(p) = &mut self.popup else { return };
            p.submitted = true;
            match &p.session {
                Some(s) => s.answer(password),
                None => {
                    let message = Some("Cannot reach polkit's password helper".into());
                    p.field.finish(Outcome { ok: false, message }, Instant::now());
                }
            }
        }
        self.draw();
    }

    fn draw(&mut self) {
        let Some(p) = &mut self.popup else { return };
        if p.size.0 == 0 {
            return;
        }
        let shown = Shown {
            field: p.field.view(Instant::now()),
            hint: p.hint.clone(),
            note: p.note.clone(),
            hover: p.glow,
        };
        if p.drawn.as_ref() == Some(&shown) {
            return;
        }
        let (w, h) = (p.size.0 as i32 * p.scale, p.size.1 as i32 * p.scale);
        let Ok((buffer, canvas)) = self.pool.create_buffer(w, h, w * 4, wl_shm::Format::Argb8888) else {
            eprintln!("latch-agent: cannot allocate a {w}x{h} buffer");
            return;
        };
        for pixel in canvas.as_chunks_mut::<4>().0 {
            *pixel = DIM;
        }
        let card = p.card.draw(&shown);
        let (x, y) = p.card.origin(p.size);
        let (x, y) = (x * p.scale, y * p.scale);
        over_argb(canvas, w as usize, h as usize, &card, x, y);
        let surface = p.layer.wl_surface();
        surface.set_buffer_scale(p.scale);
        if buffer.attach_to(surface).is_err() {
            return;
        }
        if p.drawn.is_none() {
            surface.damage_buffer(0, 0, w, h);
        } else {
            surface.damage_buffer(x, y, card.width() as i32, card.height() as i32);
        }
        surface.commit();
        p.drawn = Some(shown);
    }

    fn rescale(&mut self, scale: i32) {
        let Some(p) = &mut self.popup else { return };
        if scale < 1 || p.scale == scale {
            return;
        }
        p.scale = scale;
        p.card = Card::new(&p.request.ask, &Settings::load().palette(), scale as f32);
        p.drawn = None;
        self.draw();
    }

    fn point(&mut self, at: Option<(f64, f64)>) {
        let Some(p) = &mut self.popup else { return };
        let (x, y) = p.card.origin(p.size);
        p.hover = at.and_then(|at| p.card.hit(at.0 as f32 - x as f32, at.1 as f32 - y as f32));
        if let Some(pointer) = &self.pointer {
            let icon = if p.hover.is_some() { CursorIcon::Pointer } else { CursorIcon::Default };
            let _ = pointer.set_cursor(&self.conn, icon);
        }
    }
}

impl LayerShellHandler for Agent {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        let layer = self.surface();
        if let Some(p) = &mut self.popup {
            p.layer = layer;
            p.size = (0, 0);
            p.drawn = None;
        }
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        let Some(p) = self.popup.as_mut().filter(|p| &p.layer == layer) else { return };
        p.size = configure.new_size;
        p.drawn = None;
        self.draw();
    }
}

impl CompositorHandler for Agent {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        factor: i32,
    ) {
        if self.popup.as_ref().is_some_and(|p| p.layer.wl_surface() == surface) {
            self.rescale(factor);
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

impl OutputHandler for Agent {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl SeatHandler for Agent {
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
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            let repeat =
                Box::new(|agent: &mut Agent, _: &wl_keyboard::WlKeyboard, event: KeyEvent| agent.on_key(event));
            self.keyboard = self.seats.get_keyboard_with_repeat(qh, &seat, None, self.loop_handle.clone(), repeat).ok();
        }
        if capability == Capability::Pointer && self.pointer.is_none() {
            let surface = self.compositor.create_surface(qh);
            self.pointer =
                self.seats.get_pointer_with_theme(qh, &seat, self.shm.wl_shm(), surface, ThemeSpec::default()).ok();
        }
    }

    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat, capability: Capability) {
        if capability == Capability::Keyboard
            && let Some(k) = self.keyboard.take()
        {
            k.release();
        }
        if capability == Capability::Pointer
            && let Some(p) = self.pointer.take()
        {
            p.pointer().release();
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl KeyboardHandler for Agent {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
    }

    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
    ) {
    }

    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.on_key(event);
    }

    fn repeat_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.on_key(event);
    }

    fn release_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, _: KeyEvent) {
    }

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        modifiers: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
        self.modifiers = modifiers;
        if let Some(p) = &mut self.popup {
            p.field.caps = modifiers.caps_lock;
        }
        self.draw();
    }
}

impl PointerHandler for Agent {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        for e in events {
            match e.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => self.point(Some(e.position)),
                PointerEventKind::Leave { .. } => self.point(None),
                PointerEventKind::Press { button: BTN_LEFT, .. } => match self.popup.as_ref().and_then(|p| p.hover) {
                    Some(Button::Cancel) => self.close(false),
                    Some(Button::Confirm) => self.press(Key::Submit),
                    None => {}
                },
                _ => {}
            }
        }
    }
}

impl ShmHandler for Agent {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for Agent {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

delegate_compositor!(Agent);
delegate_output!(Agent);
delegate_shm!(Agent);
delegate_seat!(Agent);
delegate_keyboard!(Agent);
delegate_pointer!(Agent);
delegate_layer!(Agent);
delegate_registry!(Agent);
