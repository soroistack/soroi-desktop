//! `backdrop --daemon` on Linux: draws the wallpaper on the background layer of every screen, plays
//! the change effects and keeps the image in step with the clock. It needs wlr-layer-shell.

pub mod frame;

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::Local;
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::calloop::generic::Generic;
use smithay_client_toolkit::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay_client_toolkit::reexports::calloop::{
    EventLoop, Interest, LoopHandle, Mode as IoMode, PostAction, channel,
};
use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::reexports::protocols::wp::viewporter::client::{
    wp_viewport::WpViewport, wp_viewporter::WpViewporter,
};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
    LayerSurfaceConfigure,
};
use smithay_client_toolkit::shm::slot::SlotPool;
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{
    delegate_compositor, delegate_layer, delegate_output, delegate_registry, delegate_shm,
    registry_handlers,
};
use wayland_client::globals::registry_queue_init;
use wayland_client::protocol::{wl_output, wl_shm, wl_surface};
use wayland_client::{Connection, QueueHandle, delegate_noop};

use self::frame::Frame;
use crate::backend::{self, Effect};
use crate::ipc::{self, Request};
use crate::settings::Settings;
use crate::{builtin, rotation};

/// The timed rotation changes images with a slow fade.
const ROTATION_EFFECT: Effect = Effect::Fade;

struct Anim {
    from: Arc<Frame>,
    to: Arc<Frame>,
    effect: Effect,
    start: Instant,
}

struct Screen {
    output: wl_output::WlOutput,
    name: String,
    layer: LayerSurface,
    viewport: Option<WpViewport>,
    /// The surface size in points, from the last configure.
    logical: (u32, u32),
    /// The buffer size in pixels, 0 until the first configure.
    size: (u32, u32),
    /// Pixels per point.
    scale: f32,
    shown: Option<(PathBuf, Arc<Frame>)>,
    anim: Option<Anim>,
}

/// An image a worker thread scaled for one screen.
struct Loaded {
    output: wl_output::WlOutput,
    path: PathBuf,
    effect: Effect,
    frame: Result<Frame, String>,
}

struct Wall {
    registry: RegistryState,
    outputs: OutputState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    shm: Shm,
    pool: SlotPool,
    viewporter: Option<WpViewporter>,
    qh: QueueHandle<Wall>,
    screens: Vec<Screen>,
    /// The image that should show on every screen.
    want: Option<PathBuf>,
    loaded: channel::Sender<Loaded>,
    last_error: String,
}

pub fn run() -> Result<(), String> {
    let Some(_lock) = rotation::take_lock() else {
        eprintln!("backdrop: the daemon already runs");
        return Ok(());
    };
    let conn = Connection::connect_to_env().map_err(|e| format!("no Wayland display: {e}"))?;
    let (globals, queue) = registry_queue_init(&conn).map_err(|e| e.to_string())?;
    let qh = queue.handle();
    let mut event_loop: EventLoop<Wall> = EventLoop::try_new().map_err(|e| e.to_string())?;
    let compositor = CompositorState::bind(&globals, &qh).map_err(|e| e.to_string())?;
    let layer_shell = LayerShell::bind(&globals, &qh)
        .map_err(|_| "this compositor has no wlr-layer-shell, so Backdrop cannot draw here")?;
    let shm = Shm::bind(&globals, &qh).map_err(|e| e.to_string())?;
    let viewporter = globals.bind::<WpViewporter, _, _>(&qh, 1..=1, ()).ok();
    let pool = SlotPool::new(3840 * 2160 * 4, &shm).map_err(|e| e.to_string())?;
    let (loaded, loaded_rx) = channel::channel::<Loaded>();

    let socket = ipc::socket_path();
    // The lock above proves no other daemon owns the socket, so an old file is stale.
    let _ = std::fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket)
        .map_err(|e| format!("cannot listen on {}: {e}", socket.display()))?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;

    let mut wall = Wall {
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        compositor,
        layer_shell,
        shm,
        pool,
        viewporter,
        qh,
        screens: Vec::new(),
        want: None,
        loaded,
        last_error: String::new(),
    };
    let handle: LoopHandle<'static, Wall> = event_loop.handle();
    WaylandSource::new(conn, queue)
        .insert(handle.clone())
        .map_err(|e| e.to_string())?;
    handle
        .insert_source(loaded_rx, |event, _, wall| {
            if let channel::Event::Msg(l) = event {
                wall.on_loaded(l);
            }
        })
        .map_err(|e| e.to_string())?;
    handle
        .insert_source(
            Generic::new(listener, Interest::READ, IoMode::Level),
            |_, listener, wall| {
                while let Ok((stream, _)) = listener.accept() {
                    wall.serve(stream);
                }
                Ok(PostAction::Continue)
            },
        )
        .map_err(|e| e.to_string())?;
    handle
        .insert_source(Timer::immediate(), |_, _, wall| {
            TimeoutAction::ToDuration(wall.tick())
        })
        .map_err(|e| e.to_string())?;
    loop {
        event_loop
            .dispatch(None, &mut wall)
            .map_err(|e| e.to_string())?;
    }
}

