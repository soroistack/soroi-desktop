//! The keyboard layout of the desktop, so the apps in the panes get the same letters.

use std::os::unix::fs::FileExt;

use wayland_client::protocol::{wl_keyboard, wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum};

#[derive(Default)]
struct Ask {
    keymap: Option<String>,
}

/// `None` outside of Wayland. The layout then comes from the `XKB_DEFAULT` variables.
pub fn of_the_desktop() -> Option<String> {
    let connection = Connection::connect_to_env().ok()?;
    let mut queue = connection.new_event_queue();
    connection.display().get_registry(&queue.handle(), ());
    let mut ask = Ask::default();
    // The seat, then its keyboard, then the layout.
    for _ in 0..3 {
        queue.roundtrip(&mut ask).ok()?;
    }
    ask.keymap
}

impl Dispatch<wl_registry::WlRegistry, ()> for Ask {
    fn event(
        _: &mut Ask,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Ask>,
    ) {
        if let wl_registry::Event::Global { name, interface, .. } = event
            && interface == "wl_seat"
        {
            registry.bind::<wl_seat::WlSeat, _, _>(name, 1, queue, ());
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for Ask {
    fn event(
        _: &mut Ask,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Ask>,
    ) {
        if let wl_seat::Event::Capabilities { capabilities: WEnum::Value(has) } = event
            && has.contains(wl_seat::Capability::Keyboard)
        {
            seat.get_keyboard(queue, ());
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for Ask {
    fn event(
        ask: &mut Ask,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Ask>,
    ) {
        if let wl_keyboard::Event::Keymap { fd, size, .. } = event {
            let mut text = vec![0; size as usize];
            if std::fs::File::from(fd).read_exact_at(&mut text, 0).is_ok() {
                // It ends with a zero byte.
                text.retain(|b| *b != 0);
                ask.keymap = String::from_utf8(text).ok();
            }
        }
    }
}
