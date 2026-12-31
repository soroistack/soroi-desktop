//! The session lock: one lock surface per output. The field is drawn onto the same surface, like
//! hyprlock does, and only its rectangle is sent as damage. A timer drives the animations, so they
//! do not depend on frame callbacks.

use std::time::{Duration, Instant};

use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay_client_toolkit::reexports::calloop::{EventLoop, LoopHandle, RegistrationToken, channel};
use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::seat::keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers};
use smithay_client_toolkit::seat::pointer::{PointerEvent, PointerEventKind, PointerHandler};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::session_lock::{
    SessionLock, SessionLockHandler, SessionLockState, SessionLockSurface, SessionLockSurfaceConfigure,
};
use smithay_client_toolkit::shm::slot::SlotPool;
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{
    delegate_compositor, delegate_keyboard, delegate_output, delegate_pointer, delegate_registry, delegate_seat,
    delegate_session_lock, delegate_shm, registry_handlers,
};
use wayland_client::globals::registry_queue_init;
use wayland_client::protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface};
use wayland_client::{Connection, QueueHandle};

use crate::auth::{self, Outcome};
use crate::clock;
use crate::field::{Action, Field};
use crate::keys;
use crate::layout::box_origin;
use crate::render::paint::{over_argb, to_argb};
use crate::render::{self, Assets};
use crate::settings::Settings;

/// LATCH_DEBUG=1 logs events to stderr. It never logs typed text.
fn debug() -> bool {
    std::env::var_os("LATCH_DEBUG").is_some()
}

const TICK: Duration = Duration::from_millis(250);
/// About 30 frames per second while the field animates.
const FRAME: Duration = Duration::from_millis(33);

struct Screen {
    output: wl_output::WlOutput,
    lock_surface: SessionLockSurface,
    /// Logical size from the last configure. Zero until the first one.
    size: (u32, u32),
    scale: i32,
    /// The screen without the field, already in wl_shm byte order. Every field frame starts from it.
    base: Vec<u8>,
}

struct Latch {
    conn: Connection,
    qh: QueueHandle<Latch>,
    registry: RegistryState,
    outputs: OutputState,
    compositor: CompositorState,
    shm: Shm,
    seats: SeatState,
    pool: SlotPool,
    lock: Option<SessionLock>,
    screens: Vec<Screen>,
    assets: Assets,
    settings: Settings,
    field: Field,
    modifiers: Modifiers,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    pointer: Option<wl_pointer::WlPointer>,
    loop_handle: LoopHandle<'static, Latch>,
    animation: Option<RegistrationToken>,
    auth_tx: channel::Sender<Outcome>,
    pam_service: String,
    user: String,
    now: clock::Now,
    exit: Option<i32>,
}

/// Locks the session and returns the exit code: 0 after a correct password, 1 when locking failed.
pub fn run(settings: Settings) -> i32 {
    match try_run(settings) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("latch: {e}");
            soroi_desktop_report::capture_message(&format!("lock failed: {e}"));
            1
        }
    }
}

fn try_run(settings: Settings) -> Result<i32, Box<dyn std::error::Error>> {
    let user = auth::current_user().ok_or("cannot find the current user")?;
    let conn = Connection::connect_to_env().map_err(|e| format!("no Wayland display: {e}"))?;
    let (globals, queue) = registry_queue_init(&conn)?;
    let qh = queue.handle();
    let mut event_loop: EventLoop<Latch> = EventLoop::try_new()?;

    // Lock first and load the wallpaper after, so the screen goes dark at once.
    let lock_state = SessionLockState::new(&globals, &qh);
    let lock = lock_state.lock(&qh).map_err(|_| "this compositor does not support ext-session-lock-v1")?;
    conn.flush()?;

    let compositor = CompositorState::bind(&globals, &qh)?;
    let shm = Shm::bind(&globals, &qh)?;
    let pool = SlotPool::new(4 * 1920 * 1080, &shm)?;
    let (auth_tx, auth_rx) = channel::channel::<Outcome>();

    let now = clock::now();
    let mut latch = Latch {
        conn: conn.clone(),
        qh: qh.clone(),
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        compositor,
        shm,
        seats: SeatState::new(&globals, &qh),
        pool,
        lock: Some(lock),
        screens: Vec::new(),
        assets: crate::load_assets_for(&settings, now.yday),
        pam_service: settings.pam_service(),
        settings,
        field: Field::new(Instant::now()),
        modifiers: Modifiers::default(),
        keyboard: None,
        pointer: None,
        loop_handle: event_loop.handle(),
        animation: None,
        auth_tx,
        user,
        now,
        exit: None,
    };
    for output in latch.outputs.outputs().collect::<Vec<_>>() {
        latch.add_screen(output);
    }

    WaylandSource::new(conn, queue).insert(event_loop.handle()).map_err(|e| e.to_string())?;
    event_loop
        .handle()
        .insert_source(auth_rx, |event, _, latch| {
            if let channel::Event::Msg(outcome) = event {
                latch.auth_done(outcome);
            }
        })
        .map_err(|e| e.to_string())?;
    event_loop
        .handle()
        .insert_source(Timer::from_duration(TICK), |_, _, latch| {
            latch.tick();
            TimeoutAction::ToDuration(TICK)
        })
        .map_err(|e| e.to_string())?;

    loop {
        event_loop.dispatch(None, &mut latch)?;
        if let Some(code) = latch.exit {
            return Ok(code);
        }
    }
}

