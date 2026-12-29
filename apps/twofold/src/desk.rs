//! A small Wayland display for the windows of one side. Every app, game or web page of that side opens its window here,
//! and the panes draw it. Each side has its own display, so both windows have the keyboard and the mouse at once.

use std::collections::HashMap;
use std::io::Read;
use std::os::fd::{AsRawFd, OwnedFd};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use smithay::backend::allocator::Format;
use smithay::backend::allocator::dmabuf::Dmabuf;
use smithay::backend::input::{Axis, AxisSource, ButtonState, KeyState};
use smithay::backend::renderer::utils::{Buffer, RendererSurfaceStateUserData, on_commit_buffer_handler};
use smithay::desktop::utils::{
    bbox_from_surface_tree, send_frames_surface_tree, under_from_surface_tree, with_surfaces_surface_tree,
};
use smithay::desktop::{
    PopupKeyboardGrab, PopupKind, PopupManager, PopupPointerGrab, WindowSurfaceType, find_popup_root_surface,
    get_popup_toplevel_coords,
};
use smithay::input::keyboard::{FilterResult, XkbConfig};
use smithay::input::pointer::{
    AxisFrame, ButtonEvent, CursorImageAttributes, CursorImageStatus, Focus, MotionEvent, PointerHandle,
    RelativeMotionEvent,
};
use smithay::input::{Seat, SeatHandler, SeatState};
use smithay::output::{Mode, Output, PhysicalProperties, Scale, Subpixel};
use smithay::reexports::wayland_protocols::xdg::decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode as Decoration;
use smithay::reexports::wayland_protocols::xdg::shell::server::{xdg_positioner::Anchor, xdg_toplevel};
use smithay::reexports::wayland_server::backend::{ClientData, ClientId, DisconnectReason};
use smithay::reexports::wayland_server::protocol::{
    wl_buffer::WlBuffer, wl_seat::WlSeat, wl_shm, wl_surface::WlSurface,
};
use smithay::reexports::wayland_server::{Client, Display, DisplayHandle, ListeningSocket, Resource};
use smithay::utils::{Logical, Point, Rectangle, SERIAL_COUNTER, Serial, Size, Transform};
use smithay::wayland::buffer::BufferHandler;
use smithay::wayland::compositor::{
    CompositorClientState, CompositorHandler, CompositorState, TraversalAction, get_parent, is_sync_subsurface,
    with_states, with_surface_tree_upward,
};
use smithay::wayland::cursor_shape::CursorShapeManagerState;
use smithay::wayland::dmabuf::{
    DmabufFeedbackBuilder, DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier, get_dmabuf,
};
use smithay::wayland::fractional_scale::{FractionalScaleHandler, FractionalScaleManagerState, with_fractional_scale};
use smithay::wayland::output::{OutputHandler, OutputManagerState};
use smithay::wayland::pointer_constraints::{
    PointerConstraint, PointerConstraintsHandler, PointerConstraintsState, with_pointer_constraint,
};
use smithay::wayland::relative_pointer::RelativePointerManagerState;
use smithay::wayland::selection::data_device::{
    ClientDndGrabHandler, DataDeviceHandler, DataDeviceState, ServerDndGrabHandler,
    request_data_device_client_selection, set_data_device_focus, set_data_device_selection,
};
use smithay::wayland::selection::{SelectionHandler, SelectionSource, SelectionTarget};
use smithay::wayland::shell::xdg::decoration::{XdgDecorationHandler, XdgDecorationState};
use smithay::wayland::shell::xdg::{
    PopupSurface, PositionerState, SurfaceCachedState, ToplevelSurface, XdgShellHandler, XdgShellState,
    XdgToplevelSurfaceData,
};
use smithay::wayland::shm::{ShmHandler, ShmState, with_buffer_contents};
use smithay::wayland::tablet_manager::TabletSeatHandler;
use smithay::wayland::viewporter::ViewporterState;
use smithay::{
    delegate_compositor, delegate_cursor_shape, delegate_data_device, delegate_dmabuf, delegate_fractional_scale,
    delegate_output, delegate_pointer_constraints, delegate_relative_pointer, delegate_seat, delegate_shm,
    delegate_viewporter, delegate_xdg_decoration, delegate_xdg_shell,
};

/// The web program has the windows of many slots, and names the slot in the app id.
pub const WEB: u32 = 0;
pub const WEB_TITLE: &str = "twofold-page-";

const TEXT_TYPES: [&str; 2] = ["text/plain;charset=utf-8", "UTF8_STRING"];
/// A new window that is not on the screen still gets frames for this time, so it is ready when you go to it.
const WARM: Duration = Duration::from_secs(12);
const WARM_FRAME: i32 = 100;

/// What the graphics driver can take from apps without a copy.
#[derive(Clone)]
pub struct GpuFormats {
    pub device: libc::dev_t,
    pub formats: Vec<Format>,
}

/// One picture of a window, in the units of the window.
pub struct Quad {
    pub min: (f32, f32),
    pub size: (f32, f32),
    /// Left, top, right and bottom, from 0 to 1.
    pub uv: [f32; 4],
    pub source: Source,
}

