//! A Hyprland focus grab: the window keeps the focus until a click outside it.

use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use wayland_client::backend::{Backend, ObjectId};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry::WlRegistry, wl_surface::WlSurface};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, delegate_noop};

use protocol::hyprland_focus_grab_manager_v1::HyprlandFocusGrabManagerV1;
use protocol::hyprland_focus_grab_v1::{Event, HyprlandFocusGrabV1};

#[allow(clippy::all, non_upper_case_globals, non_camel_case_types, unused)]
mod protocol {
    use wayland_client;
    use wayland_client::protocol::*;

    pub mod __interfaces {
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocol/hyprland-focus-grab-v1.xml");
    }
    use self::__interfaces::*;

    wayland_scanner::generate_client_code!("protocol/hyprland-focus-grab-v1.xml");
}

#[derive(Default)]
struct State {
    ended: bool,
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<HyprlandFocusGrabV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &HyprlandFocusGrabV1,
        event: Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Event::Cleared = event;
        state.ended = true;
    }
}
delegate_noop!(State: HyprlandFocusGrabManagerV1);

pub struct Grab {
    grab: Option<HyprlandFocusGrabV1>,
    manager: HyprlandFocusGrabManagerV1,
    surface: WlSurface,
    queue: EventQueue<State>,
    state: State,
    conn: Connection,
}

impl Grab {
    /// None on X11 and on a compositor without this protocol.
    pub fn new(frame: &eframe::Frame) -> Option<Grab> {
        let (RawDisplayHandle::Wayland(d), RawWindowHandle::Wayland(w)) = (
            frame.display_handle().ok()?.as_raw(),
            frame.window_handle().ok()?.as_raw(),
        ) else {
            return None;
        };
        // SAFETY: winit owns both for the life of the window, and the grab drops with the app before it.
        let conn = Connection::from_backend(unsafe {
            Backend::from_foreign_display(d.display.as_ptr().cast())
        });
        let id = unsafe { ObjectId::from_ptr(WlSurface::interface(), w.surface.as_ptr().cast()) }
            .ok()?;
        let surface = WlSurface::from_id(&conn, id).ok()?;
        let (globals, queue) = registry_queue_init::<State>(&conn).ok()?;
        let manager = globals.bind(&queue.handle(), 1..=1, ()).ok()?;
        Some(Grab {
            grab: None,
            manager,
            surface,
            queue,
            state: State::default(),
            conn,
        })
    }

    pub fn hold(&mut self) {
        if self.grab.is_some() {
            return;
        }
        let grab = self.manager.create_grab(&self.queue.handle(), ());
        grab.add_surface(&self.surface);
        grab.commit();
        let _ = self.conn.flush();
        self.grab = Some(grab);
    }

    pub fn release(&mut self) {
        if let Some(grab) = self.grab.take() {
            grab.destroy();
            let _ = self.conn.flush();
        }
    }

    /// winit reads the socket, and the click or the focus change that ends the grab also draws a frame.
    pub fn ended(&mut self) -> bool {
        let _ = self.queue.dispatch_pending(&mut self.state);
        self.state.ended
    }
}
