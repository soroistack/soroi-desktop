//! The Wayland side: one layer-shell bar per output, and one xdg popup at a time for a tooltip or a
//! tray menu. Sources and a clock timer feed the model; any change redraws the bars.

use std::fmt::Write as _;
use std::os::unix::process::CommandExt;
use std::time::{Duration, SystemTime};

use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState, Region};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay_client_toolkit::reexports::calloop::{EventLoop, LoopHandle, channel};
use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::reexports::protocols::xdg::shell::client::xdg_positioner::{
    Anchor, ConstraintAdjustment, Gravity,
};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::seat::pointer::{
    BTN_LEFT, BTN_MIDDLE, BTN_RIGHT, CursorIcon, PointerEvent, PointerEventKind, PointerHandler, ThemeSpec,
    ThemedPointer,
};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor as LayerAnchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
    LayerSurfaceConfigure,
};
use smithay_client_toolkit::shell::xdg::popup::{Popup, PopupConfigure, PopupHandler};
use smithay_client_toolkit::shell::xdg::window::{Window, WindowConfigure, WindowHandler};
use smithay_client_toolkit::shell::xdg::{XdgPositioner, XdgShell};
use smithay_client_toolkit::shm::slot::SlotPool;
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{
    delegate_compositor, delegate_layer, delegate_output, delegate_pointer, delegate_registry, delegate_seat,
    delegate_shm, delegate_xdg_popup, delegate_xdg_shell, registry_handlers,
};
use wayland_client::globals::registry_queue_init;
use wayland_client::protocol::{wl_output, wl_pointer, wl_seat, wl_shm, wl_surface};
use wayland_client::{Connection, QueueHandle};

use crate::model::{Menu, Model, Update};
use crate::render::paint::to_argb;
use crate::render::popup::Row;
use crate::render::{Hit, Hover, Painter, Target};
use crate::settings::{Button, Module, Settings};
use crate::sources::{self, Refresh, audio, hypr, notify, system};
use crate::tray;

/// SKYLINE_DEBUG=1 logs outputs and updates to stderr.
fn debug() -> bool {
    std::env::var_os("SKYLINE_DEBUG").is_some()
}

const TOOLTIP_DELAY: Duration = Duration::from_millis(550);
/// Pixels of touchpad scroll that make one step.
const SCROLL_STEP: f64 = 18.0;

pub struct Options {
    /// Only these outputs. Empty means the settings decide.
    pub outputs: Vec<String>,
    /// Fixed sample data and no sources, for screenshots.
    pub demo: bool,
}

struct Bar {
    output: wl_output::WlOutput,
    name: String,
    layer: LayerSurface,
    width: u32,
    scale: i32,
    hits: Vec<Hit>,
    configured: bool,
}

enum PopupKind {
    Tooltip { target: Target, lines: Vec<String> },
    Menu { menu: Menu, rows: Vec<Row>, hover: Option<i32> },
}

struct Pop {
    kind: PopupKind,
    popup: Popup,
    output: wl_output::WlOutput,
    scale: i32,
    configured: bool,
}

struct Skyline {
    registry: RegistryState,
    outputs: OutputState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    xdg: XdgShell,
    shm: Shm,
    seats: SeatState,
    pool: SlotPool,
    qh: QueueHandle<Skyline>,
    loop_handle: LoopHandle<'static, Skyline>,
    bars: Vec<Bar>,
    pop: Option<Pop>,
    model: Model,
    settings: Settings,
    painter: Painter,
    refresh: Option<Refresh>,
    only: Vec<String>,
    pointer: Option<ThemedPointer>,
    seat: Option<wl_seat::WlSeat>,
    pointer_on: Option<wl_surface::WlSurface>,
    hover: Option<(wl_output::WlOutput, Target)>,
    hover_gen: u64,
    last_serial: u32,
    /// Where the last tray click was, so the menu that comes back opens under it.
    menu_anchor: Option<(wl_output::WlOutput, String)>,
    scroll: f64,
    ticks: u64,
    demo: bool,
    settings_changed: Option<SystemTime>,
}