#[derive(Clone)]
pub enum Source {
    /// Memory of the graphics card. The buffer stays with us while this lives.
    Gpu(Dmabuf, #[allow(dead_code)] Buffer),
    Pixels(Arc<Pixels>),
}

pub struct Pixels {
    pub surface: u32,
    pub version: u64,
    pub size: (i32, i32),
    pub rgba: Vec<u8>,
}

#[derive(Clone, PartialEq)]
pub enum Cursor {
    Hidden,
    Named(smithay::input::pointer::CursorIcon),
    /// The app draws its own, and it comes with the quads.
    Drawn,
}

/// The window of a pane. An app can open more windows in it, such as dialogs.
struct Slot {
    size: Size<i32, Logical>,
    scale: f64,
    /// How large the menus are drawn. A page that Chromium draws smaller still has menus in full size, at the places of
    /// the full size.
    menus: f64,
    windows: Vec<ToplevelSurface>,
    changed: Instant,
    opened: Option<Instant>,
}

impl Slot {
    fn menu_zoom(&self, popup: &PopupKind) -> f64 {
        // Chromium puts a hint at the mouse, and that place is right already.
        let is_hint = matches!(popup, PopupKind::Xdg(p) if p.with_pending_state(|s| s.positioner.anchor_edges) == Anchor::BottomRight);
        if is_hint { 1.0 } else { self.menus }
    }
}

pub struct Desk {
    shared: Arc<Mutex<Inner>>,
    wake: Arc<OwnedFd>,
}

struct Inner {
    display: Display<State>,
    state: State,
    sockets: Vec<(u32, ListeningSocket)>,
    name: String,
    closed: bool,
}

pub struct State {
    dh: DisplayHandle,
    compositor: CompositorState,
    xdg: XdgShellState,
    shm: ShmState,
    seats: SeatState<State>,
    seat: Seat<State>,
    data_device: DataDeviceState,
    dmabuf: DmabufState,
    output: Output,
    popups: PopupManager,
    slots: HashMap<u32, Slot>,
    shown: Option<u32>,
    cursor: CursorImageStatus,
    pointer: Point<f64, Logical>,
    /// Text that an app copied and the system does not have yet.
    copied: Arc<Mutex<Option<String>>>,
    start: Instant,
    versions: u64,
    changed: bool,
    /// The clipboard answers only on the thread of `serve`.
    jobs: Vec<Job>,
}

type Job = Box<dyn FnOnce(&mut State) + Send>;

#[derive(Default)]
struct ClientState {
    compositor: CompositorClientState,
    slot: u32,
}

impl ClientData for ClientState {
    fn initialized(&self, _: ClientId) {}
    fn disconnected(&self, _: ClientId, _: DisconnectReason) {}
}

impl Desk {
    /// `repaint` runs on another thread each time a shown window changed.
    pub fn new(
        name: &str,
        gpu: Option<GpuFormats>,
        keymap: Option<String>,
        repaint: impl Fn() + Send + 'static,
    ) -> Result<Desk, String> {
        let error = |e: &dyn std::fmt::Display| format!("cannot start the display of the {name} side: {e}");
        let display: Display<State> = Display::new().map_err(|e| error(&e))?;
        let dh = display.handle();
        let mut seats = SeatState::new();
        let mut seat = seats.new_wl_seat(&dh, "seat0");
        seat.add_keyboard(XkbConfig::default(), 400, 30).map_err(|e| error(&e))?;
        seat.add_pointer();

        let output = Output::new(
            "Twofold".into(),
            PhysicalProperties {
                size: (340, 190).into(),
                subpixel: Subpixel::Unknown,
                make: "Soroi".into(),
                model: "Twofold".into(),
            },
        );
        output.create_global::<State>(&dh);
        let mut dmabuf = DmabufState::new();
        if let Some(gpu) = gpu {
            let feedback = DmabufFeedbackBuilder::new(gpu.device, gpu.formats).build().map_err(|e| error(&e))?;
            dmabuf.create_global_with_default_feedback::<State>(&dh, &feedback);
        }
        // These live as long as the display.
        OutputManagerState::new_with_xdg_output::<State>(&dh);
        ViewporterState::new::<State>(&dh);
        FractionalScaleManagerState::new::<State>(&dh);
        CursorShapeManagerState::new::<State>(&dh);
        PointerConstraintsState::new::<State>(&dh);
        RelativePointerManagerState::new::<State>(&dh);
        XdgDecorationState::new::<State>(&dh);

        let mut state = State {
            compositor: CompositorState::new_v6::<State>(&dh),
            xdg: XdgShellState::new::<State>(&dh),
            shm: ShmState::new::<State>(&dh, vec![]),
            data_device: DataDeviceState::new::<State>(&dh),
            dh,
            seats,
            seat,
            dmabuf,
            output,
            popups: PopupManager::default(),
            slots: HashMap::new(),
            shown: None,
            cursor: CursorImageStatus::default_named(),
            pointer: (-1.0, -1.0).into(),
            copied: Arc::default(),
            start: Instant::now(),
            versions: 0,
            changed: false,
            jobs: Vec::new(),
        };
        if let Some(keymap) = keymap
            && let Some(keyboard) = state.seat.get_keyboard()
        {
            let _ = keyboard.set_keymap_from_string(&mut state, keymap);
        }
        state.set_output((1280, 800).into(), 1.0);

        let name = format!("twofold-{}-{name}", std::process::id());
        let shared = Arc::new(Mutex::new(Inner { display, state, sockets: Vec::new(), name, closed: false }));
        let wake = Arc::new(event_fd()?);
        let desk = Desk { shared: shared.clone(), wake: wake.clone() };
        std::thread::spawn(move || serve(&shared, &wake, &repaint));
        Ok(desk)
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The value of `WAYLAND_DISPLAY` for the program of this slot.
    pub fn open(&self, slot: u32) -> Result<String, String> {
        let mut inner = self.lock();
        let name = format!("{}-{slot}", inner.name);
        if !inner.sockets.iter().any(|(s, _)| *s == slot) {
            let socket = ListeningSocket::bind(&name).map_err(|e| format!("cannot open the display {name}: {e}"))?;
            inner.sockets.push((slot, socket));
            self.wake();
        }
        Ok(name)
    }

    /// No program can open a window in this slot any more.
    pub fn close(&self, slot: u32) {
        let mut inner = self.lock();
        inner.sockets.retain(|(s, _)| *s != slot);
        inner.state.slots.remove(&slot);
        self.wake();
    }

    /// Asks the windows of the slot for this size. Other slots keep theirs.
    pub fn resize(&self, slot: u32, size: (i32, i32), scale: f64, menus: f64) {
        let mut inner = self.lock();
        inner.state.resize(slot, size.into(), scale, menus);
        inner.flush();
    }

    /// Puts this slot on the screen: it gets frames, the keyboard and the mouse.
    pub fn show(&self, slot: Option<u32>) {
        let mut inner = self.lock();
        if inner.state.shown != slot {
            inner.state.show(slot);
            inner.flush();
            self.wake();
        }
    }

    /// The pictures of the shown slot, from back to front.
    pub fn quads(&self) -> Vec<Quad> {
        self.lock().state.quads()
    }

    /// The pictures are on the screen, so the apps can draw the next ones.
    pub fn drawn(&self) {
        let mut inner = self.lock();
        if let Some(slot) = inner.state.shown {
            inner.state.send_frames(slot);
        }
        inner.flush();
    }

    pub fn has_window(&self, slot: u32) -> bool {
        self.lock().state.slots.get(&slot).is_some_and(|s| s.opened.is_some() && !s.windows.is_empty())
    }

    /// How long the windows of the slot did not change.
    pub fn quiet(&self, slot: u32) -> Option<Duration> {
        let inner = self.lock();
        let slot = inner.state.slots.get(&slot)?;
        slot.opened.map(|_| slot.changed.elapsed())
    }

    pub fn cursor(&self) -> Cursor {
        match &self.lock().state.cursor {
            CursorImageStatus::Hidden => Cursor::Hidden,
            CursorImageStatus::Named(icon) => Cursor::Named(*icon),
            CursorImageStatus::Surface(_) => Cursor::Drawn,
        }
    }

    /// True while an app holds the mouse in place, like a game with a camera.
    pub fn holds_mouse(&self) -> bool {
        self.lock().state.holds_mouse()
    }

    pub fn move_mouse(&self, x: f64, y: f64) {
        self.with(|state| state.move_mouse((x, y).into()));
    }

    pub fn turn_mouse(&self, x: f64, y: f64) {
        self.with(|state| state.turn_mouse((x, y).into()));
    }

    /// `button` is a Linux code, such as 0x110 for the left one.
    pub fn press_mouse(&self, button: u32, down: bool) {
        self.with(|state| state.press_mouse(button, down));
    }

    pub fn wheel(&self, x: f64, y: f64, lines: bool) {
        self.with(|state| state.wheel(x, y, lines));
    }

    /// `code` is a Linux key code.
    pub fn press_key(&self, code: u32, down: bool) {
        self.with(|state| state.press_key(code, down));
    }

    /// Lets go of every key, for when Twofold loses the keyboard while one is down.
    pub fn release_keys(&self) {
        self.with(|state| {
            let Some(keyboard) = state.seat.get_keyboard() else { return };
            for code in keyboard.pressed_keys() {
                state.press_key(code.raw() - 8, false);
            }
        });
    }

    /// Puts the text into the clipboard of the app and presses `key` there, which has to come after it.
    pub fn paste(&self, text: String, key: u32) {
        self.with(|state| {
            state.jobs.push(Box::new(move |state| {
                let types = TEXT_TYPES.map(String::from).to_vec();
                set_data_device_selection(&state.dh, &state.seat, types, text);
                state.press_key(key, true);
                state.press_key(key, false);
            }));
        });
    }

    /// Text that an app copied, once.
    pub fn take_copied(&self) -> Option<String> {
        let copied = self.lock().state.copied.clone();
        copied.lock().ok()?.take()
    }

    fn with(&self, f: impl FnOnce(&mut State)) {
        let mut inner = self.lock();
        f(&mut inner.state);
        inner.flush();
        if !inner.state.jobs.is_empty() {
            self.wake();
        }
    }

    fn wake(&self) {
        let one = 1u64.to_ne_bytes();
        // SAFETY: the file is an open event counter, and it takes 8 bytes.
        unsafe { libc::write(self.wake.as_raw_fd(), one.as_ptr().cast(), one.len()) };
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        self.lock().closed = true;
        self.wake();
    }
}

fn event_fd() -> Result<OwnedFd, String> {
    use std::os::fd::FromRawFd;
    // SAFETY: a valid result is a new file that nothing else owns.
    unsafe {
        match libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) {
            -1 => Err(format!("cannot start the display: {}", std::io::Error::last_os_error())),
            fd => Ok(OwnedFd::from_raw_fd(fd)),
        }
    }
}

/// Takes the messages of the apps. It runs on its own thread, so a slow frame of Twofold does not stop them.
fn serve(shared: &Mutex<Inner>, wake: &OwnedFd, repaint: &impl Fn()) {
    loop {
        let (mut fds, warm) = {
            let mut inner = shared.lock().unwrap_or_else(|e| e.into_inner());
            if inner.closed {
                return;
            }
            let mut fds = vec![wake.as_raw_fd(), inner.display.backend().poll_fd().as_raw_fd()];
            fds.extend(inner.sockets.iter().map(|(_, socket)| socket.as_raw_fd()));
            (
                fds.into_iter().map(|fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 }).collect::<Vec<_>>(),
                inner.state.has_warm(),
            )
        };
        // SAFETY: the files stay open. A socket is closed on the thread of the window, which then wakes this one.
        unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, if warm { WARM_FRAME } else { -1 }) };
        if fds[0].revents != 0 {
            let mut count = [0u8; 8];
            // SAFETY: the counter gives 8 bytes.
            unsafe { libc::read(wake.as_raw_fd(), count.as_mut_ptr().cast(), 8) };
        }
        let changed = {
            let mut inner = shared.lock().unwrap_or_else(|e| e.into_inner());
            if inner.closed {
                return;
            }
            inner.accept();
            let Inner { display, state, .. } = &mut *inner;
            let _ = display.dispatch_clients(state);
            state.popups.cleanup();
            for job in std::mem::take(&mut state.jobs) {
                job(state);
            }
            if warm {
                state.send_warm_frames();
            }
            inner.flush();
            std::mem::take(&mut inner.state.changed)
        };
        if changed {
            repaint();
        }
    }
}