impl Latch {
    fn add_screen(&mut self, output: wl_output::WlOutput) {
        let Some(lock) = &self.lock else { return };
        let surface = self.compositor.create_surface(&self.qh);
        let lock_surface = lock.create_lock_surface(surface, &output, &self.qh);
        self.screens.push(Screen { output, lock_surface, size: (0, 0), scale: 1, base: Vec::new() });
    }

    /// Redraws the background, quote and clock, then the whole surface.
    fn draw_screen(&mut self, i: usize) {
        let s = &mut self.screens[i];
        if s.size.0 == 0 {
            return;
        }
        let (w, h) = (s.size.0 * s.scale as u32, s.size.1 * s.scale as u32);
        let pm = self.assets.screen(w, h, s.scale as f32, &self.now.text());
        s.base.resize(pm.data().len(), 0);
        to_argb(pm.data(), &mut s.base);
        self.present(i, true);
    }

    /// Sends the cached screen with the field on top. Unless `full`, only the field box is damage.
    fn present(&mut self, i: usize, full: bool) {
        let s = &self.screens[i];
        if s.size.0 == 0 || s.base.is_empty() {
            return;
        }
        let scale = s.scale;
        let (w, h) = (s.size.0 as i32 * scale, s.size.1 as i32 * scale);
        let view = self.field.view(Instant::now());
        if debug() {
            eprintln!("latch: draw screen {i} full={full} field alpha={:.2} dots={}", view.alpha, view.dots);
        }
        let field = render::field(&self.assets, &view, scale as f32);
        let (bx, by) = box_origin(s.size.0 as i32, s.size.1 as i32);
        let (fx, fy) = (bx * scale, by * scale);
        let Ok((buffer, canvas)) = self.pool.create_buffer(w, h, w * 4, wl_shm::Format::Argb8888) else {
            eprintln!("latch: cannot allocate a {w}x{h} buffer");
            soroi_desktop_report::capture_message(&format!("cannot allocate a {w}x{h} buffer"));
            return;
        };
        canvas.copy_from_slice(&s.base);
        over_argb(canvas, w as usize, h as usize, &field, fx, fy);
        let surface = s.lock_surface.wl_surface();
        surface.set_buffer_scale(scale);
        if buffer.attach_to(surface).is_err() {
            return;
        }
        if full {
            surface.damage_buffer(0, 0, w, h);
        } else {
            surface.damage_buffer(fx, fy, field.width() as i32, field.height() as i32);
        }
        surface.commit();
    }

    /// Draws the field now, and keeps drawing it on a timer while it moves.
    fn redraw_fields(&mut self) {
        for i in 0..self.screens.len() {
            self.present(i, false);
        }
        if self.animation.is_some() || !self.field.animating(Instant::now()) {
            return;
        }
        let token = self.loop_handle.insert_source(Timer::from_duration(FRAME), |_, _, latch| {
            for i in 0..latch.screens.len() {
                latch.present(i, false);
            }
            if latch.field.animating(Instant::now()) {
                TimeoutAction::ToDuration(FRAME)
            } else {
                latch.animation = None;
                TimeoutAction::Drop
            }
        });
        self.animation = token.ok();
    }

