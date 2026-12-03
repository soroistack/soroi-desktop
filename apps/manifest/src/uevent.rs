//! Listens for kernel uevents, so a plugged device shows at once instead of on the next tick.
#![cfg_attr(target_os = "macos", allow(dead_code, unused_imports))]

use std::sync::mpsc::Sender;

use crate::poller::Cmd;

/// Sends `Cmd::Uevent` for every device the kernel adds, removes or changes. Returns false when the
/// socket cannot open; the poller then only rescans on its timer.
#[cfg(not(target_os = "linux"))]
pub fn listen(_tx: Sender<Cmd>) -> bool {
    false
}

#[cfg(target_os = "linux")]
pub fn listen(tx: Sender<Cmd>) -> bool {
    // SAFETY: plain socket calls on a socket this function owns. The address is a zeroed sockaddr_nl.
    let fd = unsafe { libc::socket(libc::AF_NETLINK, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, libc::NETLINK_KOBJECT_UEVENT) };
    if fd < 0 {
        return false;
    }
    let mut addr: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
    addr.nl_family = libc::AF_NETLINK as u16;
    // Group 1 carries the kernel's own events. Unprivileged users may read it.
    addr.nl_groups = 1;
    let len = std::mem::size_of::<libc::sockaddr_nl>() as u32;
    if unsafe { libc::bind(fd, &addr as *const libc::sockaddr_nl as *const libc::sockaddr, len) } < 0 {
        unsafe { libc::close(fd) };
        return false;
    }
    let spawned = std::thread::Builder::new().name("uevent".into()).spawn(move || {
        let mut buf = [0u8; 8192];
        loop {
            let n = unsafe { libc::recv(fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len(), 0) };
            if n < 0 {
                let err = std::io::Error::last_os_error().raw_os_error();
                // ENOBUFS means events were lost. A rescan catches up with them.
                if err == Some(libc::EINTR) || err == Some(libc::ENOBUFS) {
                    if tx.send(Cmd::Uevent).is_err() {
                        break;
                    }
                    continue;
                }
                break;
            }
            if relevant(&buf[..n as usize]) && tx.send(Cmd::Uevent).is_err() {
                break;
            }
        }
        unsafe { libc::close(fd) };
    });
    spawned.is_ok()
}

/// Skips events that do not change the device list, like the per-second battery and thermal updates.
fn relevant(msg: &[u8]) -> bool {
    let text = String::from_utf8_lossy(msg);
    let mut action = "";
    let mut subsystem = "";
    for field in text.split('\0') {
        if let Some(a) = field.strip_prefix("ACTION=") {
            action = a;
        } else if let Some(s) = field.strip_prefix("SUBSYSTEM=") {
            subsystem = s;
        }
    }
    match action {
        "add" | "remove" | "bind" | "unbind" | "online" | "offline" => true,
        "change" => matches!(subsystem, "drm" | "block" | "rfkill" | "power_supply" | "bluetooth"),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_events() {
        assert!(relevant(b"add@/devices/x\0ACTION=add\0SUBSYSTEM=usb\0"));
        assert!(relevant(b"change@/devices/x\0ACTION=change\0SUBSYSTEM=drm\0"));
        assert!(!relevant(b"change@/devices/x\0ACTION=change\0SUBSYSTEM=thermal\0"));
    }
}
