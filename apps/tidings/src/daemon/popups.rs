//! The Wayland side: one layer surface in the top right corner that holds the stack of cards. It exists only while a
//! card is on screen. The compositor puts it on the focused output.

use std::time::{Duration, Instant};

use smithay_client_toolkit::activation::{ActivationHandler, ActivationState, RequestData, RequestDataExt};
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState, Region};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay_client_toolkit::reexports::calloop::{EventLoop, LoopHandle, RegistrationToken, channel};
use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::seat::pointer::{
    BTN_LEFT, BTN_MIDDLE, BTN_RIGHT, CursorIcon, PointerEvent, PointerEventKind, PointerHandler, ThemeSpec,
    ThemedPointer,
};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure,
};
use smithay_client_toolkit::shm::slot::SlotPool;
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{
    delegate_activation, delegate_compositor, delegate_layer, delegate_output, delegate_pointer, delegate_registry,
    delegate_seat, delegate_shm, registry_handlers,
};
use tiny_skia::{Pixmap, PixmapPaint, Transform};
use wayland_client::globals::registry_queue_init;
use wayland_client::protocol::{wl_output, wl_pointer, wl_seat, wl_shm, wl_surface};
use wayland_client::{Connection, QueueHandle};
use zbus::blocking::Connection as Bus;

use super::bus::{self, Counts, Shared, Wake};
use super::core::{Out, Popup, Reason, VISIBLE};
use super::draw::{CARD_W, Card, GAP, Hit, MORE_H, Painter, SHADOW};
use super::paint::to_argb;
use crate::settings::Settings;

/// From the screen edges and from the bar.
const MARGIN: f32 = 12.0;
const ENTER: f32 = 0.18;
const LEAVE: f32 = 0.14;
/// An action goes out without a token after this.
const TOKEN_WAIT: Duration = Duration::from_millis(300);
/// How far a new card slides in from the right.
const SLIDE: f32 = 28.0;

/// A card on screen. It outlives its popup while it fades out.
struct Shown {
    popup: Popup,
    card: Card,
    hover: Option<Hit>,
    y: f32,
    born: Instant,
    leaving: Option<Instant>,
}

struct Surface {
    layer: LayerSurface,
    height: u32,
    scale: i32,
    configured: bool,
}

struct Daemon {
    conn: Connection,
    registry: RegistryState,
    outputs: OutputState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    shm: Shm,
    seats: SeatState,
    activation: Option<ActivationState>,
    pool: SlotPool,
    qh: QueueHandle<Daemon>,
    loop_handle: LoopHandle<'static, Daemon>,
    bus: Bus,
    shared: Shared,
    counts: Counts,
    painter: Painter,
    surface: Option<Surface>,
    cards: Vec<Shown>,
    more: usize,
    more_y: f32,
    timer: Option<RegistrationToken>,
    frame_pending: bool,
    last_frame: Instant,
    pointer: Option<ThemedPointer>,
    seat: Option<wl_seat::WlSeat>,
    /// Of the last button press, which the activation token needs.
    serial: u32,
    /// The core's signals come from a click now, not from D-Bus.
    clicked: bool,
    /// Actions that wait for their token: the ID, the key and why it closed meanwhile.
    held: Vec<(u32, String, Option<Reason>)>,
    /// The pointer in surface pixels.
    pointer_at: Option<(f64, f64)>,
    only_output: Option<String>,
}