impl Inner {
    fn accept(&mut self) {
        let mut handle = self.display.handle();
        for (slot, socket) in &self.sockets {
            while let Ok(Some(stream)) = socket.accept() {
                let data = ClientState { slot: *slot, ..Default::default() };
                let _ = handle.insert_client(stream, Arc::new(data));
            }
        }
    }

    fn flush(&mut self) {
        let _ = self.display.flush_clients();
    }
}

impl State {
    fn set_output(&mut self, size: Size<i32, Logical>, scale: f64) {
        let mode = Mode { size: size.to_f64().to_physical(scale).to_i32_round(), refresh: 60_000 };
        for old in self.output.modes() {
            if old != mode {
                self.output.delete_mode(old);
            }
        }
        self.output.set_preferred(mode);
        self.output.change_current_state(
            Some(mode),
            Some(Transform::Normal),
            Some(Scale::Fractional(scale)),
            Some((0, 0).into()),
        );
    }

    fn slot_mut(&mut self, slot: u32) -> &mut Slot {
        self.slots.entry(slot).or_insert_with(|| Slot {
            size: (1280, 800).into(),
            scale: 1.0,
            menus: 1.0,
            windows: Vec::new(),
            changed: Instant::now(),
            opened: None,
        })
    }

    fn resize(&mut self, id: u32, size: Size<i32, Logical>, scale: f64, menus: f64) {
        let slot = self.slot_mut(id);
        slot.menus = menus;
        if slot.size == size && slot.scale == scale {
            return;
        }
        (slot.size, slot.scale) = (size, scale);
        for window in &slot.windows {
            with_surfaces_surface_tree(window.wl_surface(), |_, states| {
                with_fractional_scale(states, |f| f.set_preferred_scale(scale));
            });
            if window.is_initial_configure_sent() {
                configure(window, size);
            }
        }
        if self.shown == Some(id) {
            self.set_output(size, scale);
        }
    }