impl Wall {
    /// Shows the planned image when it changed. Returns when to check again: one second after the
    /// next change, and at least every 30 seconds, which also covers suspend and resume.
    fn tick(&mut self) -> Duration {
        let now = Local::now();
        let s = Settings::load();
        match rotation::plan(&s, now) {
            Ok(p) => {
                if self.want.as_ref() != Some(&p.image) {
                    let effect = if self.want.is_none() {
                        Effect::None
                    } else {
                        ROTATION_EFFECT
                    };
                    if let Err(e) = self.show(p.image.clone(), effect) {
                        self.report(e);
                    }
                }
                p.next
                    .and_then(|n| (n - now).to_std().ok())
                    .map(|d| d + Duration::from_secs(1))
                    .unwrap_or(Duration::MAX)
                    .min(Duration::from_secs(30))
            }
            Err(e) => {
                self.report(e);
                Duration::from_secs(30)
            }
        }
    }

    /// Prints an error once, not on every check.
    fn report(&mut self, e: String) {
        if self.last_error != e {
            eprintln!("backdrop: {e}");
            self.last_error = e;
        }
    }

    fn serve(&mut self, stream: UnixStream) {
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
        let mut line = String::new();
        if BufReader::new(&stream).read_line(&mut line).is_err() {
            return;
        }
        let answer = match ipc::parse(&line) {
            Some(Request::Show(effect, path)) => match self.show(path, effect) {
                Ok(()) => "ok\n\n".to_string(),
                Err(e) => format!("err {e}\n\n"),
            },
            Some(Request::Query) => {
                let mut out = String::new();
                for s in &self.screens {
                    let path = s.shown.as_ref().map(|(p, _)| p).or(self.want.as_ref());
                    if let Some(p) = path {
                        out.push_str(&format!("{} {}\n", s.name, p.display()));
                    }
                }
                out + "\n"
            }
            None => "err unknown request\n\n".to_string(),
        };
        let _ = (&stream).write_all(answer.as_bytes());
    }

    /// Starts loading `path` for every screen. The effect plays once a screen's copy is ready.
    fn show(&mut self, path: PathBuf, effect: Effect) -> Result<(), String> {
        builtin::ensure(&path)?;
        if !path.is_file() {
            return Err(format!("{} is not a file", path.display()));
        }
        self.want = Some(path.clone());
        for i in 0..self.screens.len() {
            self.load(i, effect);
        }
        let s = Settings::load();
        if let Some(link) = &s.link
            && let Err(e) = backend::relink(link, &path)
        {
            self.report(format!("cannot update {}: {e}", link.display()));
        }
        Ok(())
    }

    fn load(&self, i: usize, effect: Effect) {
        let (Some(path), s) = (self.want.clone(), &self.screens[i]) else {
            return;
        };
        let (w, h) = s.size;
        if w == 0 || h == 0 {
            return;
        }
        let output = s.output.clone();
        let tx = self.loaded.clone();
        std::thread::spawn(move || {
            let frame = frame::load(&path, w, h);
            let _ = tx.send(Loaded {
                output,
                path,
                effect,
                frame,
            });
        });
    }

    fn on_loaded(&mut self, l: Loaded) {
        // A newer request wins over a load that finished late.
        if self.want.as_ref() != Some(&l.path) {
            return;
        }
        let Some(i) = self.screens.iter().position(|s| s.output == l.output) else {
            return;
        };
        let frame = match l.frame {
            Ok(f) => Arc::new(f),
            Err(e) => {
                self.report(e);
                return;
            }
        };
        let s = &mut self.screens[i];
        if (frame.width, frame.height) != s.size {
            return;
        }
        let from = s
            .anim
            .take()
            .map(|a| a.to)
            .or_else(|| s.shown.as_ref().map(|(_, f)| f.clone()));
        s.anim = match from {
            Some(from) if l.effect != Effect::None && from.width == frame.width => Some(Anim {
                from,
                to: frame.clone(),
                effect: l.effect,
                start: Instant::now(),
            }),
            _ => None,
        };
        s.shown = Some((l.path, frame));
        self.draw(i);
    }

    /// Draws the screen once. During an effect it asks for the next frame.
    fn draw(&mut self, i: usize) {
        let s = &mut self.screens[i];
        let Some((_, shown)) = &s.shown else {
            return;
        };
        let (w, h) = s.size;
        if (shown.width, shown.height) != (w, h) {
            return;
        }
        let Ok((buffer, canvas)) =
            self.pool
                .create_buffer(w as i32, h as i32, w as i32 * 4, wl_shm::Format::Xrgb8888)
        else {
            eprintln!("backdrop: cannot allocate a {w}x{h} buffer");
            return;
        };
        let mut more = false;
        match &s.anim {
            Some(a) => {
                let k = a.start.elapsed().as_secs_f32() / frame::duration(a.effect);
                frame::mix(canvas, &a.from, &a.to, a.effect, frame::ease(k), s.scale);
                more = k < 1.0;
            }
            None => canvas.copy_from_slice(&shown.pixels),
        }
        if !more {
            s.anim = None;
        }
        let surface = s.layer.wl_surface();
        if buffer.attach_to(surface).is_err() {
            return;
        }
        surface.damage_buffer(0, 0, w as i32, h as i32);
        if more {
            surface.frame(&self.qh, surface.clone());
        }
        surface.commit();
    }

