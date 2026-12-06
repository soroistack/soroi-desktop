//! Daily unlock without the master password. After a master password unlock, the account unlock
//! key and the secret key go into the OS keyring for 14 days. Linux: the kernel user keyring,
//! which forgets them at restart and logout. macOS: the login keychain, checked against the boot
//! time. So the master password is needed after a restart and every 14 days (SPEC.md "Devices").

use serde::{Deserialize, Serialize};
use soroi_secrets_crypto::{Key, Zeroizing, b64, unb64};

pub const DAYS: u64 = 14;

pub struct Quick {
    pub auk: Key,
    pub secret_key: Zeroizing<[u8; 16]>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Payload {
    auk: String,
    secret_key: String,
    password_at: u64,
    #[serde(default)]
    boot: String,
}

impl Drop for Payload {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.auk.zeroize();
        self.secret_key.zeroize();
    }
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn name(account_id: &str) -> String {
    format!("soroi-secrets:{account_id}")
}

/// Stores the keys after a master password unlock. Errors only mean the next start asks for
/// the master password again.
pub fn put(account_id: &str, auk: &[u8; 32], secret_key: &[u8; 16]) -> Result<(), String> {
    if std::env::var_os("SOROI_SECRETS_NO_KEYRING").is_some() {
        return Ok(());
    }
    let p = Payload {
        auk: b64(auk),
        secret_key: b64(secret_key),
        password_at: now(),
        boot: os::boot_id(),
    };
    let json = Zeroizing::new(serde_json::to_string(&p).map_err(|e| e.to_string())?);
    os::put(&name(account_id), json.as_bytes(), DAYS * 86400)
}

/// The keys from the last master password unlock, when it was in this boot and less than 14 days ago.
pub fn get(account_id: &str) -> Option<Quick> {
    if std::env::var_os("SOROI_SECRETS_NO_KEYRING").is_some() {
        return None;
    }
    let raw = Zeroizing::new(os::get(&name(account_id))?);
    let p: Payload = serde_json::from_slice(&raw).ok()?;
    if now().saturating_sub(p.password_at) > DAYS * 86400 || p.boot != os::boot_id() {
        forget(account_id);
        return None;
    }
    let auk: [u8; 32] = Zeroizing::new(unb64(&p.auk).ok()?)
        .as_slice()
        .try_into()
        .ok()?;
    let sk: [u8; 16] = Zeroizing::new(unb64(&p.secret_key).ok()?)
        .as_slice()
        .try_into()
        .ok()?;
    Some(Quick {
        auk: Zeroizing::new(auk),
        secret_key: Zeroizing::new(sk),
    })
}

pub fn forget(account_id: &str) {
    os::forget(&name(account_id));
}

#[cfg(target_os = "linux")]
mod os {
    use std::ffi::CString;

    const KEY_SPEC_USER_KEYRING: libc::c_long = -4;
    const KEYCTL_SETPERM: libc::c_long = 5;
    const KEYCTL_SEARCH: libc::c_long = 10;
    const KEYCTL_READ: libc::c_long = 11;
    const KEYCTL_SET_TIMEOUT: libc::c_long = 15;
    const KEYCTL_INVALIDATE: libc::c_long = 21;
    // Possessor and user may view, read, write, search, link and set attributes. Other users get nothing.
    const PERM: libc::c_long = 0x3f3f_0000;

    pub fn boot_id() -> String {
        std::fs::read_to_string("/proc/sys/kernel/random/boot_id")
            .unwrap_or_default()
            .trim()
            .to_string()
    }

    fn search(name: &str) -> Option<libc::c_long> {
        let kind = CString::new("user").ok()?;
        let desc = CString::new(name).ok()?;
        // keyctl(2) with plain integer and string arguments.
        let id = unsafe {
            libc::syscall(
                libc::SYS_keyctl,
                KEYCTL_SEARCH,
                KEY_SPEC_USER_KEYRING,
                kind.as_ptr(),
                desc.as_ptr(),
                0,
            )
        };
        (id > 0).then_some(id)
    }