    fn show(&mut self, slot: Option<u32>) {
        self.move_mouse((-1.0, -1.0).into());
        self.shown = slot;
        self.cursor = CursorImageStatus::default_named();
        if let Some(id) = slot {
            let (size, scale) = (self.slot_mut(id).size, self.slot_mut(id).scale);
            self.set_output(size, scale);
        }
        self.focus();
        self.changed = true;
    }

    /// Gives the keyboard to the window in front.
    fn focus(&mut self) {
        let window = self.shown.and_then(|s| self.slots.get(&s)).and_then(|s| s.windows.last());
        let surface = window.map(|w| w.wl_surface().clone());
        if let Some(keyboard) = self.seat.get_keyboard()
            && !keyboard.is_grabbed()
            && keyboard.current_focus() != surface
        {
            keyboard.set_focus(self, surface, SERIAL_COUNTER.next_serial());
        }
    }

    fn slot_of(&self, surface: &WlSurface) -> Option<u32> {
        let mut root = surface.clone();
        while let Some(parent) = get_parent(&root) {
            root = parent;
        }
        if let Some(popup) = self.popups.find_popup(&root) {
            root = find_popup_root_surface(&popup).ok()?;
        }
        self.slots.iter().find(|(_, s)| s.windows.iter().any(|w| *w.wl_surface() == root)).map(|(id, _)| *id)
    }