/// Runs until the compositor goes away. `output` pins the popups to one output, for tests.
pub fn run(output: Option<String>) -> Result<(), String> {
    let conn = Connection::connect_to_env().map_err(|e| format!("no Wayland display: {e}"))?;
    let (globals, queue) = registry_queue_init(&conn).map_err(|e| e.to_string())?;
    let qh: QueueHandle<Daemon> = queue.handle();
    let mut event_loop: EventLoop<Daemon> = EventLoop::try_new().map_err(|e| e.to_string())?;
    let compositor = CompositorState::bind(&globals, &qh).map_err(|e| e.to_string())?;
    let layer_shell = LayerShell::bind(&globals, &qh)
        .map_err(|_| "this desktop has no wlr-layer-shell, so it must show notifications itself")?;
    let shm = Shm::bind(&globals, &qh).map_err(|e| e.to_string())?;
    let pool = SlotPool::new(1 << 20, &shm).map_err(|e| e.to_string())?;

    let (tx, rx) = channel::channel::<Wake>();
    let shared = Shared::new(tx);
    let bus = bus::serve(&shared)?;

    let mut app = Daemon {
        conn: conn.clone(),
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        compositor,
        layer_shell,
        shm,
        seats: SeatState::new(&globals, &qh),
        activation: ActivationState::bind(&globals, &qh).ok(),
        pool,
        qh,
        loop_handle: event_loop.handle(),
        bus,
        shared,
        counts: Counts::default(),
        painter: Painter::new(Settings::load().palette().theme()),
        surface: None,
        cards: Vec::new(),
        more: 0,
        more_y: 0.0,
        timer: None,
        frame_pending: false,
        last_frame: Instant::now(),
        pointer: None,
        seat: None,
        serial: 0,
        clicked: false,
        held: Vec::new(),
        pointer_at: None,
        only_output: output,
    };
    WaylandSource::new(conn, queue).insert(event_loop.handle()).map_err(|e| e.to_string())?;
    event_loop
        .handle()
        .insert_source(rx, |event, _, app| {
            if let channel::Event::Msg(Wake) = event {
                app.sync(true);
            }
        })
        .map_err(|e| e.to_string())?;
    loop {
        event_loop.dispatch(None, &mut app).map_err(|e| e.to_string())?;
    }
}

impl Daemon {
    /// Sends what the core has to say, matches the cards to its popups and sets the next timer.
    fn sync(&mut self, announce: bool) {
        let (out, popups, total, counts, wake) = {
            let mut c = self.shared.lock();
            c.tick(Instant::now());
            let out = std::mem::take(&mut c.out);
            let shown: Vec<Popup> = c.popups.iter().take(VISIBLE).cloned().collect();
            (out, shown, c.popups.len(), Counts::of(&c), c.next_wake())
        };
        for o in out {
            self.signal(o);
        }
        if announce || counts != self.counts {
            bus::announce(&self.bus, counts);
        }
        self.counts = counts;
        self.match_cards(popups, total);
        if let Some(t) = self.timer.take() {
            self.loop_handle.remove(t);
        }
        if let Some(d) = wake {
            let t = Timer::from_duration(d + Duration::from_millis(5));
            self.timer = self
                .loop_handle
                .insert_source(t, |_, _, app| {
                    app.timer = None;
                    app.sync(false);
                    TimeoutAction::Drop
                })
                .ok();
        }
        self.redraw();
    }

    /// A clicked action waits for an activation token, so the app may raise its window. Its close signal waits with it,
    /// because apps stop listening once the notification is closed.
    fn signal(&mut self, o: Out) {
        match &o {
            Out::Action(id, key) if self.clicked => {
                if let (Some(a), Some(s)) = (&self.activation, &self.surface) {
                    let inner = RequestData {
                        app_id: None,
                        seat_and_serial: self.seat.clone().map(|seat| (seat, self.serial)),
                        surface: Some(s.layer.wl_surface().clone()),
                    };
                    let id = *id;
                    a.request_token_with_data(&self.qh, ActionToken { inner, id });
                    self.held.push((id, key.clone(), None));
                    let _ = self.loop_handle.insert_source(Timer::from_duration(TOKEN_WAIT), move |_, _, app| {
                        app.release(id, None);
                        TimeoutAction::Drop
                    });
                    return;
                }
            }
            Out::Closed(id, why) => {
                if let Some(h) = self.held.iter_mut().find(|h| h.0 == *id) {
                    h.2 = Some(*why);
                    return;
                }
            }
            Out::Action(..) => {}
        }
        bus::send(&self.bus, &o, None);
    }

    /// Sends a held action, then its close signal.
    fn release(&mut self, id: u32, token: Option<&str>) {
        let Some(i) = self.held.iter().position(|h| h.0 == id) else { return };
        let (id, key, why) = self.held.remove(i);
        bus::send(&self.bus, &Out::Action(id, key), token);
        if let Some(why) = why {
            bus::send(&self.bus, &Out::Closed(id, why), None);
        }
    }

