//! Password checks through PAM, like hyprlock and swaylock do.
//! libpam loads at run time with dlopen, so a build needs no PAM headers or link library.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr;
use std::sync::OnceLock;

use crate::password::Password;

#[derive(Debug, PartialEq)]
pub struct Outcome {
    pub ok: bool,
    /// The last error or info text PAM sent, e.g. that the account is locked after failed tries.
    pub message: Option<String>,
}

#[repr(C)]
struct PamMessage {
    msg_style: c_int,
    msg: *const c_char,
}

#[repr(C)]
struct PamResponse {
    resp: *mut c_char,
    resp_retcode: c_int,
}

type ConvFn = unsafe extern "C" fn(c_int, *mut *const PamMessage, *mut *mut PamResponse, *mut c_void) -> c_int;

#[repr(C)]
struct PamConv {
    conv: ConvFn,
    appdata_ptr: *mut c_void,
}

const PAM_SUCCESS: c_int = 0;
const PAM_BUF_ERR: c_int = 5;
#[cfg(not(target_os = "macos"))]
const PAM_CONV_ERR: c_int = 19;
/// macOS uses OpenPAM. Its error codes and credential flags differ from Linux-PAM.
#[cfg(target_os = "macos")]
const PAM_CONV_ERR: c_int = 6;
const PAM_PROMPT_ECHO_OFF: c_int = 1;
const PAM_PROMPT_ECHO_ON: c_int = 2;
const PAM_ERROR_MSG: c_int = 3;
const PAM_TEXT_INFO: c_int = 4;
#[cfg(not(target_os = "macos"))]
const PAM_REFRESH_CRED: c_int = 0x0010;
#[cfg(target_os = "macos")]
const PAM_REFRESH_CRED: c_int = 0x0008;

type StartFn = unsafe extern "C" fn(*const c_char, *const c_char, *const PamConv, *mut *mut c_void) -> c_int;
type StartConfdirFn =
    unsafe extern "C" fn(*const c_char, *const c_char, *const PamConv, *const c_char, *mut *mut c_void) -> c_int;
type HandleFn = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;

/// The libpam functions that Latch calls.
struct Pam {
    start: StartFn,
    /// Linux-PAM 1.4 and newer. Only the tests use it, to read a private config folder.
    start_confdir: Option<StartConfdirFn>,
    authenticate: HandleFn,
    setcred: HandleFn,
    end: HandleFn,
}

fn pam() -> Option<&'static Pam> {
    static PAM: OnceLock<Option<Pam>> = OnceLock::new();
    PAM.get_or_init(|| unsafe { load() }).as_ref()
}

unsafe fn load() -> Option<Pam> {
    let lib = ["libpam.so.0", "libpam.so", "/usr/lib/libpam.2.dylib"]
        .into_iter()
        .map(|n| CString::new(n).expect("no nul"))
        .map(|n| unsafe { libc::dlopen(n.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) })
        .find(|h| !h.is_null())?;
    let sym = |name: &str| {
        let name = CString::new(name).expect("no nul");
        let p = unsafe { libc::dlsym(lib, name.as_ptr()) };
        (!p.is_null()).then_some(p)
    };
    // The library stays loaded for the life of the process, so the pointers stay valid.
    unsafe {
        Some(Pam {
            start: std::mem::transmute::<*mut c_void, StartFn>(sym("pam_start")?),
            start_confdir: sym("pam_start_confdir").map(|p| std::mem::transmute::<*mut c_void, StartConfdirFn>(p)),
            authenticate: std::mem::transmute::<*mut c_void, HandleFn>(sym("pam_authenticate")?),
            setcred: std::mem::transmute::<*mut c_void, HandleFn>(sym("pam_setcred")?),
            end: std::mem::transmute::<*mut c_void, HandleFn>(sym("pam_end")?),
        })
    }
}

struct Conversation<'a> {
    password: &'a Password,
    user: &'a CStr,
    message: Option<String>,
}

pub fn current_user() -> Option<String> {
    user_name(unsafe { libc::getuid() }).or_else(|| std::env::var("USER").ok())
}

pub fn user_name(uid: u32) -> Option<String> {
    // getpwuid_r would be cleaner, but each program calls this from one thread only.
    let pw = unsafe { libc::getpwuid(uid) };
    if pw.is_null() {
        return None;
    }
    let name = unsafe { CStr::from_ptr((*pw).pw_name) };
    Some(name.to_string_lossy().into_owned())
}

/// Checks the password. It blocks for as long as PAM takes, which is seconds after a wrong one.
pub fn check(service: &str, user: &str, password: Password) -> Outcome {
    run(service, user, &password, None)
}