    /// The surfaces of a slot from back to front, with their places and how large they are drawn.
    fn places(&self, slot: u32) -> Vec<(WlSurface, Point<i32, Logical>, f64)> {
        let Some(slot) = self.slots.get(&slot) else { return Vec::new() };
        let mut places = Vec::new();
        for window in &slot.windows {
            let surface = window.wl_surface();
            let geometry = geometry(surface);
            let free = slot.size - geometry.size;
            let at = Point::from((free.w.max(0) / 2, free.h.max(0) / 2));
            places.push((surface.clone(), at - geometry.loc, 1.0));
            for (popup, offset) in PopupManager::popups_for_surface(surface) {
                places.push((popup.wl_surface().clone(), at + offset - popup.geometry().loc, slot.menu_zoom(&popup)));
            }
        }
        places
    }

    fn quads(&self) -> Vec<Quad> {
        let mut quads = Vec::new();
        let Some(slot) = self.shown else { return quads };
        for (surface, at, zoom) in self.places(slot) {
            let first = quads.len();
            add_quads(&surface, at, &mut quads);
            let zoom = zoom as f32;
            for quad in &mut quads[first..] {
                quad.min = (quad.min.0 * zoom, quad.min.1 * zoom);
                quad.size = (quad.size.0 * zoom, quad.size.1 * zoom);
            }
        }
        if let CursorImageStatus::Surface(surface) = &self.cursor
            && surface.is_alive()
        {
            let hotspot = with_states(surface, |states| {
                let data = states.data_map.get::<Mutex<CursorImageAttributes>>();
                data.and_then(|d| d.lock().ok().map(|d| d.hotspot)).unwrap_or_default()
            });
            add_quads(surface, self.pointer.to_i32_round() - hotspot, &mut quads);
        }
        quads
    }

    fn send_frames(&mut self, slot: u32) {
        let time = self.start.elapsed();
        let mut surfaces: Vec<_> = self.places(slot).into_iter().map(|(surface, ..)| surface).collect();
        if let CursorImageStatus::Surface(surface) = &self.cursor {
            surfaces.push(surface.clone());
        }
        for surface in surfaces.iter().filter(|s| s.is_alive()) {
            send_frames_surface_tree(surface, &self.output, time, None, |_, _| Some(self.output.clone()));
        }
    }

    fn warm(&self) -> Vec<u32> {
        let is_warm = |s: &Slot| s.opened.is_some_and(|t| t.elapsed() < WARM);
        self.slots.iter().filter(|(id, s)| Some(**id) != self.shown && is_warm(s)).map(|(id, _)| *id).collect()
    }

    fn has_warm(&self) -> bool {
        !self.warm().is_empty()
    }

    fn send_warm_frames(&mut self) {
        for slot in self.warm() {
            self.send_frames(slot);
        }
    }

    fn now(&self) -> u32 {
        self.start.elapsed().as_millis() as u32
    }

    fn mouse(&self) -> PointerHandle<State> {
        self.seat.get_pointer().expect("the seat has a pointer from the start")
    }

    /// Also returns the mouse in the units of that surface.
    #[allow(clippy::type_complexity)]
    fn under(&self, at: Point<f64, Logical>) -> Option<((WlSurface, Point<f64, Logical>), Point<f64, Logical>)> {
        let places = self.places(self.shown?);
        places.iter().rev().find_map(|(surface, loc, zoom)| {
            let at = at.downscale(*zoom);
            under_from_surface_tree(surface, at, *loc, WindowSurfaceType::ALL)
                .map(|(surface, loc)| ((surface, loc.to_f64()), at))
        })
    }

    fn holds_mouse(&self) -> bool {
        let mouse = self.mouse();
        mouse.current_focus().is_some_and(|surface| {
            with_pointer_constraint(&surface, &mouse, |c| {
                c.is_some_and(|c| c.is_active() && matches!(&*c, PointerConstraint::Locked(_)))
            })
        })
    }

    fn move_mouse(&mut self, at: Point<f64, Logical>) {
        if self.holds_mouse() && self.under(at).is_some() {
            return;
        }
        self.pointer = at;
        let (focus, at) = self.under(at).map_or((None, at), |(focus, at)| (Some(focus), at));
        let mouse = self.mouse();
        let event = MotionEvent { location: at, serial: SERIAL_COUNTER.next_serial(), time: self.now() };
        mouse.motion(self, focus.clone(), &event);
        mouse.frame(self);
        if let Some((surface, _)) = focus {
            hold(&surface, &mouse);
        }
    }

    fn turn_mouse(&mut self, delta: Point<f64, Logical>) {
        let mouse = self.mouse();
        let focus = self.under(self.pointer).map(|(focus, _)| focus);
        let utime = self.start.elapsed().as_micros() as u64;
        mouse.relative_motion(self, focus, &RelativeMotionEvent { delta, delta_unaccel: delta, utime });
        mouse.frame(self);
    }

    fn press_mouse(&mut self, button: u32, down: bool) {
        let mouse = self.mouse();
        let state = if down { ButtonState::Pressed } else { ButtonState::Released };
        mouse.button(self, &ButtonEvent { button, state, serial: SERIAL_COUNTER.next_serial(), time: self.now() });
        mouse.frame(self);
        if down {
            self.focus();
        }
    }