    fn match_cards(&mut self, popups: Vec<Popup>, total: usize) {
        let now = Instant::now();
        if self.cards.is_empty() && !popups.is_empty() {
            // A new stack picks up a changed theme.
            let theme = Settings::load().palette().theme();
            if theme != self.painter.theme {
                self.painter.theme = theme;
            }
            self.last_frame = now;
        }
        for s in &mut self.cards {
            if s.leaving.is_none() && !popups.iter().any(|p| p.id == s.popup.id) {
                s.leaving = Some(now);
            }
        }
        let scale = self.scale() as f32;
        let mut next: Vec<Shown> = Vec::new();
        let mut y = 0.0;
        for p in popups {
            let old = self.cards.iter().position(|s| s.leaving.is_none() && s.popup.id == p.id);
            let shown = match old.map(|i| self.cards.remove(i)) {
                Some(s) if s.popup.version == p.version => Some(s),
                Some(s) => self.painter.card(&p, s.hover.as_ref(), scale).map(|card| Shown { popup: p, card, ..s }),
                None => self.painter.card(&p, None, scale).map(|card| Shown {
                    popup: p,
                    card,
                    hover: None,
                    y,
                    born: now,
                    leaving: None,
                }),
            };
            if let Some(s) = shown {
                y += s.card.h + GAP;
                next.push(s);
            }
        }
        // Cards that fade out stay last, so new ones draw over them.
        next.append(&mut self.cards);
        self.cards = next;
        // Cards that do not fit on the screen count as more.
        let room = self.room();
        let mut y = 0.0;
        let mut fit = 0;
        for s in self.cards.iter().filter(|s| s.leaving.is_none()) {
            y += s.card.h + GAP;
            if y > room && fit > 0 {
                break;
            }
            fit += 1;
        }
        let mut seen = 0;
        self.cards.retain(|s| {
            seen += usize::from(s.leaving.is_none());
            s.leaving.is_some() || seen <= fit
        });
        self.more = total - fit.min(total);
    }

    fn scale(&self) -> i32 {
        let best = || self.outputs.outputs().filter_map(|o| Some(self.outputs.info(&o)?.scale_factor)).max();
        self.surface.as_ref().map(|s| s.scale).or_else(best).unwrap_or(1).max(1)
    }

    /// The height the stack may take on the lowest output.
    fn room(&self) -> f32 {
        let h = self.outputs.outputs().filter_map(|o| self.outputs.info(&o)?.logical_size).map(|(_, h)| h).min();
        (h.unwrap_or(800) as f32 - MARGIN * 2.0 - MORE_H - 60.0).max(200.0)
    }

    /// Moves the cards one step and returns whether anything still moves.
    fn animate(&mut self, now: Instant) -> bool {
        let dt = (now - self.last_frame).as_secs_f32().min(0.05);
        self.last_frame = now;
        self.cards.retain(|s| s.leaving.is_none_or(|t| (now - t).as_secs_f32() < LEAVE));
        let mut moving = false;
        let mut target = 0.0;
        for s in &mut self.cards {
            if s.leaving.is_some() {
                moving = true;
                continue;
            }
            let step = (target - s.y) * (1.0 - (-dt * 18.0).exp());
            s.y = if (target - s.y).abs() < 0.5 { target } else { s.y + step };
            moving |= s.y != target || (now - s.born).as_secs_f32() < ENTER;
            target += s.card.h + GAP;
        }
        self.more_y = target;
        moving
    }

    fn redraw(&mut self) {
        let now = Instant::now();
        let moving = self.animate(now);
        if self.cards.is_empty() {
            if self.surface.take().is_some() {
                self.pointer_at = None;
                self.frame_pending = false;
                self.shared.lock().set_hover(false, now);
            }
            return;
        }
        let bottom = self.cards.iter().map(|s| s.y + s.card.h).fold(self.more_y, f32::max);
        let more_h = if self.more > 0 { MORE_H } else { 0.0 };
        let need = (bottom + more_h + SHADOW * 2.0).ceil() as u32;
        let Some(s) = &mut self.surface else {
            self.open(need);
            return;
        };
        // It shrinks only at rest, so a card that fades out is not cut off.
        if need > s.height || (!moving && need != s.height) {
            s.height = need;
            s.layer.set_size((CARD_W + SHADOW * 2.0) as u32, need);
            s.layer.commit();
            // The configure event draws. It always comes, because the size changed.
            return;
        }
        self.draw(now, moving);
    }