pub fn run(settings: Settings, opts: Options) -> Result<(), Box<dyn std::error::Error>> {
    let conn = Connection::connect_to_env().map_err(|e| format!("no Wayland display: {e}"))?;
    let (globals, queue) = registry_queue_init(&conn)?;
    let qh = queue.handle();
    let mut event_loop: EventLoop<Skyline> = EventLoop::try_new()?;

    let compositor = CompositorState::bind(&globals, &qh)?;
    let layer_shell = LayerShell::bind(&globals, &qh).map_err(|_| "this compositor has no wlr-layer-shell")?;
    let xdg = XdgShell::bind(&globals, &qh)?;
    let shm = Shm::bind(&globals, &qh)?;
    let painter = Painter::new(&settings.palette(), settings.font.as_deref(), settings.font_size);
    let pool = SlotPool::new(4 * 2560 * painter.bar_height() as usize * 2, &shm)?;
    let (tx, rx) = channel::channel::<Update>();

    let mut model = if opts.demo { crate::demo::model() } else { Model::default() };
    let refresh = (!opts.demo).then(|| sources::start(&settings, &tx));
    if !opts.demo {
        model.battery = settings.shows(Module::Battery).then(system::battery).flatten();
        model.backlight = settings.shows(Module::Backlight).then(system::backlight).flatten();
    }
    model.clock = clock_text(&settings.clock_format);
    let only = if opts.outputs.is_empty() { settings.outputs.clone() } else { opts.outputs };

    let mut app = Skyline {
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        compositor,
        layer_shell,
        xdg,
        shm,
        seats: SeatState::new(&globals, &qh),
        pool,
        qh: qh.clone(),
        loop_handle: event_loop.handle(),
        bars: Vec::new(),
        pop: None,
        model,
        settings,
        painter,
        refresh,
        only,
        pointer: None,
        seat: None,
        pointer_on: None,
        hover: None,
        hover_gen: 0,
        last_serial: 0,
        menu_anchor: None,
        scroll: 0.0,
        ticks: 0,
        demo: opts.demo,
        settings_changed: settings_mtime(),
    };

    WaylandSource::new(conn, queue).insert(event_loop.handle()).map_err(|e| e.to_string())?;
    let demo = opts.demo;
    event_loop
        .handle()
        .insert_source(rx, |event, _, app| {
            if let channel::Event::Msg(u) = event {
                app.update(u);
            }
        })
        .map_err(|e| e.to_string())?;
    event_loop
        .handle()
        .insert_source(Timer::from_duration(until_next_second()), move |_, _, app| {
            app.tick(demo);
            TimeoutAction::ToDuration(until_next_second())
        })
        .map_err(|e| e.to_string())?;

    // Make sure the tray thread drops its senders before exit, and the bar keeps running.
    drop(tx);
    loop {
        event_loop.dispatch(None, &mut app)?;
    }
}

fn settings_mtime() -> Option<SystemTime> {
    crate::settings::path().and_then(|p| std::fs::metadata(p).ok()).and_then(|m| m.modified().ok())
}

fn until_next_second() -> Duration {
    let ms = chrono::Local::now().timestamp_subsec_millis().min(999);
    Duration::from_millis((1000 - ms) as u64 + 3)
}

/// A bad format string in the settings falls back to hours and minutes instead of a panic.
pub fn clock_text(fmt: &str) -> String {
    let now = chrono::Local::now();
    let mut s = String::new();
    if write!(s, "{}", now.format(fmt)).is_err() {
        s = now.format("%H:%M").to_string();
    }
    s
}

impl Skyline {
    fn wants(&self, name: &str) -> bool {
        self.only.is_empty() || self.only.iter().any(|o| o == name)
    }