    fn tick(&mut self) {
        if self.field.update(Instant::now()) {
            self.redraw_fields();
        }
        let now = clock::now();
        if now.minute != self.now.minute || now.hour != self.now.hour {
            if now.yday != self.now.yday {
                self.assets.quote = crate::quote_for(&self.settings, now.yday);
            }
            self.now = now;
            for i in 0..self.screens.len() {
                self.draw_screen(i);
            }
        }
    }

    fn on_key(&mut self, event: KeyEvent) {
        let key = keys::map(event.keysym, event.utf8.as_deref(), &self.modifiers);
        if debug() {
            let kind = match &key {
                crate::field::Key::Text(_) => "text".to_string(),
                other => format!("{other:?}"),
            };
            eprintln!("latch: key {kind}");
        }
        match self.field.key(key, Instant::now()) {
            Action::None => return,
            Action::Redraw => {}
            Action::Check(password) => {
                let tx = self.auth_tx.clone();
                let (service, user) = (self.pam_service.clone(), self.user.clone());
                std::thread::spawn(move || {
                    let _ = tx.send(auth::check(&service, &user, password));
                });
            }
        }
        self.redraw_fields();
    }

    fn auth_done(&mut self, outcome: Outcome) {
        if outcome.ok {
            if let Some(lock) = self.lock.take() {
                lock.unlock();
            }
            // The compositor must see the unlock before this process exits, or it stays locked.
            let _ = self.conn.roundtrip();
            self.exit = Some(0);
            return;
        }
        self.field.finish(outcome, Instant::now());
        self.redraw_fields();
    }

    fn screen_of(&self, surface: &wl_surface::WlSurface) -> Option<usize> {
        self.screens.iter().position(|s| s.lock_surface.wl_surface() == surface)
    }
}

impl SessionLockHandler for Latch {
    fn locked(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {}

    fn finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        eprintln!("latch: the compositor refused the lock. Is another lock screen running?");
        self.exit = Some(1);
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: SessionLockSurface,
        configure: SessionLockSurfaceConfigure,
        _: u32,
    ) {
        let Some(i) = self.screen_of(surface.wl_surface()) else { return };
        let scale = self.outputs.info(&self.screens[i].output).map_or(1, |o| o.scale_factor.max(1));
        if debug() {
            eprintln!("latch: configure screen {i} {:?}", configure.new_size);
        }
        let s = &mut self.screens[i];
        s.size = configure.new_size;
        s.scale = scale;
        self.draw_screen(i);
    }
}

impl CompositorHandler for Latch {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        factor: i32,
    ) {
        let Some(i) = self.screen_of(surface) else { return };
        if self.screens[i].scale != factor && factor > 0 {
            self.screens[i].scale = factor;
            self.draw_screen(i);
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

impl OutputHandler for Latch {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        if !self.screens.iter().any(|s| s.output == output) {
            self.add_screen(output);
        }
    }

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        let Some(i) = self.screens.iter().position(|s| s.output == output) else { return };
        let scale = self.outputs.info(&output).map_or(1, |o| o.scale_factor.max(1));
        if self.screens[i].scale != scale {
            self.screens[i].scale = scale;
            self.draw_screen(i);
        }
    }

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        self.screens.retain(|s| s.output != output);
    }
}

impl SeatHandler for Latch {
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
                Box::new(|latch: &mut Latch, _: &wl_keyboard::WlKeyboard, event: KeyEvent| latch.on_key(event));
            self.keyboard = self.seats.get_keyboard_with_repeat(qh, &seat, None, self.loop_handle.clone(), repeat).ok();
        }
        if capability == Capability::Pointer && self.pointer.is_none() {
            self.pointer = self.seats.get_pointer(qh, &seat).ok();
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
            p.release();
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl KeyboardHandler for Latch {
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
        if self.field.caps != modifiers.caps_lock {
            self.field.caps = modifiers.caps_lock;
            self.redraw_fields();
        }
    }
}

impl PointerHandler for Latch {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        pointer: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        for e in events {
            if let PointerEventKind::Enter { serial } = e.kind {
                pointer.set_cursor(serial, None, 0, 0);
            }
        }
    }
}

impl ShmHandler for Latch {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for Latch {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

delegate_compositor!(Latch);
delegate_output!(Latch);
delegate_session_lock!(Latch);
delegate_shm!(Latch);
delegate_seat!(Latch);
delegate_keyboard!(Latch);
delegate_pointer!(Latch);
delegate_registry!(Latch);
