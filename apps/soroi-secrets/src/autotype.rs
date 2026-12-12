//! Types a value into the focused window, for windows the browser extension does not cover.
//! Wayland: a virtual keyboard (zwp_virtual_keyboard_v1) with a keymap made for the text.
//! X11: xdotool reading from stdin. macOS: System Events. Never presses Enter.

use std::io::Write;
use std::process::{Command, Stdio};

use crate::ipc::Window;

/// The focused window, asked before the picker opens. Hyprland only; elsewhere it is unnamed.
pub fn active_window() -> Window {
    let empty = Window {
        address: String::new(),
        class: String::new(),
        title: String::new(),
    };
    let Ok(out) = Command::new("hyprctl")
        .args(["activewindow", "-j"])
        .stderr(Stdio::null())
        .output()
    else {
        return empty;
    };
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    Window {
        address: s("address"),
        class: s("class"),
        title: s("title"),
    }
}

/// Asks Hyprland to focus the window. Lua configs take the first form, older Hyprland the
/// second. The address comes over the socket, so only a plain hex address goes into the Lua.
pub fn focus_window(address: &str) {
    let hex = address
        .strip_prefix("0x")
        .is_some_and(|h| !h.is_empty() && h.chars().all(|c| c.is_ascii_hexdigit()));
    if !hex {
        return;
    }
    let dispatch = |arg: &str, rest: &[&str]| {
        Command::new("hyprctl")
            .arg("dispatch")
            .arg(arg)
            .args(rest)
            .stderr(Stdio::null())
            .output()
            .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "ok")
    };
    let lua = format!("hl.dsp.focus({{ window = \"address:{address}\" }})");
    if !dispatch(&lua, &[]) {
        dispatch("focuswindow", &[&format!("address:{address}")]);
    }
}

/// Browser windows get the extension's own shortcut instead of auto-type.
pub fn is_browser(w: &Window) -> bool {
    let c = w.class.to_ascii_lowercase();
    [
        "firefox",
        "chromium",
        "chrome",
        "brave",
        "vivaldi",
        "librewolf",
        "zen",
        "microsoft-edge",
        "floorp",
        "waterfox",
    ]
    .iter()
    .any(|b| c.contains(b))
}

pub fn type_text(text: &str) -> Result<(), String> {
    let text: String = text.chars().filter(|c| !c.is_control()).collect();
    if cfg!(target_os = "macos") {
        return type_macos(&text);
    }
    #[cfg(target_os = "linux")]
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        return wayland::type_text(&text);
    }
    type_xdotool(&text)
}

fn type_xdotool(text: &str) -> Result<(), String> {
    let mut child = Command::new("xdotool")
        .args(["type", "--clearmodifiers", "--delay", "12", "--file", "-"])
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("xdotool: {e}. Install xdotool to type into X11 windows"))?;
    child
        .stdin
        .take()
        .ok_or("no stdin")?
        .write_all(text.as_bytes())
        .map_err(|e| e.to_string())?;
    child.wait().map_err(|e| e.to_string())?;
    Ok(())
}

fn type_macos(text: &str) -> Result<(), String> {
    let quoted = text.replace('\\', "\\\\").replace('"', "\\\"");
    let script = format!("tell application \"System Events\" to keystroke \"{quoted}\"");
    // The script goes in on stdin, so the value never shows in the process list.
    let mut child = Command::new("osascript")
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    child
        .stdin
        .take()
        .ok_or("no stdin")?
        .write_all(script.as_bytes())
        .map_err(|e| e.to_string())?;
    let status = child.wait().map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err("System Events refused. Allow Secrets under Privacy > Accessibility".into())
    }
}

#[cfg(target_os = "linux")]
mod wayland {
    use std::io::Write;
    use std::os::fd::{AsFd, FromRawFd, OwnedFd};
    use std::time::{Duration, Instant};

    use wayland_client::globals::{GlobalListContents, registry_queue_init};
    use wayland_client::protocol::{wl_registry, wl_seat::WlSeat};
    use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
    use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1;
    use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1;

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

    /// One key per distinct character, each with that character's keysym on level 1.
    pub fn keymap(chars: &[char]) -> String {
        let mut codes = String::new();
        let mut syms = String::new();
        for (i, c) in chars.iter().enumerate() {
            codes.push_str(&format!("<K{i}> = {};\n", i + 9));
            syms.push_str(&format!("key <K{i}> {{ [ U{:04X} ] }};\n", *c as u32));
        }
        format!(
            "xkb_keymap {{\nxkb_keycodes \"secrets\" {{ minimum = 8; maximum = {}; {codes}}};\nxkb_types \"secrets\" {{ include \"complete\" }};\nxkb_compatibility \"secrets\" {{ include \"complete\" }};\nxkb_symbols \"secrets\" {{ {syms}}};\n}};\n",
            chars.len() + 9
        )
    }

    fn memfd(bytes: &[u8]) -> Result<OwnedFd, String> {
        let name = c"soroi-secrets-keymap";
        // memfd_create(2): an anonymous file the compositor maps to read the keymap.
        let fd = unsafe { libc::memfd_create(name.as_ptr(), libc::MFD_CLOEXEC) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        let mut f = std::fs::File::from(fd.try_clone().map_err(|e| e.to_string())?);
        f.write_all(bytes).map_err(|e| e.to_string())?;
        Ok(fd)
    }

    pub fn type_text(text: &str) -> Result<(), String> {
        let conn = Connection::connect_to_env().map_err(|e| format!("Wayland: {e}"))?;
        let (globals, mut queue) =
            registry_queue_init::<State>(&conn).map_err(|e| e.to_string())?;
        let qh = queue.handle();
        let seat: WlSeat = globals
            .bind(&qh, 1..=7, ())
            .map_err(|_| "no Wayland seat".to_string())?;
        let manager: ZwpVirtualKeyboardManagerV1 = globals
            .bind(&qh, 1..=1, ())
            .map_err(|_| "This compositor has no virtual keyboard for auto-type".to_string())?;
        let kb = manager.create_virtual_keyboard(&seat, &qh, ());

        let mut chars: Vec<char> = text.chars().collect();
        chars.sort();
        chars.dedup();
        let mut map = keymap(&chars).into_bytes();
        map.push(0);
        let fd = memfd(&map)?;
        // WL_KEYBOARD_KEYMAP_FORMAT_XKB_V1
        kb.keymap(1, fd.as_fd(), map.len() as u32);
        queue.roundtrip(&mut State).map_err(|e| e.to_string())?;

        let start = Instant::now();
        for c in text.chars() {
            let Ok(i) = chars.binary_search(&c) else {
                continue;
            };
            let t = start.elapsed().as_millis() as u32;
            kb.key(t, i as u32 + 1, 1);
            kb.key(t + 1, i as u32 + 1, 0);
            queue.roundtrip(&mut State).map_err(|e| e.to_string())?;
            std::thread::sleep(Duration::from_millis(6));
        }
        kb.destroy();
        queue.roundtrip(&mut State).map_err(|e| e.to_string())?;
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn keymap_names_each_char() {
            let k = super::keymap(&['a', '@', 'é']);
            assert!(k.contains("<K0> = 9;"));
            assert!(k.contains("key <K1> { [ U0040 ] };"));
            assert!(k.contains("U00E9"));
            assert!(k.contains("maximum = 12;"));
        }
    }
}