    fn add_bar(&mut self, output: wl_output::WlOutput) {
        let Some(info) = self.outputs.info(&output) else { return };
        let name = info.name.clone().unwrap_or_default();
        if !self.wants(&name) || self.bars.iter().any(|b| b.output == output) {
            return;
        }
        let name = if self.demo { crate::demo::OUTPUT.to_string() } else { name };
        let surface = self.compositor.create_surface(&self.qh);
        let layer =
            self.layer_shell.create_layer_surface(&self.qh, surface, Layer::Top, Some("skyline"), Some(&output));
        let edge = if self.settings.bottom { LayerAnchor::BOTTOM } else { LayerAnchor::TOP };
        layer.set_anchor(edge | LayerAnchor::LEFT | LayerAnchor::RIGHT);
        let h = self.painter.bar_height();
        layer.set_size(0, h);
        layer.set_exclusive_zone(h as i32);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.commit();
        let scale = info.scale_factor.max(1);
        if debug() {
            eprintln!("skyline: bar on {name} at scale {scale}");
        }
        self.bars.push(Bar { output, name, layer, width: 0, scale, hits: Vec::new(), configured: false });
    }

    fn bar_of(&self, surface: &wl_surface::WlSurface) -> Option<usize> {
        self.bars.iter().position(|b| b.layer.wl_surface() == surface)
    }

    fn draw_bar(&mut self, i: usize) {
        let b = &self.bars[i];
        if !b.configured || b.width == 0 {
            return;
        }
        let hover = Hover(self.hover.as_ref().filter(|(o, _)| *o == b.output).map(|(_, t)| t.clone()));
        let (pm, hits) = self.painter.bar(&self.model, &self.settings, &b.name, b.width, b.scale as f32, &hover);
        let (w, h) = (pm.width() as i32, pm.height() as i32);
        let Ok((buffer, canvas)) = self.pool.create_buffer(w, h, w * 4, wl_shm::Format::Argb8888) else {
            eprintln!("skyline: cannot allocate a {w}x{h} buffer");
            return;
        };
        to_argb(pm.data(), canvas);
        let surface = b.layer.wl_surface();
        surface.set_buffer_scale(b.scale);
        if buffer.attach_to(surface).is_err() {
            return;
        }
        surface.damage_buffer(0, 0, w, h);
        surface.commit();
        self.bars[i].hits = hits;
    }

    fn redraw(&mut self) {
        for i in 0..self.bars.len() {
            self.draw_bar(i);
        }
    }

    fn update(&mut self, u: Update) {
        if debug() {
            match &u {
                Update::Hypr(h) => eprintln!(
                    "skyline: hypr {} workspaces, monitors {:?}",
                    h.workspaces.len(),
                    h.monitors.iter().map(|m| &m.name).collect::<Vec<_>>()
                ),
                Update::Tray(t) => eprintln!("skyline: tray {} items", t.len()),
                Update::Menu(m) => eprintln!("skyline: menu for {} with {} entries", m.item, m.entries.len()),
                _ => {}
            }
        }
        match u {
            Update::Menu(menu) => self.open_menu(menu),
            other => {
                let before = self.model.clone();
                self.model.apply(other);
                if self.model != before {
                    self.redraw();
                    self.refresh_tooltip();
                }
            }
        }
    }

    fn tick(&mut self, demo: bool) {
        self.ticks += 1;
        self.reload_settings();
        let before = self.model.clone();
        self.model.clock = clock_text(&self.settings.clock_format);
        if !demo {
            if self.settings.shows(Module::Backlight) {
                self.model.backlight = system::backlight();
            }
            if self.ticks.is_multiple_of(5) && self.settings.shows(Module::Battery) {
                self.model.battery = system::battery();
            }
        }
        if self.model != before {
            self.redraw();
            if matches!(&self.pop, Some(Pop { kind: PopupKind::Tooltip { .. }, .. })) {
                self.refresh_tooltip();
            }
        }
    }

