//! libmpv, loaded at run time with dlopen. The app builds without mpv and says what to install
//! when the library is missing. Only the calls Matinee uses are bound.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::sync::{Arc, OnceLock};

const FORMAT_STRING: c_int = 1;
const FORMAT_FLAG: c_int = 3;
const FORMAT_INT64: c_int = 4;
const FORMAT_DOUBLE: c_int = 5;

const EVENT_SHUTDOWN: c_int = 1;
const EVENT_START_FILE: c_int = 6;
const EVENT_END_FILE: c_int = 7;
const EVENT_FILE_LOADED: c_int = 8;
const EVENT_VIDEO_RECONFIG: c_int = 17;
const EVENT_SEEK: c_int = 20;
const EVENT_PLAYBACK_RESTART: c_int = 21;

const RENDER_API_TYPE: c_int = 1;
const RENDER_OPENGL_INIT_PARAMS: c_int = 2;
const RENDER_OPENGL_FBO: c_int = 3;
const RENDER_FLIP_Y: c_int = 4;
const RENDER_X11_DISPLAY: c_int = 8;
const RENDER_WL_DISPLAY: c_int = 9;

#[repr(C)]
struct RawEvent {
    event_id: c_int,
    error: c_int,
    reply_userdata: u64,
    data: *mut c_void,
}

#[repr(C)]
struct RawEndFile {
    reason: c_int,
    error: c_int,
}

#[repr(C)]
struct RenderParam {
    kind: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct GlInit {
    get_proc_address: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    ctx: *mut c_void,
}

#[repr(C)]
struct Fbo {
    fbo: c_int,
    w: c_int,
    h: c_int,
    internal_format: c_int,
}

type Callback = Option<unsafe extern "C" fn(*mut c_void)>;

struct Lib {
    create: unsafe extern "C" fn() -> *mut c_void,
    initialize: unsafe extern "C" fn(*mut c_void) -> c_int,
    terminate_destroy: unsafe extern "C" fn(*mut c_void),
    set_option_string: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int,
    command: unsafe extern "C" fn(*mut c_void, *mut *const c_char) -> c_int,
    set_property: unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut c_void) -> c_int,
    get_property: unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut c_void) -> c_int,
    free: unsafe extern "C" fn(*mut c_void),
    wait_event: unsafe extern "C" fn(*mut c_void, f64) -> *mut RawEvent,
    set_wakeup_callback: unsafe extern "C" fn(*mut c_void, Callback, *mut c_void),
    error_string: unsafe extern "C" fn(c_int) -> *const c_char,
    render_create: unsafe extern "C" fn(*mut *mut c_void, *mut c_void, *mut RenderParam) -> c_int,
    render_set_update_callback: unsafe extern "C" fn(*mut c_void, Callback, *mut c_void),
    render_update: unsafe extern "C" fn(*mut c_void) -> u64,
    render_render: unsafe extern "C" fn(*mut c_void, *mut RenderParam) -> c_int,
    render_free: unsafe extern "C" fn(*mut c_void),
}

/// Where to look for libmpv. `MATINEE_LIBMPV` names a file to use instead.
fn candidates() -> Vec<String> {
    let mut v: Vec<String> = std::env::var("MATINEE_LIBMPV").into_iter().collect();
    if cfg!(target_os = "macos") {
        // Apps started from the Dock do not get Homebrew's library path.
        v.extend(
            ["libmpv.2.dylib", "/opt/homebrew/lib/libmpv.2.dylib", "/usr/local/lib/libmpv.2.dylib"].map(String::from),
        );
    } else {
        v.extend(["libmpv.so.2", "libmpv.so"].map(String::from));
    }
    v
}

pub const MISSING: &str = "Matinee plays through libmpv, and it is not installed";