    fn open(&mut self, height: u32) {
        let output = self.only_output.as_ref().and_then(|want| {
            self.outputs.outputs().find(|o| self.outputs.info(o).and_then(|i| i.name).as_ref() == Some(want))
        });
        if self.only_output.is_some() && output.is_none() {
            return;
        }
        let surface = self.compositor.create_surface(&self.qh);
        let layer =
            self.layer_shell.create_layer_surface(&self.qh, surface, Layer::Overlay, Some("tidings"), output.as_ref());
        layer.set_anchor(Anchor::TOP | Anchor::RIGHT);
        layer.set_size((CARD_W + SHADOW * 2.0) as u32, height);
        let m = (MARGIN - SHADOW) as i32;
        layer.set_margin(m, m, 0, 0);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.commit();
        let scale = self.scale();
        self.surface = Some(Surface { layer, height, scale, configured: false });
    }

    fn draw(&mut self, now: Instant, moving: bool) {
        let Some(s) = &self.surface else { return };
        if !s.configured {
            return;
        }
        let k = s.scale as f32;
        let (w, h) = (((CARD_W + SHADOW * 2.0) * k) as u32, s.height * s.scale as u32);
        let Some(mut pix) = Pixmap::new(w, h) else { return };
        for c in self.cards.iter().rev() {
            let age = (now - c.born).as_secs_f32();
            let t = 1.0 - (1.0 - (age / ENTER).clamp(0.0, 1.0)).powi(3);
            let gone = c.leaving.map_or(0.0, |t| ((now - t).as_secs_f32() / LEAVE).clamp(0.0, 1.0));
            let x = (1.0 - t) * SLIDE + gone * SLIDE * 0.5;
            let paint = PixmapPaint { opacity: t * (1.0 - gone), ..Default::default() };
            let at = Transform::identity();
            pix.draw_pixmap((x * k) as i32, (c.y * k).round() as i32, c.card.pix.as_ref(), &paint, at, None);
        }
        if self.more > 0 {
            self.painter.more(&mut pix, self.more, SHADOW, self.more_y + SHADOW, k);
        }
        let Ok((buffer, canvas)) = self.pool.create_buffer(w as i32, h as i32, w as i32 * 4, wl_shm::Format::Argb8888)
        else {
            eprintln!("tidings: cannot allocate a {w}x{h} buffer");
            return;
        };
        to_argb(pix.data(), canvas);
        let surface = s.layer.wl_surface();
        // Clicks between the cards and on their shadows go to the window below.
        if let Ok(region) = Region::new(&self.compositor) {
            for c in self.cards.iter().filter(|c| c.leaving.is_none()) {
                region.add(SHADOW as i32, (c.y + SHADOW) as i32, CARD_W as i32, c.card.h as i32);
            }
            surface.set_input_region(Some(region.wl_region()));
        }
        surface.set_buffer_scale(s.scale);
        if buffer.attach_to(surface).is_err() {
            return;
        }
        surface.damage_buffer(0, 0, w as i32, h as i32);
        if moving && !self.frame_pending {
            surface.frame(&self.qh, surface.clone());
            self.frame_pending = true;
        }
        surface.commit();
    }

    /// Redraws the card under the pointer with its hover state, and stops the timers while there is one.
    fn hover(&mut self) {
        let at = self.pointer_at.map(|(x, y)| (x as f32 - SHADOW, y as f32 - SHADOW));
        let scale = self.scale() as f32;
        let mut any = false;
        let mut changed = false;
        for c in self.cards.iter_mut().filter(|c| c.leaving.is_none()) {
            let hit = at.and_then(|(x, y)| {
                // The close button exists only on a hovered card, so its area is tested on the hovered drawing.
                c.card.hit(x, y - c.y)
            });
            any |= hit.is_some();
            if hit != c.hover {
                if let Some(card) = self.painter.card(&c.popup, hit.as_ref(), scale) {
                    c.card = card;
                }
                c.hover = hit;
                changed = true;
            }
        }
        if let Some(p) = &self.pointer {
            let hand = self.cards.iter().any(|c| match &c.hover {
                Some(Hit::Card) => c.popup.default_action().is_some(),
                h => h.is_some(),
            });
            let _ = p.set_cursor(&self.conn, if hand { CursorIcon::Pointer } else { CursorIcon::Default });
        }
        self.shared.lock().set_hover(any, Instant::now());
        if changed {
            self.sync(false);
        }
    }