    /// Applies a changed settings file. Look keys change in place. Layout keys restart the bar, because
    /// the data sources and the outputs were chosen from the old layout.
    fn reload_settings(&mut self) {
        let changed = settings_mtime();
        if changed == self.settings_changed {
            return;
        }
        self.settings_changed = changed;
        let new = Settings::load();
        let s = &self.settings;
        if (new.bottom, &new.outputs, &new.left, &new.center, &new.right)
            != (s.bottom, &s.outputs, &s.left, &s.center, &s.right)
        {
            let exe = std::env::current_exe().unwrap_or_else(|_| "skyline".into());
            let err = std::process::Command::new(exe).args(std::env::args_os().skip(1)).exec();
            eprintln!("skyline: cannot restart for the new settings: {err}");
            return;
        }
        self.painter = Painter::new(&new.palette(), new.font.as_deref(), new.font_size);
        self.model.clock = clock_text(&new.clock_format);
        self.settings = new;
        self.pop = None;
        let h = self.painter.bar_height();
        for b in &self.bars {
            b.layer.set_size(0, h);
            b.layer.set_exclusive_zone(h as i32);
            b.layer.commit();
        }
        self.redraw();
    }

    fn target_at(&self, bar: usize, x: f64) -> Option<Target> {
        let x = x as f32;
        self.bars[bar].hits.iter().find(|h| x >= h.x0 && x < h.x1).map(|h| h.target.clone())
    }

    fn hit_center(&self, bar: usize, target: &Target) -> Option<f32> {
        self.bars[bar].hits.iter().find(|h| &h.target == target).map(|h| (h.x0 + h.x1) / 2.0)
    }

    fn set_hover(&mut self, bar: Option<usize>, x: f64) {
        let new = bar.and_then(|b| Some((self.bars[b].output.clone(), self.target_at(b, x)?)));
        if new == self.hover {
            return;
        }
        let tooltip_open = matches!(&self.pop, Some(Pop { kind: PopupKind::Tooltip { .. }, .. }));
        self.hover = new;
        self.hover_gen += 1;
        if tooltip_open {
            self.pop = None;
        }
        self.redraw();
        if self.hover.is_some() && self.pop.is_none() {
            let generation = self.hover_gen;
            let _ = self.loop_handle.insert_source(Timer::from_duration(TOOLTIP_DELAY), move |_, _, app| {
                if app.hover_gen == generation && app.pop.is_none() {
                    app.open_tooltip();
                }
                TimeoutAction::Drop
            });
        }
    }

    fn open_tooltip(&mut self) {
        let Some((output, target)) = self.hover.clone() else { return };
        let Some(lines) = crate::format::tooltip(&self.model, &target) else { return };
        let Some(bar) = self.bars.iter().position(|b| b.output == output) else { return };
        let Some(x) = self.hit_center(bar, &target) else { return };
        let size = self.painter.tooltip_size(&lines);
        self.open_popup(bar, x, size, PopupKind::Tooltip { target, lines }, false);
    }

    /// Keeps an open tooltip in step with the model. A new size needs a new popup.
    fn refresh_tooltip(&mut self) {
        let Some(Pop { kind: PopupKind::Tooltip { target, lines }, .. }) = &self.pop else { return };
        let new = crate::format::tooltip(&self.model, target);
        if new.as_ref() == Some(lines) {
            return;
        }
        let same_size = new.as_ref().map(|n| self.painter.tooltip_size(n)) == Some(self.painter.tooltip_size(lines));
        match new {
            Some(n) if same_size => {
                if let Some(Pop { kind: PopupKind::Tooltip { lines, .. }, .. }) = &mut self.pop {
                    *lines = n;
                }
                self.draw_popup();
            }
            _ => {
                self.pop = None;
                self.open_tooltip();
            }
        }
    }

    fn open_menu(&mut self, menu: Menu) {
        let Some((output, key)) = self.menu_anchor.take() else { return };
        if key != menu.item {
            return;
        }
        let Some(bar) = self.bars.iter().position(|b| b.output == output) else { return };
        let Some(x) = self.hit_center(bar, &Target::Tray(key)) else { return };
        let (size, rows) = self.painter.menu_layout(&menu);
        self.pop = None;
        self.open_popup(bar, x, size, PopupKind::Menu { menu, rows, hover: None }, true);
    }

