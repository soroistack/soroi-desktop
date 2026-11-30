//! Password checks through PAM, like hyprlock and swaylock do.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr;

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
const PAM_CONV_ERR: c_int = 19;
const PAM_PROMPT_ECHO_OFF: c_int = 1;
const PAM_PROMPT_ECHO_ON: c_int = 2;
const PAM_ERROR_MSG: c_int = 3;
const PAM_TEXT_INFO: c_int = 4;
const PAM_REFRESH_CRED: c_int = 0x0010;

#[link(name = "pam")]
unsafe extern "C" {
    fn pam_start(service: *const c_char, user: *const c_char, conv: *const PamConv, pamh: *mut *mut c_void) -> c_int;
    #[cfg(test)]
    fn pam_start_confdir(
        service: *const c_char,
        user: *const c_char,
        conv: *const PamConv,
        confdir: *const c_char,
        pamh: *mut *mut c_void,
    ) -> c_int;
    fn pam_authenticate(pamh: *mut c_void, flags: c_int) -> c_int;
    fn pam_setcred(pamh: *mut c_void, flags: c_int) -> c_int;
    fn pam_end(pamh: *mut c_void, status: c_int) -> c_int;
}

struct Conversation<'a> {
    password: &'a Password,
    user: &'a CStr,
    message: Option<String>,
}

pub fn current_user() -> Option<String> {
    // getpwuid_r would be cleaner, but this runs once before any thread starts.
    let pw = unsafe { libc::getpwuid(libc::getuid()) };
    if pw.is_null() {
        return std::env::var("USER").ok();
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
    let (Ok(service), Ok(user)) = (CString::new(service), CString::new(user)) else {
        return fail("Bad PAM service or user name");
    };
    let mut conversation = Conversation { password, user: &user, message: None };
    let conv = PamConv { conv: converse, appdata_ptr: (&raw mut conversation).cast() };
    let mut handle: *mut c_void = ptr::null_mut();
    let started = unsafe {
        match confdir {
            #[cfg(test)]
            Some(dir) => pam_start_confdir(service.as_ptr(), user.as_ptr(), &conv, dir.as_ptr(), &mut handle),
            #[cfg(not(test))]
            Some(_) => unreachable!(),
            None => pam_start(service.as_ptr(), user.as_ptr(), &conv, &mut handle),
        }
    };
    if started != PAM_SUCCESS {
        return fail("Cannot start PAM");
    }
    let status = unsafe { pam_authenticate(handle, 0) };
    if status == PAM_SUCCESS {
        // Renews Kerberos tickets and similar. A failure here must not keep the screen locked.
        unsafe { pam_setcred(handle, PAM_REFRESH_CRED) };
    }
    unsafe { pam_end(handle, status) };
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
    use std::path::PathBuf;

    /// A throwaway PAM config, so the tests never touch the real login stack or its failed-login count.
    /// pam_exec hands the password to a script that accepts only "hunter2".
    fn confdir(name: &str) -> (PathBuf, CString) {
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

    fn try_password(name: &str, text: &str) -> Outcome {
        let (dir, c) = confdir(name);
        let mut p = Password::new();
        p.push(text);
        let out = run("latch-test", &current_user().unwrap(), &p, Some(&c));
        std::fs::remove_dir_all(dir).unwrap();
        out
    }

    #[test]
    fn right_password_passes() {
        assert!(try_password("ok", "hunter2").ok);
    }

    #[test]
    fn wrong_password_fails() {
        assert!(!try_password("bad", "hunter3").ok);
    }

    #[test]
    fn finds_current_user() {
        assert!(!current_user().unwrap().is_empty());
    }
}