    fn press(&mut self, button: u32) {
        let hit = self.cards.iter().find_map(|c| Some((c.popup.clone(), c.hover.clone()?)));
        let Some((p, hit)) = hit else { return };
        let now = Instant::now();
        {
            let mut core = self.shared.lock();
            match (button, hit) {
                (BTN_LEFT, Hit::Button(key)) => core.invoke(p.id, &key, now),
                (BTN_LEFT, Hit::Card) if p.default_action().is_some() => core.invoke(p.id, "default", now),
                (BTN_LEFT | BTN_RIGHT, _) => {
                    core.close(p.id, Reason::Dismissed, now);
                }
                (BTN_MIDDLE, _) => core.close_all(now),
                _ => {}
            }
            core.set_hover(false, now);
        }
        self.clicked = true;
        self.sync(false);
        self.clicked = false;
    }
}

/// An activation token request that remembers the action it is for.
struct ActionToken {
    inner: RequestData,
    id: u32,
}

impl RequestDataExt for ActionToken {
    fn app_id(&self) -> Option<&str> {
        self.inner.app_id()
    }

    fn seat_and_serial(&self) -> Option<(&wl_seat::WlSeat, u32)> {
        self.inner.seat_and_serial()
    }

    fn surface(&self) -> Option<&wl_surface::WlSurface> {
        self.inner.surface()
    }
}

impl ActivationHandler for Daemon {
    type RequestData = ActionToken;

    fn new_token(&mut self, token: String, data: &ActionToken) {
        self.release(data.id, Some(&token));
    }
}

impl LayerShellHandler for Daemon {
    /// The output went away. The next change opens the stack on another one.
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        self.surface = None;
        self.frame_pending = false;
        self.pointer_at = None;
        self.shared.lock().set_hover(false, Instant::now());
        self.sync(false);
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        _: LayerSurfaceConfigure,
        _: u32,
    ) {
        let Some(s) = self.surface.as_mut().filter(|s| &s.layer == layer) else { return };
        s.configured = true;
        let now = Instant::now();
        let moving = self.animate(now);
        self.draw(now, moving);
    }
}

impl CompositorHandler for Daemon {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        factor: i32,
    ) {
        let Some(s) = self.surface.as_mut().filter(|s| s.layer.wl_surface() == surface) else { return };
        if factor < 1 || s.scale == factor {
            return;
        }
        s.scale = factor;
        for c in &mut self.cards {
            if let Some(card) = self.painter.card(&c.popup, c.hover.as_ref(), factor as f32) {
                c.card = card;
            }
        }
        self.redraw();
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &wl_surface::WlSurface, _: u32) {
        if self.surface.as_ref().is_some_and(|s| s.layer.wl_surface() == surface) {
            self.frame_pending = false;
            self.redraw();
            if self.pointer_at.is_some() {
                self.hover();
            }
        }
    }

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

impl OutputHandler for Daemon {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    /// Cards that came before the output was known show now.
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        if self.surface.is_none() {
            self.sync(false);
        }
    }

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl SeatHandler for Daemon {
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
            self.pointer =
                self.seats.get_pointer_with_theme(qh, &seat, self.shm.wl_shm(), surface, ThemeSpec::default()).ok();
            self.seat = Some(seat);
        }
    }

    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat, capability: Capability) {
        if capability == Capability::Pointer
            && let Some(p) = self.pointer.take()
        {
            p.pointer().release();
            self.pointer_at = None;
            self.hover();
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl PointerHandler for Daemon {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        for e in events {
            if self.surface.as_ref().is_none_or(|s| s.layer.wl_surface() != &e.surface) {
                continue;
            }
            match e.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    self.pointer_at = Some(e.position);
                    self.hover();
                }
                PointerEventKind::Leave { .. } => {
                    self.pointer_at = None;
                    self.hover();
                }
                PointerEventKind::Press { button, serial, .. } => {
                    self.serial = serial;
                    self.press(button);
                }
                _ => {}
            }
        }
    }
}

impl ShmHandler for Daemon {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for Daemon {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

delegate_compositor!(Daemon);
delegate_output!(Daemon);
delegate_shm!(Daemon);
delegate_seat!(Daemon);
delegate_pointer!(Daemon);
delegate_layer!(Daemon);
delegate_activation!(Daemon, ActionToken);
delegate_registry!(Daemon);