    fn open_popup(&mut self, bar: usize, x: f32, size: (u32, u32), kind: PopupKind, grab: bool) {
        let Ok(pos) = XdgPositioner::new(&self.xdg) else { return };
        pos.set_size(size.0 as i32, size.1 as i32);
        let (top, h) = self.painter.pill_span();
        pos.set_anchor_rect(x.round() as i32, top, 1, h);
        if self.settings.bottom {
            pos.set_anchor(Anchor::Top);
            pos.set_gravity(Gravity::Top);
            pos.set_offset(0, -top);
        } else {
            pos.set_anchor(Anchor::Bottom);
            pos.set_gravity(Gravity::Bottom);
            pos.set_offset(0, top);
        }
        pos.set_constraint_adjustment(ConstraintAdjustment::SlideX | ConstraintAdjustment::FlipY);
        let surface = self.compositor.create_surface(&self.qh);
        let Ok(popup) = Popup::from_surface(None, &pos, &self.qh, surface, &self.xdg) else { return };
        self.bars[bar].layer.get_popup(popup.xdg_popup());
        if !grab && let Ok(region) = Region::new(&self.compositor) {
            // Tooltips let the pointer through, so they never steal hover from the bar.
            popup.wl_surface().set_input_region(Some(region.wl_region()));
        }
        if grab && let Some(seat) = &self.seat {
            popup.xdg_popup().grab(seat, self.last_serial);
        }
        popup.wl_surface().commit();
        let scale = self.bars[bar].scale;
        self.pop = Some(Pop { kind, popup, output: self.bars[bar].output.clone(), scale, configured: false });
    }