fn run(service: &str, user: &str, password: &Password, confdir: Option<&CStr>) -> Outcome {
    let fail = |m: &str| Outcome { ok: false, message: Some(m.into()) };
    let Some(pam) = pam() else {
        return fail("PAM is not installed, so no password can unlock");
    };
    let (Ok(service), Ok(user)) = (CString::new(service), CString::new(user)) else {
        return fail("Bad PAM service or user name");
    };
    let mut conversation = Conversation { password, user: &user, message: None };
    let conv = PamConv { conv: converse, appdata_ptr: (&raw mut conversation).cast() };
    let mut handle: *mut c_void = ptr::null_mut();
    let started = unsafe {
        match (confdir, pam.start_confdir) {
            (Some(dir), Some(start)) => start(service.as_ptr(), user.as_ptr(), &conv, dir.as_ptr(), &mut handle),
            (Some(_), None) => return fail("This PAM has no pam_start_confdir"),
            (None, _) => (pam.start)(service.as_ptr(), user.as_ptr(), &conv, &mut handle),
        }
    };
    if started != PAM_SUCCESS {
        return fail("Cannot start PAM");
    }
    let status = unsafe { (pam.authenticate)(handle, 0) };
    if status == PAM_SUCCESS {
        // Renews Kerberos tickets and similar. A failure here must not keep the screen locked.
        unsafe { (pam.setcred)(handle, PAM_REFRESH_CRED) };
    }
    unsafe { (pam.end)(handle, status) };
    Outcome { ok: status == PAM_SUCCESS, message: conversation.message }
}

/// PAM calls this to ask for the password and to show messages.
/// PAM frees the response array and its strings with free(), so they come from malloc.
unsafe extern "C" fn converse(
    count: c_int,
    messages: *mut *const PamMessage,
    responses: *mut *mut PamResponse,
    data: *mut c_void,
) -> c_int {
    if count <= 0 || messages.is_null() || responses.is_null() || data.is_null() {
        return PAM_CONV_ERR;
    }
    let conversation = unsafe { &mut *(data as *mut Conversation) };
    let count = count as usize;
    let out = unsafe { libc::calloc(count, size_of::<PamResponse>()) } as *mut PamResponse;
    if out.is_null() {
        return PAM_BUF_ERR;
    }
    for i in 0..count {
        let m = unsafe { &**messages.add(i) };
        let reply: Option<&[u8]> = match m.msg_style {
            PAM_PROMPT_ECHO_OFF => Some(conversation.password.as_str().as_bytes()),
            PAM_PROMPT_ECHO_ON => Some(conversation.user.to_bytes()),
            PAM_ERROR_MSG | PAM_TEXT_INFO => {
                if !m.msg.is_null() {
                    let text = unsafe { CStr::from_ptr(m.msg) }.to_string_lossy().trim().to_string();
                    if !text.is_empty() {
                        conversation.message = Some(text);
                    }
                }
                None
            }
            _ => None,
        };
        if let Some(bytes) = reply {
            let s = unsafe { libc::calloc(bytes.len() + 1, 1) } as *mut u8;
            if s.is_null() {
                unsafe { free_responses(out, i) };
                return PAM_BUF_ERR;
            }
            unsafe {
                ptr::copy_nonoverlapping(bytes.as_ptr(), s, bytes.len());
                (*out.add(i)).resp = s.cast();
            }
        }
    }
    unsafe { *responses = out };
    PAM_SUCCESS
}

unsafe fn free_responses(out: *mut PamResponse, filled: usize) {
    for i in 0..filled {
        let r = unsafe { (*out.add(i)).resp };
        if !r.is_null() {
            let len = unsafe { libc::strlen(r) };
            crate::password::wipe(unsafe { std::slice::from_raw_parts_mut(r.cast::<u8>(), len) });
            unsafe { libc::free(r.cast()) };
        }
    }
    unsafe { libc::free(out.cast()) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    /// A throwaway PAM config, so the tests never touch the real login stack or its failed-login count.
    /// pam_exec hands the password to a script that accepts only "hunter2".
    fn confdir(name: &str) -> (std::path::PathBuf, CString) {
        let dir = std::env::temp_dir().join(format!("latch-pam-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("check.sh");
        std::fs::write(&script, "#!/bin/sh\nread -r pw\n[ \"$pw\" = hunter2 ]\n").unwrap();
        std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        std::fs::write(
            dir.join("latch-test"),
            format!(
                "auth required pam_exec.so expose_authtok quiet {}\naccount required pam_permit.so\n",
                script.display()
            ),
        )
        .unwrap();
        let c = CString::new(dir.to_str().unwrap()).unwrap();
        (dir, c)
    }

    #[cfg(target_os = "linux")]
    fn try_password(name: &str, text: &str) -> Outcome {
        let (dir, c) = confdir(name);
        let mut p = Password::new();
        p.push(text);
        let out = run("latch-test", &current_user().unwrap(), &p, Some(&c));
        std::fs::remove_dir_all(dir).unwrap();
        out
    }

    // pam_start_confdir and pam_exec are Linux-PAM only.
    #[cfg(target_os = "linux")]
    #[test]
    fn right_password_passes() {
        assert!(try_password("ok", "hunter2").ok);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn wrong_password_fails() {
        assert!(!try_password("bad", "hunter3").ok);
    }

    #[test]
    fn finds_current_user() {
        assert!(!current_user().unwrap().is_empty());
    }
}