// Each field of Lib names the function type, so the transmutes need no annotations of their own.
#[allow(clippy::missing_transmute_annotations)]
fn load() -> Result<Lib, String> {
    let handle = candidates().into_iter().find_map(|name| {
        let c = CString::new(name).ok()?;
        // SAFETY: dlopen takes a C string and returns null on failure.
        let h = unsafe { libc::dlopen(c.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        (!h.is_null()).then_some(h)
    });
    let Some(h) = handle else {
        return Err(MISSING.into());
    };
    macro_rules! sym {
        ($name:literal) => {{
            let c = CString::new($name).unwrap();
            // SAFETY: the symbol has the C signature of the field it is stored in.
            let p = unsafe { libc::dlsym(h, c.as_ptr()) };
            if p.is_null() {
                return Err(format!("libmpv is too old: it has no {}", $name));
            }
            unsafe { std::mem::transmute::<*mut c_void, _>(p) }
        }};
    }
    Ok(Lib {
        create: sym!("mpv_create"),
        initialize: sym!("mpv_initialize"),
        terminate_destroy: sym!("mpv_terminate_destroy"),
        set_option_string: sym!("mpv_set_option_string"),
        command: sym!("mpv_command"),
        set_property: sym!("mpv_set_property"),
        get_property: sym!("mpv_get_property"),
        free: sym!("mpv_free"),
        wait_event: sym!("mpv_wait_event"),
        set_wakeup_callback: sym!("mpv_set_wakeup_callback"),
        error_string: sym!("mpv_error_string"),
        render_create: sym!("mpv_render_context_create"),
        render_set_update_callback: sym!("mpv_render_context_set_update_callback"),
        render_update: sym!("mpv_render_context_update"),
        render_render: sym!("mpv_render_context_render"),
        render_free: sym!("mpv_render_context_free"),
    })
}

fn lib() -> Result<&'static Lib, String> {
    static LIB: OnceLock<Result<Lib, String>> = OnceLock::new();
    LIB.get_or_init(load).as_ref().map_err(Clone::clone)
}

fn cstr(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

type Wake = Box<dyn Fn() + Send + Sync>;

unsafe extern "C" fn wake(ctx: *mut c_void) {
    // SAFETY: ctx is the boxed closure the owner keeps alive while the callback is set.
    let f = unsafe { &*(ctx as *const Wake) };
    f();
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndReason {
    Eof,
    Stop,
    Error,
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Shutdown,
    StartFile,
    FileLoaded,
    EndFile { reason: EndReason, error: String },
    VideoReconfig,
    Seek,
    PlaybackRestart,
}

/// One mpv player. The client API is thread safe, so the handle may be shared.
pub struct Mpv {
    h: *mut c_void,
    lib: &'static Lib,
    wake: Option<Box<Wake>>,
}

// SAFETY: libmpv's client API may be called from any thread.
unsafe impl Send for Mpv {}
unsafe impl Sync for Mpv {}

impl Mpv {
    /// Creates a player with these options, set before `mpv_initialize`.
    pub fn new(options: &[(&str, &str)]) -> Result<Mpv, String> {
        let lib = lib()?;
        // SAFETY: plain libmpv calls on a handle we own.
        let h = unsafe { (lib.create)() };
        if h.is_null() {
            return Err("libmpv could not start".into());
        }
        let mpv = Mpv { h, lib, wake: None };
        for (k, v) in options {
            let (k, v) = (cstr(k), cstr(v));
            let r = unsafe { (lib.set_option_string)(h, k.as_ptr(), v.as_ptr()) };
            if r < 0 {
                eprintln!("matinee: mpv option {k:?}: {}", mpv.error(r));
            }
        }
        let r = unsafe { (lib.initialize)(h) };
        if r < 0 {
            return Err(format!("libmpv could not start: {}", mpv.error(r)));
        }
        Ok(mpv)
    }

    fn error(&self, code: c_int) -> String {
        // SAFETY: mpv_error_string returns a static string.
        unsafe { CStr::from_ptr((self.lib.error_string)(code)) }.to_string_lossy().into_owned()
    }

    fn check(&self, r: c_int) -> Result<(), String> {
        if r < 0 { Err(self.error(r)) } else { Ok(()) }
    }

    /// Calls `f` from mpv's thread whenever events wait. It must not call back into mpv.
    pub fn on_wakeup(&mut self, f: impl Fn() + Send + Sync + 'static) {
        let b: Box<Wake> = Box::new(Box::new(f));
        let ptr = &*b as *const Wake as *mut c_void;
        unsafe { (self.lib.set_wakeup_callback)(self.h, Some(wake), ptr) };
        self.wake = Some(b);
    }

    pub fn command(&self, args: &[&str]) -> Result<(), String> {
        let owned: Vec<CString> = args.iter().map(|a| cstr(a)).collect();
        let mut ptrs: Vec<*const c_char> = owned.iter().map(|c| c.as_ptr()).collect();
        ptrs.push(std::ptr::null());
        let r = unsafe { (self.lib.command)(self.h, ptrs.as_mut_ptr()) };
        self.check(r)
    }

    pub fn set_str(&self, name: &str, value: &str) -> Result<(), String> {
        let (n, v) = (cstr(name), cstr(value));
        let mut p = v.as_ptr();
        let r = unsafe { (self.lib.set_property)(self.h, n.as_ptr(), FORMAT_STRING, &mut p as *mut _ as *mut c_void) };
        self.check(r)
    }

    pub fn set_f64(&self, name: &str, mut value: f64) -> Result<(), String> {
        let n = cstr(name);
        let r = unsafe {
            (self.lib.set_property)(self.h, n.as_ptr(), FORMAT_DOUBLE, &mut value as *mut f64 as *mut c_void)
        };
        self.check(r)
    }

    pub fn set_flag(&self, name: &str, value: bool) -> Result<(), String> {
        let n = cstr(name);
        let mut v: c_int = value.into();
        let r =
            unsafe { (self.lib.set_property)(self.h, n.as_ptr(), FORMAT_FLAG, &mut v as *mut c_int as *mut c_void) };
        self.check(r)
    }

    pub fn f64(&self, name: &str) -> Option<f64> {
        let n = cstr(name);
        let mut v = 0f64;
        let r =
            unsafe { (self.lib.get_property)(self.h, n.as_ptr(), FORMAT_DOUBLE, &mut v as *mut f64 as *mut c_void) };
        (r >= 0).then_some(v)
    }

    pub fn i64(&self, name: &str) -> Option<i64> {
        let n = cstr(name);
        let mut v = 0i64;
        let r = unsafe { (self.lib.get_property)(self.h, n.as_ptr(), FORMAT_INT64, &mut v as *mut i64 as *mut c_void) };
        (r >= 0).then_some(v)
    }

    pub fn flag(&self, name: &str) -> Option<bool> {
        let n = cstr(name);
        let mut v: c_int = 0;
        let r =
            unsafe { (self.lib.get_property)(self.h, n.as_ptr(), FORMAT_FLAG, &mut v as *mut c_int as *mut c_void) };
        (r >= 0).then_some(v != 0)
    }

    pub fn str(&self, name: &str) -> Option<String> {
        let n = cstr(name);
        let mut p: *mut c_char = std::ptr::null_mut();
        let r = unsafe { (self.lib.get_property)(self.h, n.as_ptr(), FORMAT_STRING, &mut p as *mut _ as *mut c_void) };
        if r < 0 || p.is_null() {
            return None;
        }
        // SAFETY: mpv returned a C string we must free with mpv_free.
        let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
        unsafe { (self.lib.free)(p as *mut c_void) };
        Some(s)
    }

    /// The next waiting event, or None when there is none.
    pub fn event(&self) -> Option<Event> {
        loop {
            // SAFETY: the event stays valid until the next mpv_wait_event call.
            let e = unsafe { &*(self.lib.wait_event)(self.h, 0.0) };
            let ev = match e.event_id {
                0 => return None,
                EVENT_SHUTDOWN => Event::Shutdown,
                EVENT_START_FILE => Event::StartFile,
                EVENT_FILE_LOADED => Event::FileLoaded,
                EVENT_END_FILE => {
                    let d = unsafe { &*(e.data as *const RawEndFile) };
                    let reason = match d.reason {
                        0 => EndReason::Eof,
                        2 => EndReason::Stop,
                        4 => EndReason::Error,
                        _ => EndReason::Other,
                    };
                    let error = if d.error < 0 { self.error(d.error) } else { String::new() };
                    Event::EndFile { reason, error }
                }
                EVENT_VIDEO_RECONFIG => Event::VideoReconfig,
                EVENT_SEEK => Event::Seek,
                EVENT_PLAYBACK_RESTART => Event::PlaybackRestart,
                _ => continue,
            };
            return Some(ev);
        }
    }
}

impl Drop for Mpv {
    fn drop(&mut self) {
        unsafe {
            (self.lib.set_wakeup_callback)(self.h, None, std::ptr::null_mut());
            (self.lib.terminate_destroy)(self.h);
        }
    }
}

/// The GL function loader of the window's context.
pub type ProcAddress = Arc<dyn Fn(&CStr) -> *const c_void + Send + Sync>;

unsafe extern "C" fn proc_address(ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    // SAFETY: ctx is the boxed loader that the Render keeps alive.
    let f = unsafe { &*(ctx as *const ProcAddress) };
    f(unsafe { CStr::from_ptr(name) }) as *mut c_void
}

/// The window system display. With it, mpv can hand decoded frames from the GPU decoder straight to GL.
#[derive(Clone, Copy, Debug)]
pub enum Display {
    Wayland(usize),
    X11(usize),
    Other,
}

/// mpv's OpenGL renderer. Create, use and drop it only on the thread that owns the GL context,
/// with the context current.
pub struct Render {
    ctx: *mut c_void,
    lib: &'static Lib,
    _loader: Box<ProcAddress>,
    _update: Box<Wake>,
    // Keeps the player alive until the renderer is gone, as libmpv requires.
    _mpv: Arc<Mpv>,
}

// SAFETY: the renderer only moves between threads inside a Mutex and is used on the GL thread.
unsafe impl Send for Render {}

impl Render {
    pub fn new(
        mpv: Arc<Mpv>,
        loader: ProcAddress,
        display: Display,
        on_update: impl Fn() + Send + Sync + 'static,
    ) -> Result<Render, String> {
        let lib = mpv.lib;
        let loader = Box::new(loader);
        let mut init = GlInit { get_proc_address: proc_address, ctx: &*loader as *const ProcAddress as *mut c_void };
        let api = c"opengl";
        let mut params = vec![
            RenderParam { kind: RENDER_API_TYPE, data: api.as_ptr() as *mut c_void },
            RenderParam { kind: RENDER_OPENGL_INIT_PARAMS, data: &mut init as *mut GlInit as *mut c_void },
        ];
        match display {
            Display::Wayland(p) => params.push(RenderParam { kind: RENDER_WL_DISPLAY, data: p as *mut c_void }),
            Display::X11(p) => params.push(RenderParam { kind: RENDER_X11_DISPLAY, data: p as *mut c_void }),
            Display::Other => {}
        }
        params.push(RenderParam { kind: 0, data: std::ptr::null_mut() });
        let mut ctx = std::ptr::null_mut();
        let r = unsafe { (lib.render_create)(&mut ctx, mpv.h, params.as_mut_ptr()) };
        if r < 0 {
            return Err(format!("mpv cannot draw in this window: {}", mpv.error(r)));
        }
        let update: Box<Wake> = Box::new(Box::new(on_update));
        unsafe { (lib.render_set_update_callback)(ctx, Some(wake), &*update as *const Wake as *mut c_void) };
        Ok(Render { ctx, lib, _loader: loader, _update: update, _mpv: mpv })
    }

    /// True when mpv has a new frame to draw.
    pub fn wants_frame(&self) -> bool {
        unsafe { (self.lib.render_update)(self.ctx) & 1 != 0 }
    }

    /// Draws the current frame into the framebuffer `fbo`, `w` by `h` pixels.
    pub fn draw(&self, fbo: u32, w: i32, h: i32) {
        let mut target = Fbo { fbo: fbo as c_int, w, h, internal_format: 0 };
        let mut flip: c_int = 1;
        let mut params = [
            RenderParam { kind: RENDER_OPENGL_FBO, data: &mut target as *mut Fbo as *mut c_void },
            RenderParam { kind: RENDER_FLIP_Y, data: &mut flip as *mut c_int as *mut c_void },
            RenderParam { kind: 0, data: std::ptr::null_mut() },
        ];
        unsafe { (self.lib.render_render)(self.ctx, params.as_mut_ptr()) };
    }
}

impl Drop for Render {
    fn drop(&mut self) {
        unsafe {
            (self.lib.render_set_update_callback)(self.ctx, None, std::ptr::null_mut());
            (self.lib.render_free)(self.ctx);
        }
    }
}