    fn wheel(&mut self, x: f64, y: f64, lines: bool) {
        let mouse = self.mouse();
        let mut frame = AxisFrame::new(self.now()).source(if lines { AxisSource::Wheel } else { AxisSource::Finger });
        for (axis, value) in [(Axis::Horizontal, x), (Axis::Vertical, y)] {
            if value != 0.0 {
                frame = frame.value(axis, value);
                if lines {
                    frame = frame.v120(axis, (value * 8.0) as i32);
                }
            } else if !lines && x == 0.0 && y == 0.0 {
                frame = frame.stop(axis);
            }
        }
        mouse.axis(self, frame);
        mouse.frame(self);
    }

    fn press_key(&mut self, code: u32, down: bool) {
        let Some(keyboard) = self.seat.get_keyboard() else { return };
        let state = if down { KeyState::Pressed } else { KeyState::Released };
        let time = self.now();
        // Linux codes start 8 lower than the ones of the keymap.
        keyboard.input::<(), _>(self, (code + 8).into(), state, SERIAL_COUNTER.next_serial(), time, |_, _, _| {
            FilterResult::Forward
        });
    }

    /// Finds the slot of a new window. Its title is known now, because the window is complete.
    fn place_window(&mut self, window: &ToplevelSurface) {
        let surface = window.wl_surface();
        let of_client = surface.client().and_then(|c| c.get_data::<ClientState>().map(|d| d.slot)).unwrap_or(WEB);
        let slot = if of_client == WEB {
            let title = with_states(surface, |states| {
                let data = states.data_map.get::<XdgToplevelSurfaceData>();
                data.and_then(|d| d.lock().ok().and_then(|d| d.title.clone()))
            });
            title.and_then(|t| t.strip_prefix(WEB_TITLE)?.parse().ok()).unwrap_or(WEB)
        } else {
            of_client
        };
        let slot_ref = self.slot_mut(slot);
        slot_ref.windows.push(window.clone());
        let (size, scale) = (slot_ref.size, slot_ref.scale);
        with_states(surface, |states| with_fractional_scale(states, |f| f.set_preferred_scale(scale)));
        self.output.enter(surface);
        if window.parent().is_some() {
            window.with_pending_state(|s| s.states.set(xdg_toplevel::State::Activated));
            window.send_configure();
        } else {
            configure(window, size);
        }
        self.focus();
    }
}

/// Maximized, so apps draw no shadow and no round corners.
fn configure(window: &ToplevelSurface, size: Size<i32, Logical>) {
    if window.parent().is_some() {
        return;
    }
    window.with_pending_state(|s| {
        s.size = Some(size);
        s.states.set(xdg_toplevel::State::Activated);
        s.states.set(xdg_toplevel::State::Maximized);
        s.decoration_mode = Some(Decoration::ServerSide);
    });
    window.send_pending_configure();
}

fn geometry(surface: &WlSurface) -> Rectangle<i32, Logical> {
    let set = with_states(surface, |states| states.cached_state.get::<SurfaceCachedState>().current().geometry);
    set.unwrap_or_else(|| bbox_from_surface_tree(surface, (0, 0)))
}

fn add_quads(surface: &WlSurface, at: Point<i32, Logical>, quads: &mut Vec<Quad>) {
    let place = |states: &smithay::wayland::compositor::SurfaceData, at: &Point<i32, Logical>| {
        let data = states.data_map.get::<RendererSurfaceStateUserData>()?;
        data.lock().ok()?.view().map(|view| *at + view.offset)
    };
    with_surface_tree_upward(
        surface,
        at,
        |_, states, at| place(states, at).map_or(TraversalAction::SkipChildren, TraversalAction::DoChildren),
        |_, states, at| quads.extend(place(states, at).and_then(|at| quad(states, at))),
        |_, _, _| true,
    );
}

fn quad(states: &smithay::wayland::compositor::SurfaceData, at: Point<i32, Logical>) -> Option<Quad> {
    let data = states.data_map.get::<RendererSurfaceStateUserData>()?.lock().ok()?;
    let (view, whole, buffer) = (data.view()?, data.buffer_size()?.to_f64(), data.buffer()?);
    let (min, max) = (view.src.loc, view.src.loc + view.src.size);
    let mut uv = [min.x / whole.w, min.y / whole.h, max.x / whole.w, max.y / whole.h].map(|v| v as f32);
    let source = match get_dmabuf(buffer) {
        Ok(dmabuf) => {
            if dmabuf.y_inverted() {
                uv.swap(1, 3);
            }
            Source::Gpu(dmabuf.clone(), buffer.clone())
        }
        Err(_) => Source::Pixels(states.data_map.get::<Mutex<Option<Arc<Pixels>>>>()?.lock().ok()?.clone()?),
    };
    Some(Quad { min: (at.x as f32, at.y as f32), size: (view.dst.w as f32, view.dst.h as f32), uv, source })
}