    pub fn put(name: &str, payload: &[u8], timeout_secs: u64) -> Result<(), String> {
        let kind = CString::new("user").map_err(|e| e.to_string())?;
        let desc = CString::new(name).map_err(|e| e.to_string())?;
        // add_key(2) replaces the payload of a key with the same description.
        let id = unsafe {
            libc::syscall(
                libc::SYS_add_key,
                kind.as_ptr(),
                desc.as_ptr(),
                payload.as_ptr(),
                payload.len(),
                KEY_SPEC_USER_KEYRING,
            )
        };
        if id < 0 {
            return Err(format!(
                "kernel keyring: {}",
                std::io::Error::last_os_error()
            ));
        }
        unsafe {
            libc::syscall(libc::SYS_keyctl, KEYCTL_SETPERM, id, PERM);
            libc::syscall(
                libc::SYS_keyctl,
                KEYCTL_SET_TIMEOUT,
                id,
                timeout_secs as libc::c_long,
            );
        }
        Ok(())
    }

    pub fn get(name: &str) -> Option<Vec<u8>> {
        let id = search(name)?;
        let mut buf = vec![0u8; 4096];
        let n = unsafe {
            libc::syscall(
                libc::SYS_keyctl,
                KEYCTL_READ,
                id,
                buf.as_mut_ptr(),
                buf.len(),
            )
        };
        if n <= 0 || n as usize > buf.len() {
            return None;
        }
        buf.truncate(n as usize);
        Some(buf)
    }

    pub fn forget(name: &str) {
        if let Some(id) = search(name) {
            unsafe { libc::syscall(libc::SYS_keyctl, KEYCTL_INVALIDATE, id) };
        }
    }
}

#[cfg(target_os = "macos")]
mod os {
    use std::io::Write;
    use std::process::{Command, Stdio};

    const SERVICE: &str = "dev.soroi.secrets";

    pub fn boot_id() -> String {
        Command::new("sysctl")
            .args(["-n", "kern.boottime"])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default()
    }

    /// `security -i` reads the command from stdin, so the secret never shows in the process list.
    fn security(command: &str) -> Result<String, String> {
        let mut child = Command::new("security")
            .arg("-i")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        child
            .stdin
            .take()
            .ok_or("no stdin")?
            .write_all(format!("{command}\n").as_bytes())
            .map_err(|e| e.to_string())?;
        let out = child.wait_with_output().map_err(|e| e.to_string())?;
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    }

    pub fn put(name: &str, payload: &[u8], _timeout_secs: u64) -> Result<(), String> {
        let hex = data_encoding::HEXLOWER.encode(payload);
        security(&format!(
            "add-generic-password -U -a \"{name}\" -s {SERVICE} -X {hex}"
        ))
        .map(|_| ())
    }

    pub fn get(name: &str) -> Option<Vec<u8>> {
        let out = security(&format!(
            "find-generic-password -a \"{name}\" -s {SERVICE} -w"
        ))
        .ok()?;
        let line = out
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())?
            .trim()
            .to_string();
        data_encoding::HEXLOWER
            .decode(line.as_bytes())
            .ok()
            .or_else(|| Some(line.into_bytes()))
    }

    pub fn forget(name: &str) {
        let _ = security(&format!(
            "delete-generic-password -a \"{name}\" -s {SERVICE}"
        ));
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
mod os {
    pub fn boot_id() -> String {
        String::new()
    }
    pub fn put(_: &str, _: &[u8], _: u64) -> Result<(), String> {
        Err("no OS keyring on this system".into())
    }
    pub fn get(_: &str) -> Option<Vec<u8>> {
        None
    }
    pub fn forget(_: &str) {}
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    #[test]
    fn kernel_keyring_round_trip() {
        let name = format!("soroi-secrets-test:{}", std::process::id());
        // Containers like CI often block keyctl. The app then asks for the master password.
        if let Err(e) = super::os::put(&name, b"payload", 60) {
            eprintln!("skipped: {e}");
            return;
        }
        assert_eq!(super::os::get(&name).as_deref(), Some(&b"payload"[..]));
        super::os::forget(&name);
        assert_eq!(super::os::get(&name), None);
    }
}
