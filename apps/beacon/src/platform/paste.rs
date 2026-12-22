//! Presses the paste keys in the window that gets the focus back after Beacon closes.

use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::sleep;
use std::time::Duration;

static WANTED: AtomicBool = AtomicBool::new(false);

/// The last part of a terminal's window class. Terminals paste with Ctrl+Shift+V.
const TERMINALS: [&str; 16] = [
    "tether",
    "kitty",
    "ghostty",
    "foot",
    "footclient",
    "alacritty",
    "wezterm",
    "konsole",
    "gnome-terminal",
    "gnome-terminal-server",
    "terminal",
    "ptyxis",
    "console",
    "kgx",
    "xfce4-terminal",
    "terminator",
];

/// Pastes the clipboard as soon as the Beacon window is gone.
pub fn after_close() {
    WANTED.store(true, Ordering::Relaxed);
}

/// Call it when the window is closed. Does nothing when nobody asked for a paste.
pub fn run() {
    if WANTED.load(Ordering::Relaxed)
        && let Err(e) = press()
    {
        eprintln!("beacon: copied, but cannot paste: {e}");
    }
}

fn press() -> Result<(), String> {
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
    let class = focused_class(wayland);
    if cfg!(target_os = "macos") {
        return soroi_desktop_mac::osascript(
            "tell application \"System Events\" to keystroke \"v\" using command down",
        )
        .map(|_| ())
        .map_err(|e| format!("{e}. Allow Beacon under Privacy & Security > Accessibility"));
    }
    #[cfg(target_os = "linux")]
    if wayland {
        return wayland::paste(is_terminal(&class));
    }
    let keys = if is_terminal(&class) { "ctrl+shift+v" } else { "ctrl+v" };
    match Command::new("xdotool").args(["key", "--clearmodifiers", keys]).status() {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("xdotool: {s}")),
        Err(e) => Err(format!("xdotool: {e}")),
    }
}

/// Waits until another window has the focus and returns its class. Empty when the desktop does not tell.
fn focused_class(wayland: bool) -> String {
    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() {
        for _ in 0..20 {
            sleep(Duration::from_millis(25));
            let Ok(out) = Command::new("hyprctl").args(["activewindow", "-j"]).output() else { break };
            let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
            if let Some(c) = v["class"].as_str().filter(|c| !matches!(*c, "" | "beacon")) {
                return c.to_string();
            }
        }
        return String::new();
    }
    sleep(Duration::from_millis(200));
    if wayland || cfg!(target_os = "macos") {
        return String::new();
    }
    let out = Command::new("xdotool").args(["getactivewindow", "getwindowclassname"]).output();
    out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

fn is_terminal(class: &str) -> bool {
    let class = class.to_lowercase();
    TERMINALS.contains(&class.rsplit('.').next().unwrap_or(&class))
}

#[cfg(target_os = "linux")]
mod wayland {
    use std::io::Write;
    use std::os::fd::{AsFd, FromRawFd, OwnedFd};
    use std::thread::sleep;
    use std::time::Duration;

    use wayland_client::globals::{GlobalListContents, registry_queue_init};
    use wayland_client::protocol::{wl_registry, wl_seat::WlSeat};
    use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
    use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1;
    use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1;

    /// A US keymap, so the V key is a "v" on every keyboard layout.
    const KEYMAP: &str = "xkb_keymap {
xkb_keycodes { include \"evdev+aliases(qwerty)\" };
xkb_types { include \"complete\" };
xkb_compat { include \"complete\" };
xkb_symbols { include \"pc+us+inet(evdev)\" };
};\0";

    // Key codes from linux/input-event-codes.h, and the xkb modifier bits.
    const CTRL: (u32, u32) = (29, 4);
    const SHIFT: (u32, u32) = (42, 1);
    const V: u32 = 47;

    struct State;

    impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
        fn event(
            _: &mut Self,
            _: &wl_registry::WlRegistry,
            _: wl_registry::Event,
            _: &GlobalListContents,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }
    delegate_noop!(State: ignore WlSeat);
    delegate_noop!(State: ZwpVirtualKeyboardManagerV1);
    delegate_noop!(State: ZwpVirtualKeyboardV1);

    /// An anonymous file the compositor maps to read the keymap.
    fn keymap_file() -> std::io::Result<OwnedFd> {
        // SAFETY: the name is a valid C string.
        let fd = unsafe { libc::memfd_create(c"beacon-keymap".as_ptr(), libc::MFD_CLOEXEC) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: memfd_create returned a new descriptor that nothing else owns.
        let mut f = std::fs::File::from(unsafe { OwnedFd::from_raw_fd(fd) });
        f.write_all(KEYMAP.as_bytes())?;
        Ok(f.into())
    }

    pub fn paste(shift: bool) -> Result<(), String> {
        let conn = Connection::connect_to_env().map_err(|e| e.to_string())?;
        let (globals, mut queue) = registry_queue_init::<State>(&conn).map_err(|e| e.to_string())?;
        let qh = queue.handle();
        let seat: WlSeat = globals.bind(&qh, 1..=7, ()).map_err(|e| e.to_string())?;
        let manager: ZwpVirtualKeyboardManagerV1 =
            globals.bind(&qh, 1..=1, ()).map_err(|_| "this compositor has no virtual keyboard")?;
        let kb = manager.create_virtual_keyboard(&seat, &qh, ());
        let file = keymap_file().map_err(|e| e.to_string())?;
        // 1 is WL_KEYBOARD_KEYMAP_FORMAT_XKB_V1.
        kb.keymap(1, file.as_fd(), KEYMAP.len() as u32);

        let mut time = 0;
        let mut send = |key: u32, down: bool, mods: u32| {
            time += 10;
            kb.key(time, key, down as u32);
            kb.modifiers(mods, 0, 0, 0);
            let sent = queue.roundtrip(&mut State).map(|_| ()).map_err(|e| e.to_string());
            sleep(Duration::from_millis(10));
            sent
        };
        let held: &[(u32, u32)] = if shift { &[CTRL, SHIFT] } else { &[CTRL] };
        let mut mods = 0;
        for (key, bit) in held {
            mods |= bit;
            send(*key, true, mods)?;
        }
        send(V, true, mods)?;
        send(V, false, mods)?;
        for (key, bit) in held {
            mods &= !bit;
            send(*key, false, mods)?;
        }
        kb.destroy();
        queue.roundtrip(&mut State).map(|_| ()).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::is_terminal;

    #[test]
    fn terminals_are_known_by_class() {
        for c in ["tether", "Alacritty", "com.mitchellh.ghostty", "org.wezfurlong.wezterm", "org.gnome.Console"] {
            assert!(is_terminal(c), "{c}");
        }
        for c in ["brave-browser", "soroi-dispatch", "org.gnome.TextEditor", ""] {
            assert!(!is_terminal(c), "{c}");
        }
    }
}