    fn add_screen(&mut self, output: wl_output::WlOutput) {
        if self.screens.iter().any(|s| s.output == output) {
            return;
        }
        let name = self
            .outputs
            .info(&output)
            .and_then(|i| i.name)
            .unwrap_or_default();
        let surface = self.compositor.create_surface(&self.qh);
        let viewport = self
            .viewporter
            .as_ref()
            .map(|v| v.get_viewport(&surface, &self.qh, ()));
        let layer = self.layer_shell.create_layer_surface(
            &self.qh,
            surface,
            Layer::Background,
            Some("backdrop"),
            Some(&output),
        );
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.set_size(0, 0);
        // An empty input region lets clicks reach the desktop below.
        if let Ok(region) = smithay_client_toolkit::compositor::Region::new(&self.compositor) {
            layer
                .wl_surface()
                .set_input_region(Some(region.wl_region()));
        }
        layer.commit();
        self.screens.push(Screen {
            output,
            name,
            layer,
            viewport,
            logical: (0, 0),
            size: (0, 0),
            scale: 1.0,
            shown: None,
            anim: None,
        });
    }

    /// The buffer size for a surface of `logical` points on `output`: the screen's real pixels
    /// with a viewport, so fractional scales stay sharp. Without one, the whole-number scale.
    fn buffer_size(&self, i: usize, logical: (u32, u32)) -> ((u32, u32), i32) {
        let info = self.outputs.info(&self.screens[i].output);
        let int_scale = info.as_ref().map_or(1, |i| i.scale_factor.max(1));
        if self.screens[i].viewport.is_some()
            && let Some(info) = &info
            && let Some(mode) = info.modes.iter().find(|m| m.current)
        {
            let (mw, mh) = (mode.dimensions.0 as u32, mode.dimensions.1 as u32);
            // A turned screen reports its mode in the panel's own direction.
            let turned = (mw > mh) != (logical.0 > logical.1);
            let px = if turned { (mh, mw) } else { (mw, mh) };
            return (px, 1);
        }
        let s = int_scale as u32;
        ((logical.0 * s, logical.1 * s), int_scale)
    }
}

impl LayerShellHandler for Wall {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        self.screens.retain(|s| &s.layer != layer);
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        let Some(i) = self.screens.iter().position(|s| &s.layer == layer) else {
            return;
        };
        let logical = (configure.new_size.0.max(1), configure.new_size.1.max(1));
        self.screens[i].logical = logical;
        self.resize(i);
    }
}

impl Wall {
    /// Sets the buffer size from the surface size and the screen mode. A new size loads the image
    /// again, without an effect.
    fn resize(&mut self, i: usize) {
        let logical = self.screens[i].logical;
        if logical.0 == 0 {
            return;
        }
        let (size, buffer_scale) = self.buffer_size(i, logical);
        let s = &mut self.screens[i];
        let surface = s.layer.wl_surface().clone();
        match &s.viewport {
            Some(v) => v.set_destination(logical.0 as i32, logical.1 as i32),
            None => surface.set_buffer_scale(buffer_scale),
        }
        s.scale = size.0 as f32 / logical.0 as f32;
        if s.size != size {
            s.size = size;
            s.anim = None;
            s.shown = None;
            self.load(i, Effect::None);
        } else {
            self.draw(i);
        }
    }
}

impl CompositorHandler for Wall {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: i32,
    ) {
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }

    fn frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        _: u32,
    ) {
        if let Some(i) = self
            .screens
            .iter()
            .position(|s| s.layer.wl_surface() == surface)
            && self.screens[i].anim.is_some()
        {
            self.draw(i);
        }
    }

    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for Wall {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        self.add_screen(output);
    }

    fn update_output(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        match self.screens.iter().position(|s| s.output == output) {
            Some(i) => self.resize(i),
            None => self.add_screen(output),
        }
    }

    fn output_destroyed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        for s in self.screens.iter().filter(|s| s.output == output) {
            if let Some(v) = &s.viewport {
                v.destroy();
            }
        }
        self.screens.retain(|s| s.output != output);
    }
}

impl ShmHandler for Wall {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for Wall {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState];
}

delegate_compositor!(Wall);
delegate_output!(Wall);
delegate_shm!(Wall);
delegate_layer!(Wall);
delegate_registry!(Wall);
delegate_noop!(Wall: ignore WpViewporter);
delegate_noop!(Wall: ignore WpViewport);
