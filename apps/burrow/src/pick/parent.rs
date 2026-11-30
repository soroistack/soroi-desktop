//! Attaches the picker to the window of the app that asked, so the desktop floats it over that window.

use std::ptr::NonNull;

use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use wayland_client::backend::{Backend, ObjectId};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry::WlRegistry, wl_surface::WlSurface};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, delegate_noop};
use wayland_protocols::xdg::foreign::zv2::client::{zxdg_imported_v2::ZxdgImportedV2, zxdg_importer_v2::ZxdgImporterV2};

struct State;

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(_: &mut Self, _: &WlRegistry, _: <WlRegistry as Proxy>::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}
delegate_noop!(State: ZxdgImporterV2);
delegate_noop!(State: ignore ZxdgImportedV2);

/// Keeps the link to the parent window. The link ends when this drops.
pub struct Parent {
    _imported: ZxdgImportedV2,
    _conn: Connection,
}

/// `handle` is the parent window as the portal names it, `wayland:<token>`. Other handles get no parent.
pub fn attach(cc: &eframe::CreationContext<'_>, handle: &str) -> Option<Parent> {
    let token = handle.strip_prefix("wayland:")?;
    let (RawDisplayHandle::Wayland(d), RawWindowHandle::Wayland(w)) = (cc.display_handle().ok()?.as_raw(), cc.window_handle().ok()?.as_raw()) else {
        return None;
    };
    link(d.display, w.surface, token)
}

fn link(display: NonNull<std::ffi::c_void>, surface: NonNull<std::ffi::c_void>, token: &str) -> Option<Parent> {
    // SAFETY: winit owns both for the life of the window, and the parent drops with the app before it.
    let conn = Connection::from_backend(unsafe { Backend::from_foreign_display(display.as_ptr().cast()) });
    let id = unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.as_ptr().cast()) }.ok()?;
    let surface = WlSurface::from_id(&conn, id).ok()?;
    let (globals, queue) = registry_queue_init::<State>(&conn).ok()?;
    let qh = queue.handle();
    let importer: ZxdgImporterV2 = globals.bind(&qh, 1..=1, ()).ok()?;
    let imported = importer.import_toplevel(token.to_string(), &qh, ());
    imported.set_parent_of(&surface);
    conn.flush().ok()?;
    Some(Parent { _imported: imported, _conn: conn })
}
