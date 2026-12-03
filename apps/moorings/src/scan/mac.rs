//! macOS has no /proc. Sockets come from `lsof`, processes from libproc and sysctl.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use super::macparse::{parse_lsof, parse_procargs};
use super::procs::Info;
use super::sockets::Socket;

/// lsof gives no socket inode, so each `(ip, port)` gets a number, and its owners are kept here
/// until `procs::owners` asks for them in the same scan.
static OWNERS: Mutex<Option<HashMap<u64, Vec<i32>>>> = Mutex::new(None);

pub fn sockets() -> Vec<Socket> {
    let text = soroi_desktop_mac::run("lsof", &["-nP", "-iTCP", "-sTCP:LISTEN", "-F", "pun"]).unwrap_or_default();
    let (socks, owners) = parse_lsof(&text);
    *OWNERS.lock().unwrap_or_else(|e| e.into_inner()) = Some(owners);
    socks
}

pub fn owners() -> HashMap<u64, Vec<i32>> {
    OWNERS.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
}

pub fn pids() -> Vec<i32> {
    // SAFETY: a null buffer asks for the count only.
    let n = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    if n <= 0 {
        return Vec::new();
    }
    let mut buf = vec![0i32; n as usize + 64];
    let bytes = (buf.len() * size_of::<i32>()) as libc::c_int;
    // SAFETY: `buf` holds `bytes` writable bytes.
    let n = unsafe { libc::proc_listallpids(buf.as_mut_ptr().cast(), bytes) };
    buf.truncate(n.max(0) as usize);
    buf.retain(|&p| p > 0);
    buf
}

/// One process, with `start` and `ticks` in the clock ticks that the Linux scanner uses.
pub fn one(pid: i32, boot: i64, hz: u64) -> Option<Info> {
    let mut all: libc::proc_taskallinfo = unsafe { std::mem::zeroed() };
    let size = size_of::<libc::proc_taskallinfo>() as libc::c_int;
    // SAFETY: `all` is a writable proc_taskallinfo of `size` bytes.
    let got = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTASKALLINFO, 0, (&raw mut all).cast(), size) };
    if got != size {
        return None;
    }
    let cpu_ns = (all.ptinfo.pti_total_user + all.ptinfo.pti_total_system) as u128 * timebase() as u128 / 1000;
    Some(Info {
        pid,
        ppid: all.pbsd.pbi_ppid as i32,
        uid: all.pbsd.pbi_uid,
        start: (all.pbsd.pbi_start_tvsec as i64 - boot).max(0) as u64 * hz,
        ticks: (cpu_ns * hz as u128 / 1_000_000_000) as u64,
        rss: all.ptinfo.pti_resident_size,
        args: args(pid),
        exe: exe(pid),
        cwd: cwd(pid),
    })
}

/// The start of a running process in ticks since boot. None when it is gone or a zombie.
pub fn live_start(pid: i32, boot: i64, hz: u64) -> Option<u64> {
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = size_of::<libc::proc_bsdinfo>() as libc::c_int;
    // SAFETY: `info` is a writable proc_bsdinfo of `size` bytes.
    let got = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
    // SZOMB is 5 in <sys/proc.h>.
    (got == size && info.pbi_status != 5).then(|| (info.pbi_start_tvsec as i64 - boot).max(0) as u64 * hz)
}

/// Mach time units per nanosecond, times 1000. Apple silicon counts CPU time in 24 MHz ticks.
#[allow(deprecated)]
fn timebase() -> u64 {
    let mut info = libc::mach_timebase_info { numer: 0, denom: 0 };
    // SAFETY: `info` is a writable mach_timebase_info.
    let ok = unsafe { libc::mach_timebase_info(&mut info) } == 0;
    if ok && info.denom != 0 { info.numer as u64 * 1000 / info.denom as u64 } else { 1000 }
}

fn exe(pid: i32) -> PathBuf {
    let mut buf = vec![0u8; 4096];
    // SAFETY: `buf` holds 4096 writable bytes.
    let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    buf.truncate(n.max(0) as usize);
    PathBuf::from(String::from_utf8_lossy(&buf).into_owned())
}

fn cwd(pid: i32) -> PathBuf {
    let mut info: libc::proc_vnodepathinfo = unsafe { std::mem::zeroed() };
    let size = size_of::<libc::proc_vnodepathinfo>() as libc::c_int;
    // SAFETY: `info` is a writable proc_vnodepathinfo of `size` bytes.
    let got = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDVNODEPATHINFO, 0, (&raw mut info).cast(), size) };
    if got != size {
        return PathBuf::new();
    }
    let raw: Vec<u8> = info.pvi_cdir.vip_path.iter().flatten().take_while(|&&c| c != 0).map(|&c| c as u8).collect();
    PathBuf::from(String::from_utf8_lossy(&raw).into_owned())
}

/// The arguments from `KERN_PROCARGS2`: argc, the exec path, padding, then argv.
fn args(pid: i32) -> Vec<String> {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    let mut size: libc::size_t = 0;
    // SAFETY: a null buffer asks for the size only.
    if unsafe { libc::sysctl(mib.as_mut_ptr(), 3, std::ptr::null_mut(), &mut size, std::ptr::null_mut(), 0) } != 0 {
        return Vec::new();
    }
    let mut buf = vec![0u8; size];
    // SAFETY: `buf` holds `size` writable bytes.
    if unsafe { libc::sysctl(mib.as_mut_ptr(), 3, buf.as_mut_ptr().cast(), &mut size, std::ptr::null_mut(), 0) } != 0 {
        return Vec::new();
    }
    buf.truncate(size);
    parse_procargs(&buf)
}

/// Unix seconds of the last boot, from `kern.boottime`.
pub fn boot_time() -> i64 {
    let mut mib = [libc::CTL_KERN, libc::KERN_BOOTTIME];
    let mut tv = libc::timeval { tv_sec: 0, tv_usec: 0 };
    let mut size = size_of::<libc::timeval>();
    // SAFETY: `tv` is a writable timeval of `size` bytes.
    let r = unsafe { libc::sysctl(mib.as_mut_ptr(), 2, (&raw mut tv).cast(), &mut size, std::ptr::null_mut(), 0) };
    if r == 0 { tv.tv_sec } else { 0 }
}

/// The user name of a uid. macOS keeps users in Directory Services, not in /etc/passwd.
pub fn user(uid: u32) -> String {
    let mut pw: libc::passwd = unsafe { std::mem::zeroed() };
    let mut out: *mut libc::passwd = std::ptr::null_mut();
    let mut buf = vec![0 as libc::c_char; 4096];
    // SAFETY: every pointer is valid for the call; `out` is null or points at `pw`.
    let r = unsafe { libc::getpwuid_r(uid, &mut pw, buf.as_mut_ptr(), buf.len(), &mut out) };
    if r != 0 || out.is_null() || pw.pw_name.is_null() {
        return uid.to_string();
    }
    // SAFETY: getpwuid_r set pw_name to a C string inside `buf`.
    unsafe { std::ffi::CStr::from_ptr(pw.pw_name) }.to_string_lossy().into_owned()
}