    fn draw_popup(&mut self) {
        let Some(p) = &self.pop else { return };
        if !p.configured {
            return;
        }
        let s = p.scale as f32;
        let pm = match &p.kind {
            PopupKind::Tooltip { lines, .. } => self.painter.tooltip(lines, s),
            PopupKind::Menu { menu, hover, .. } => self.painter.menu(menu, *hover, s),
        };
        let (w, h) = (pm.width() as i32, pm.height() as i32);
        let Ok((buffer, canvas)) = self.pool.create_buffer(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
        to_argb(pm.data(), canvas);
        let surface = p.popup.wl_surface();
        surface.set_buffer_scale(p.scale);
        if buffer.attach_to(surface).is_err() {
            return;
        }
        surface.damage_buffer(0, 0, w, h);
        surface.commit();
    }

    fn on_popup(&self, surface: &wl_surface::WlSurface) -> bool {
        self.pop.as_ref().is_some_and(|p| p.popup.wl_surface() == surface)
    }

    fn menu_row_at(&self, y: f64) -> Option<i32> {
        let Some(Pop { kind: PopupKind::Menu { rows, .. }, .. }) = &self.pop else { return None };
        let y = y as f32;
        rows.iter().find(|r| y >= r.y0 && y < r.y1 && r.enabled).map(|r| r.id)
    }

    fn click(&mut self, bar: usize, x: f64, button: u32) {
        let Some(target) = self.target_at(bar, x) else { return };
        let b = match button {
            BTN_LEFT => Button::Left,
            BTN_RIGHT => Button::Right,
            BTN_MIDDLE => Button::Middle,
            _ => return,
        };
        if matches!(&self.pop, Some(Pop { kind: PopupKind::Tooltip { .. }, .. })) {
            self.pop = None;
        }
        self.hover_gen += 1;
        match target {
            Target::Workspace(id) => {
                if b == Button::Left {
                    hypr::focus_workspace(id);
                }
            }
            Target::Tray(key) => {
                self.menu_anchor = Some((self.bars[bar].output.clone(), key.clone()));
                tray::send(match b {
                    Button::Left => tray::Action::Activate(key),
                    Button::Middle => tray::Action::Secondary(key),
                    Button::Right => tray::Action::Menu(key),
                });
            }
            Target::Module(m) => self.module_click(m, b),
        }
    }

    fn module_click(&mut self, m: Module, b: Button) {
        if let Some(cmd) = self.settings.command(m, b) {
            let done: Option<Box<dyn FnOnce() + Send>> = match (m, &self.refresh) {
                (Module::Updates, Some(r)) => {
                    let tx = r.updates.clone();
                    Some(Box::new(move || {
                        let _ = tx.send(());
                    }))
                }
                (Module::Clock | Module::Calendar, Some(r)) => {
                    let tx = r.agenda.clone();
                    Some(Box::new(move || {
                        let _ = tx.send(());
                    }))
                }
                _ => None,
            };
            sources::run_shell(&cmd, done);
            return;
        }
        match (m, b) {
            (Module::Network, Button::Left) => {
                self.model.show_speed = !self.model.show_speed;
                self.redraw();
            }
            (Module::Battery, Button::Left) => {
                self.model.show_time = !self.model.show_time;
                self.redraw();
            }
            (Module::Volume, Button::Left) => audio::toggle_mute(),
            (Module::Notifications, Button::Left) => notify::toggle_pause(),
            _ => {}
        }
    }

    /// One scroll step: positive is down, like Wayland's axis.
    fn scroll_step(&mut self, bar: usize, x: f64, steps: i32, horizontal: bool) {
        let Some(target) = self.target_at(bar, x) else { return };
        match target {
            Target::Tray(key) => tray::send(tray::Action::Scroll(key, steps, horizontal)),
            Target::Module(Module::Volume) if !horizontal => audio::change(-steps * 5),
            Target::Module(Module::Backlight) if !horizontal => {
                let arg = format!("{}%{}", steps.unsigned_abs(), if steps < 0 { "+" } else { "-" });
                sources::spawn_quiet("brightnessctl", &["set", &arg]);
                let _ = self.loop_handle.insert_source(Timer::from_duration(Duration::from_millis(80)), |_, _, app| {
                    let now = system::backlight();
                    if now != app.model.backlight {
                        app.model.backlight = now;
                        app.redraw();
                        app.refresh_tooltip();
                    }
                    TimeoutAction::Drop
                });
            }
            Target::Workspace(_) | Target::Module(Module::Workspaces) => hypr::step_workspace(steps.signum()),
            _ => {}
        }
    }
}

impl LayerShellHandler for Skyline {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        self.bars.retain(|b| &b.layer != layer);
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        let Some(i) = self.bars.iter().position(|b| &b.layer == layer) else { return };
        let b = &mut self.bars[i];
        b.width = configure.new_size.0.max(1);
        b.configured = true;
        self.draw_bar(i);
    }
}

impl PopupHandler for Skyline {
    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, popup: &Popup, _: PopupConfigure) {
        if let Some(p) = &mut self.pop
            && p.popup.wl_surface() == popup.wl_surface()
        {
            p.configured = true;
            self.draw_popup();
        }
    }

    fn done(&mut self, _: &Connection, _: &QueueHandle<Self>, popup: &Popup) {
        if self.pop.as_ref().is_some_and(|p| p.popup.wl_surface() == popup.wl_surface()) {
            self.pop = None;
        }
    }
}

impl CompositorHandler for Skyline {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        factor: i32,
    ) {
        if let Some(i) = self.bar_of(surface)
            && factor > 0
            && self.bars[i].scale != factor
        {
            self.bars[i].scale = factor;
            self.draw_bar(i);
        }
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}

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

impl OutputHandler for Skyline {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        self.add_bar(output);
    }

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        let Some(info) = self.outputs.info(&output) else { return };
        match self.bars.iter().position(|b| b.output == output) {
            Some(i) => {
                let scale = info.scale_factor.max(1);
                if self.bars[i].scale != scale {
                    self.bars[i].scale = scale;
                    self.draw_bar(i);
                }
            }
            None => self.add_bar(output),
        }
    }

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        if self.pop.as_ref().is_some_and(|p| p.output == output) {
            self.pop = None;
        }
        self.bars.retain(|b| b.output != output);
    }
}