/// Copies a picture in normal memory, so the app can use that memory again.
fn copy_pixels(buffer: &WlBuffer, surface: u32, version: u64) -> Option<Pixels> {
    with_buffer_contents(buffer, |start, len, data| {
        // SAFETY: the pool is mapped with this length while the closure runs.
        let pool = unsafe { std::slice::from_raw_parts(start, len) };
        let opaque = data.format == wl_shm::Format::Xrgb8888;
        let (width, height, stride) = (data.width as usize, data.height as usize, data.stride as usize);
        let mut rgba = Vec::with_capacity(width * height * 4);
        for y in 0..height {
            let row = pool.get(data.offset as usize + y * stride..)?.get(..width * 4)?;
            rgba.extend(
                row.as_chunks::<4>().0.iter().flat_map(|&[b, g, r, a]| [r, g, b, if opaque { 255 } else { a }]),
            );
        }
        Some(Pixels { surface, version, size: (data.width, data.height), rgba })
    })
    .ok()
    .flatten()
}

fn hold(surface: &WlSurface, mouse: &PointerHandle<State>) {
    with_pointer_constraint(surface, mouse, |constraint| {
        if let Some(constraint) = constraint.filter(|c| !c.is_active()) {
            constraint.activate();
        }
    });
}

impl CompositorHandler for State {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client.get_data::<ClientState>().expect("every client gets this data when it connects").compositor
    }

    fn commit(&mut self, surface: &WlSurface) {
        on_commit_buffer_handler::<State>(surface);
        self.popups.commit(surface);
        if is_sync_subsurface(surface) {
            return;
        }
        let versions = &mut self.versions;
        with_surfaces_surface_tree(surface, |surface, states| {
            let Some(data) = states.data_map.get::<RendererSurfaceStateUserData>() else { return };
            let Ok(data) = data.lock() else { return };
            let Some(buffer) = data.buffer().filter(|b| get_dmabuf(b).is_err()) else { return };
            states.data_map.insert_if_missing_threadsafe(|| Mutex::new(None::<Arc<Pixels>>));
            states
                .data_map
                .insert_if_missing_threadsafe(|| Mutex::new(None::<smithay::backend::renderer::utils::CommitCounter>));
            let seen = states.data_map.get::<Mutex<Option<smithay::backend::renderer::utils::CommitCounter>>>();
            let pixels = states.data_map.get::<Mutex<Option<Arc<Pixels>>>>();
            if let (Some(Ok(mut seen)), Some(Ok(mut pixels))) = (seen.map(Mutex::lock), pixels.map(Mutex::lock))
                && *seen != Some(data.current_commit())
            {
                *seen = Some(data.current_commit());
                *versions += 1;
                *pixels = copy_pixels(buffer, surface.id().protocol_id(), *versions).map(Arc::new);
            }
        });

        let new = self
            .xdg
            .toplevel_surfaces()
            .iter()
            .find(|w| w.wl_surface() == surface && !w.is_initial_configure_sent())
            .cloned();
        if let Some(window) = new {
            self.place_window(&window);
            return;
        }
        if let Some(PopupKind::Xdg(popup)) = self.popups.find_popup(surface)
            && !popup.is_initial_configure_sent()
        {
            let _ = popup.send_configure();
        }
        if let CursorImageStatus::Surface(cursor) = &self.cursor
            && cursor == surface
        {
            self.changed = true;
        }
        if let Some(id) = self.slot_of(surface) {
            let slot = self.slot_mut(id);
            slot.changed = Instant::now();
            slot.opened.get_or_insert_with(Instant::now);
            self.changed |= self.shown == Some(id);
        }
    }
}

impl XdgShellHandler for State {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg
    }

    fn new_toplevel(&mut self, _: ToplevelSurface) {}

    fn toplevel_destroyed(&mut self, window: ToplevelSurface) {
        for slot in self.slots.values_mut() {
            slot.windows.retain(|w| *w != window);
        }
        self.focus();
        self.changed = true;
    }

    fn new_popup(&mut self, popup: PopupSurface, positioner: PositionerState) {
        self.place_popup(&popup, positioner);
        let _ = self.popups.track_popup(PopupKind::Xdg(popup));
    }

    fn popup_destroyed(&mut self, _: PopupSurface) {
        self.changed = true;
    }

    fn reposition_request(&mut self, popup: PopupSurface, positioner: PositionerState, token: u32) {
        self.place_popup(&popup, positioner);
        popup.send_repositioned(token);
    }

    fn grab(&mut self, popup: PopupSurface, _: WlSeat, serial: Serial) {
        let popup = PopupKind::Xdg(popup);
        let Ok(root) = find_popup_root_surface(&popup) else { return };
        let seat = self.seat.clone();
        let Ok(grab) = self.popups.grab_popup(root, popup, &seat, serial) else { return };
        if let Some(keyboard) = seat.get_keyboard() {
            keyboard.set_focus(self, grab.current_grab(), serial);
            keyboard.set_grab(self, PopupKeyboardGrab::new(&grab), serial);
        }
        if let Some(mouse) = seat.get_pointer() {
            mouse.set_grab(self, PopupPointerGrab::new(&grab), serial, Focus::Keep);
        }
    }

    fn fullscreen_request(
        &mut self,
        window: ToplevelSurface,
        _: Option<smithay::reexports::wayland_server::protocol::wl_output::WlOutput>,
    ) {
        window.with_pending_state(|s| s.states.set(xdg_toplevel::State::Fullscreen));
        if window.is_initial_configure_sent() {
            window.send_configure();
        }
    }

    fn unfullscreen_request(&mut self, window: ToplevelSurface) {
        window.with_pending_state(|s| s.states.unset(xdg_toplevel::State::Fullscreen));
        window.send_pending_configure();
    }

    fn maximize_request(&mut self, window: ToplevelSurface) {
        if window.is_initial_configure_sent() {
            window.send_configure();
        }
    }
}