impl SeatHandler for Skyline {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer && self.pointer.is_none() {
            let surface = self.compositor.create_surface(qh);
            self.pointer =
                self.seats.get_pointer_with_theme(qh, &seat, self.shm.wl_shm(), surface, ThemeSpec::default()).ok();
            self.seat = Some(seat);
        }
    }

    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat, capability: Capability) {
        if capability == Capability::Pointer
            && let Some(p) = self.pointer.take()
        {
            p.pointer().release();
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl PointerHandler for Skyline {
    fn pointer_frame(
        &mut self,
        conn: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        for e in events {
            let on_popup = self.on_popup(&e.surface);
            let bar = self.bar_of(&e.surface);
            match e.kind {
                PointerEventKind::Enter { serial } => {
                    self.last_serial = serial;
                    if let Some(p) = &self.pointer {
                        let _ = p.set_cursor(conn, CursorIcon::Default);
                    }
                    self.pointer_on = Some(e.surface.clone());
                    if bar.is_some() {
                        self.set_hover(bar, e.position.0);
                    }
                }
                PointerEventKind::Leave { .. } => {
                    self.pointer_on = None;
                    if bar.is_some() {
                        self.set_hover(None, 0.0);
                    }
                    if on_popup && let Some(Pop { kind: PopupKind::Menu { hover, .. }, .. }) = &mut self.pop {
                        *hover = None;
                        self.draw_popup();
                    }
                }
                PointerEventKind::Motion { .. } => {
                    if on_popup {
                        let row = self.menu_row_at(e.position.1);
                        if let Some(Pop { kind: PopupKind::Menu { hover, .. }, .. }) = &mut self.pop
                            && *hover != row
                        {
                            *hover = row;
                            self.draw_popup();
                        }
                    } else if bar.is_some() {
                        self.set_hover(bar, e.position.0);
                    }
                }
                PointerEventKind::Press { button, serial, .. } => {
                    self.last_serial = serial;
                    if on_popup {
                        let row = self.menu_row_at(e.position.1);
                        if let (Some(id), Some(Pop { kind: PopupKind::Menu { menu, .. }, .. })) = (row, &self.pop) {
                            tray::send(tray::Action::MenuClick(menu.item.clone(), id));
                            self.pop = None;
                        }
                    } else if let Some(b) = bar {
                        self.click(b, e.position.0, button);
                    }
                }
                PointerEventKind::Axis { horizontal, vertical, .. } => {
                    let Some(b) = bar else { continue };
                    let (axis, is_h) = if vertical.absolute != 0.0 || vertical.value120 != 0 {
                        (vertical, false)
                    } else {
                        (horizontal, true)
                    };
                    let steps = if axis.value120 != 0 {
                        self.scroll = 0.0;
                        axis.value120 / 120
                    } else {
                        self.scroll += axis.absolute;
                        let n = (self.scroll / SCROLL_STEP).trunc() as i32;
                        self.scroll -= n as f64 * SCROLL_STEP;
                        n
                    };
                    let steps = if steps == 0 && axis.discrete != 0 { axis.discrete } else { steps };
                    if steps != 0 {
                        self.scroll_step(b, e.position.0, steps, is_h);
                    }
                }
                PointerEventKind::Release { .. } => {}
            }
        }
    }
}

/// xdg-shell dispatch needs this. Skyline opens no windows, only popups.
impl WindowHandler for Skyline {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {}

    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window, _: WindowConfigure, _: u32) {}
}

impl ShmHandler for Skyline {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for Skyline {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

delegate_compositor!(Skyline);
delegate_output!(Skyline);
delegate_shm!(Skyline);
delegate_seat!(Skyline);
delegate_pointer!(Skyline);
delegate_layer!(Skyline);
delegate_xdg_shell!(Skyline);
delegate_xdg_popup!(Skyline);
delegate_registry!(Skyline);