impl State {
    /// Keeps a menu inside the pane.
    fn place_popup(&mut self, popup: &PopupSurface, positioner: PositionerState) {
        let kind = PopupKind::Xdg(popup.clone());
        popup.with_pending_state(|state| state.positioner = positioner);
        let size = find_popup_root_surface(&kind).ok().and_then(|root| self.slot_of(&root)).and_then(|id| {
            let slot = self.slots.get(&id)?;
            Some(slot.size.to_f64().downscale(slot.menu_zoom(&kind)).to_i32_round())
        });
        // This reads the state of the popup, so it must not run while that is locked.
        let room = size.map(|size| Rectangle::new(Point::default() - get_popup_toplevel_coords(&kind), size));
        popup.with_pending_state(|state| {
            state.geometry = room.map_or(positioner.get_geometry(), |room| positioner.get_unconstrained_geometry(room));
        });
    }
}

impl XdgDecorationHandler for State {
    fn new_decoration(&mut self, window: ToplevelSurface) {
        window.with_pending_state(|s| s.decoration_mode = Some(Decoration::ServerSide));
    }

    fn request_mode(&mut self, window: ToplevelSurface, _: Decoration) {
        if window.is_initial_configure_sent() {
            window.send_configure();
        }
    }

    fn unset_mode(&mut self, _: ToplevelSurface) {}
}

impl SeatHandler for State {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<State> {
        &mut self.seats
    }

    fn focus_changed(&mut self, seat: &Seat<State>, focus: Option<&WlSurface>) {
        let client = focus.and_then(|s| self.dh.get_client(s.id()).ok());
        let seat = seat.clone();
        self.jobs.push(Box::new(move |state| set_data_device_focus(&state.dh, &seat, client)));
    }

    fn cursor_image(&mut self, _: &Seat<State>, image: CursorImageStatus) {
        self.cursor = image;
        self.changed = true;
    }
}

impl TabletSeatHandler for State {}

impl PointerConstraintsHandler for State {
    fn new_constraint(&mut self, surface: &WlSurface, mouse: &PointerHandle<State>) {
        if mouse.current_focus().as_ref() == Some(surface) {
            hold(surface, mouse);
        }
    }

    fn cursor_position_hint(&mut self, _: &WlSurface, _: &PointerHandle<State>, _: Point<f64, Logical>) {}
}

impl SelectionHandler for State {
    type SelectionUserData = String;

    fn new_selection(&mut self, target: SelectionTarget, source: Option<SelectionSource>, seat: Seat<State>) {
        if target != SelectionTarget::Clipboard {
            return;
        }
        let types = source.map(|s| s.mime_types()).unwrap_or_default();
        let Some(kind) = TEXT_TYPES.into_iter().find(|t| types.iter().any(|m| m == t)) else { return };
        let Ok((mut reader, writer)) = std::io::pipe() else { return };
        // The selection of the seat changes after this call, so the question waits.
        self.jobs.push(Box::new(move |_| {
            let _ = request_data_device_client_selection::<State>(&seat, kind.into(), writer.into());
        }));
        let copied = self.copied.clone();
        std::thread::spawn(move || {
            let mut text = String::new();
            if reader.read_to_string(&mut text).is_ok()
                && let Ok(mut copied) = copied.lock()
            {
                *copied = Some(text);
            }
        });
    }

    fn send_selection(&mut self, _: SelectionTarget, _: String, fd: OwnedFd, _: Seat<State>, text: &String) {
        let text = text.clone();
        std::thread::spawn(move || {
            use std::io::Write;
            let _ = std::fs::File::from(fd).write_all(text.as_bytes());
        });
    }
}

impl DataDeviceHandler for State {
    fn data_device_state(&self) -> &DataDeviceState {
        &self.data_device
    }
}

impl ClientDndGrabHandler for State {}
impl ServerDndGrabHandler for State {}
impl OutputHandler for State {}

impl BufferHandler for State {
    fn buffer_destroyed(&mut self, _: &WlBuffer) {}
}

impl ShmHandler for State {
    fn shm_state(&self) -> &ShmState {
        &self.shm
    }
}

impl DmabufHandler for State {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.dmabuf
    }

    fn dmabuf_imported(&mut self, _: &DmabufGlobal, _: Dmabuf, notifier: ImportNotifier) {
        let _ = notifier.successful::<State>();
    }
}

impl FractionalScaleHandler for State {
    fn new_fractional_scale(&mut self, surface: WlSurface) {
        let scale = self.slot_of(&surface).map_or(1.0, |id| self.slot_mut(id).scale);
        with_states(&surface, |states| with_fractional_scale(states, |f| f.set_preferred_scale(scale)));
    }
}

delegate_compositor!(State);
delegate_cursor_shape!(State);
delegate_data_device!(State);
delegate_dmabuf!(State);
delegate_fractional_scale!(State);
delegate_output!(State);
delegate_pointer_constraints!(State);
delegate_relative_pointer!(State);
delegate_seat!(State);
delegate_shm!(State);
delegate_viewporter!(State);
delegate_xdg_decoration!(State);
delegate_xdg_shell!(State);
