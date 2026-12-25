use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, ColorImage, Id, Key as K, Margin, Modifiers, Order, Rect, Sense, Ui, ViewportCommand, vec2};

use crate::actions::{self, Outcome};
use crate::hw::{Action, Category, Device, Snapshot, Status};
use crate::pairing::{self, Phase};
use crate::poller::{self, Cmd};
use crate::settings::Settings;
use crate::theme::parts::{self, Icon};
use crate::theme::{self, Choice, Palette, Theme, W};
use crate::views;

/// How long a plugged device keeps its "New" tag.
const NEW_FOR: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct Options {
    pub screenshot: Option<PathBuf>,
    pub theme: Option<Choice>,
    pub select: Option<String>,
    pub filter: Option<String>,
    pub theme_menu: bool,
    pub demo: bool,
    pub pair: bool,
    pub pair_with: Option<String>,
}

impl Options {
    pub fn parse(args: &[String]) -> Result<Options, String> {
        let mut o = Options::default();
        let mut it = args.iter();
        while let Some(a) = it.next() {
            let mut value = || it.next().cloned().ok_or(format!("{a} needs a value"));
            match a.as_str() {
                "--screenshot" => o.screenshot = Some(PathBuf::from(value()?)),
                "--theme" => o.theme = Some(Choice::from_key(&value()?).ok_or("unknown theme")?),
                "--select" => o.select = Some(value()?),
                "--filter" => o.filter = Some(value()?),
                "--theme-menu" => o.theme_menu = true,
                "--demo" => o.demo = true,
                "--pair" => o.pair = true,
                "--pair-with" => {
                    o.pair = true;
                    o.pair_with = Some(value()?);
                }
                _ => return Err(format!("unknown argument {a}")),
            }
        }
        Ok(o)
    }
}

struct Toast {
    ok: bool,
    title: String,
    detail: String,
    at: Instant,
}

struct Shot {
    path: PathBuf,
    samples: usize,
    frames: usize,
    requested: bool,
    image: Arc<Mutex<Option<Arc<ColorImage>>>>,
    started: Instant,
}

pub struct App {
    rx: Receiver<Snapshot>,
    cmd: Sender<Cmd>,
    out_tx: Sender<Outcome>,
    out_rx: Receiver<Outcome>,
    pub snap: Option<Snapshot>,
    pub settings: Settings,
    pub filter: String,
    pub selected: Option<String>,
    pub scroll_to_selected: bool,
    pub focus_search: bool,
    /// Actions that run now, by their busy key, with the label to show.
    pub busy: HashMap<String, &'static str>,
    /// Keys of the devices that were there on the last scan. None before the first scan.
    present: Option<HashMap<String, String>>,
    new_at: HashMap<String, Instant>,
    pub demo: bool,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    pub theme_menu: bool,
    pub bug: soroi_desktop_report::BugDialog,
    pub theme_button: Rect,
    toast: Option<Toast>,
    shot: Option<Shot>,
    select_title: Option<String>,
    /// The open "Add a Bluetooth device" window. Dropping it stops discovery.
    pub pairing: Option<pairing::Session>,
    pub pair_pin: String,
    pub pair_unnamed: bool,
    pair_with: Option<String>,
    /// A row to select once a scan lists it, like a device that was just paired.
    select_key: Option<String>,
}

pub const SEARCH_ID: &str = "manifest-search";

/// A device counts as there when it is plugged in. Paired Bluetooth devices count only while connected.
fn present(d: &Device) -> bool {
    !(d.bus == "Bluetooth" && matches!(d.status, Status::Off(_)))
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        theme::install(&cc.egui_ctx);
        let mut settings = if opts.screenshot.is_some() { Settings::default() } else { Settings::load() };
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        let tick = if opts.screenshot.is_some() && opts.demo { Duration::from_millis(50) } else { poller::TICK };
        let (rx, cmd) = poller::spawn(cc.egui_ctx.clone(), tick, opts.demo);
        let (out_tx, out_rx) = mpsc::channel();
        let shot = opts.screenshot.map(|path| Shot {
            path,
            samples: 0,
            frames: 0,
            requested: false,
            image: Arc::new(Mutex::new(None)),
            started: Instant::now(),
        });
        App {
            rx,
            cmd,
            out_tx,
            out_rx,
            snap: None,
            settings,
            filter: opts.filter.unwrap_or_default(),
            selected: None,
            scroll_to_selected: false,
            focus_search: false,
            busy: HashMap::new(),
            present: None,
            new_at: HashMap::new(),
            demo: opts.demo,
            system_palette: theme::detect_system(),
            applied: None,
            theme_menu: opts.theme_menu,
            bug: Default::default(),
            theme_button: Rect::NOTHING,
            toast: None,
            shot,
            select_title: opts.select,
            pairing: opts.pair.then(|| pairing::Session::start(cc.egui_ctx.clone(), opts.demo)),
            pair_pin: String::new(),
            pair_unnamed: false,
            pair_with: opts.pair_with,
            select_key: None,
        }
    }

    pub fn palette(&self, ctx: &egui::Context) -> Palette {
        match self.settings.theme {
            Choice::Fixed(p) => p,
            Choice::System => self.system_palette(ctx),
        }
    }

    pub fn system_palette(&self, ctx: &egui::Context) -> Palette {
        self.system_palette.unwrap_or_else(|| match ctx.system_theme() {
            Some(egui::Theme::Light) => Palette::RosePineDawn,
            _ => Palette::RosePine,
        })
    }

    pub fn system_detected(&self) -> bool {
        self.system_palette.is_some()
    }

    pub fn set_theme(&mut self, c: Choice) {
        self.settings.theme = c;
        self.settings.save();
    }

    pub fn set_crash_reports(&mut self, on: bool) {
        self.settings.crash_reports = on;
        self.settings.save();
    }

    /// The rows that match every word of the filter.
    pub fn visible(&self) -> Vec<&Device> {
        let Some(s) = &self.snap else {
            return Vec::new();
        };
        let f = self.filter.trim().to_lowercase();
        let words: Vec<&str> = f.split_whitespace().collect();
        s.devices.iter().filter(|d| words.iter().all(|w| d.search.contains(w))).collect()
    }

    pub fn selected_device(&self) -> Option<&Device> {
        let key = self.selected.as_ref()?;
        self.snap.as_ref()?.devices.iter().find(|d| &d.key == key)
    }

    pub fn select(&mut self, key: &str) {
        self.selected = Some(key.to_string());
        self.scroll_to_selected = true;
        // A link to a row the filter hides clears the filter, so the row shows.
        if !self.visible().iter().any(|d| d.key == key) {
            self.filter.clear();
        }
    }

    pub fn is_new(&self, key: &str) -> bool {
        self.new_at.get(key).is_some_and(|at| at.elapsed() < NEW_FOR)
    }

    /// The label of an action that runs on this device, if any.
    pub fn busy_for(&self, d: &Device) -> Option<&'static str> {
        if self.busy.is_empty() {
            return None;
        }
        let mut keys: Vec<String> = Vec::new();
        if let Some((_, a)) = &d.primary {
            keys.extend(a.busy_key());
        }
        if let Some(r) = &d.radio {
            keys.push(format!("rfkill{}", r.idx));
        }
        for row in d.sections.iter().flat_map(|s| &s.rows) {
            if let Some((_, a)) = &row.act {
                keys.extend(a.busy_key());
            }
        }
        keys.iter().find_map(|k| self.busy.get(k).copied())
    }

    pub fn act(&mut self, ctx: &egui::Context, action: Action) {
        if let Some(k) = action.busy_key() {
            if self.busy.contains_key(&k) {
                return;
            }
            self.busy.insert(k, action.busy_label());
        }
        actions::spawn(ctx.clone(), self.out_tx.clone(), action, self.demo);
    }

    pub fn open_pairing(&mut self, ctx: &egui::Context) {
        // macOS pairs only in its own Bluetooth settings.
        if cfg!(target_os = "macos") && !self.demo {
            let _ = std::process::Command::new("open").arg("x-apple.systempreferences:com.apple.BluetoothSettings").spawn();
            return;
        }
        if self.pairing.is_none() {
            self.pairing = Some(pairing::Session::start(ctx.clone(), self.demo));
            self.pair_pin.clear();
            self.pair_unnamed = false;
        }
    }

    /// Closes the pairing window when a device is paired, and selects that device.
    fn check_pairing(&mut self) {
        let Some(s) = &self.pairing else { return };
        let st = s.state();
        if let Some(want) = &self.pair_with
            && let Some(d) = st.nearby.iter().find(|d| d.name.to_lowercase().contains(&want.to_lowercase()))
        {
            s.pair(&d.address, &d.name);
            self.pair_with = None;
        }
        let Phase::Done { address, name, connected } = st.phase else { return };
        self.pairing = None;
        if connected {
            self.toast_ok("Paired and connected", &name);
        } else {
            self.toast_ok("Paired", &format!("{name}. Connect it when it is ready"));
        }
        self.select_key = Some(format!("bluetooth:{address}"));
        self.refresh();
    }

    pub fn refresh(&self) {
        let _ = self.cmd.send(Cmd::Refresh);
    }

    pub fn copied(&mut self, ctx: &egui::Context, what: &str) {
        ctx.copy_text(what.to_string());
        self.toast_ok("Copied", what);
    }

    pub fn toast_ok(&mut self, title: &str, detail: &str) {
        self.toast = Some(Toast { ok: true, title: title.into(), detail: detail.into(), at: Instant::now() });
    }

    fn take_samples(&mut self) {
        let mut changed = false;
        while let Ok(s) = self.rx.try_recv() {
            if let Some(p) = s.system_theme {
                self.system_palette = p;
            }
            if let Some(shot) = &mut self.shot {
                shot.samples += 1;
                if shot.requested {
                    continue;
                }
            }
            self.snap = Some(s);
            changed = true;
        }
        if !changed {
            return;
        }
        self.track_hotplug();
        let Some(s) = &self.snap else { return };
        if let Some(k) = &self.select_key
            && s.devices.iter().any(|d| &d.key == k)
        {
            self.selected = self.select_key.take();
            self.scroll_to_selected = true;
        }
        if let Some(title) = self.select_title.take() {
            let lower = title.to_lowercase();
            if let Some(d) = s.devices.iter().find(|d| d.title.to_lowercase().contains(&lower)) {
                self.selected = Some(d.key.clone());
                self.scroll_to_selected = true;
            } else {
                self.select_title = Some(title);
            }
        }
        if self.selected.as_ref().is_none_or(|k| !s.devices.iter().any(|d| &d.key == k)) {
            // A removed device takes the selection with it. The first row is the next best.
            self.selected = s.devices.iter().find(|d| d.category != Category::Processor).or(s.devices.first()).map(|d| d.key.clone());
        }
    }

    /// Marks new devices and shows a toast for plugged and removed ones.
    fn track_hotplug(&mut self) {
        let Some(s) = &self.snap else { return };
        let now: HashMap<String, String> = s.devices.iter().filter(|d| present(d)).map(|d| (d.key.clone(), d.title.clone())).collect();
        let Some(before) = self.present.replace(now.clone()) else {
            return;
        };
        let added: Vec<(&String, &String)> = now.iter().filter(|(k, _)| !before.contains_key(*k)).collect();
        let removed: Vec<&String> = before.iter().filter(|(k, _)| !now.contains_key(*k)).map(|(_, t)| t).collect();
        for (k, _) in &added {
            self.new_at.insert((*k).clone(), Instant::now());
        }
        self.new_at.retain(|k, at| now.contains_key(k) && at.elapsed() < NEW_FOR);
        let names = |v: Vec<&String>| {
            let mut v: Vec<String> = v.into_iter().cloned().collect::<HashSet<_>>().into_iter().collect();
            v.sort();
            match v.len() {
                0 => String::new(),
                1 => v[0].clone(),
                n => format!("{} and {} more", v[0], n - 1),
            }
        };
        if !added.is_empty() {
            let first = added.iter().map(|(k, _)| (*k).clone()).next();
            self.toast_ok("Connected", &names(added.iter().map(|(_, t)| *t).collect()));
            if let Some(k) = first
                && added.len() == 1
            {
                self.selected = Some(k);
                self.scroll_to_selected = true;
            }
        } else if !removed.is_empty() {
            self.toast = Some(Toast { ok: false, title: "Removed".into(), detail: names(removed), at: Instant::now() });
        }
    }

    fn take_outcomes(&mut self, ctx: &egui::Context) {
        while let Ok(o) = self.out_rx.try_recv() {
            if let Some(k) = &o.busy_key {
                self.busy.remove(k);
            }
            self.refresh();
            if o.ok && o.title.is_empty() {
                continue;
            }
            self.toast = Some(Toast { ok: o.ok, title: o.title, detail: o.detail, at: Instant::now() });
            ctx.request_repaint();
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if self.bug.is_open() {
            return;
        }
        // The pairing window handles its own keys.
        if self.pairing.is_some() {
            return;
        }
        let press = |k: K, m: Modifiers| ctx.input_mut(|i| i.consume_key(m, k));
        let search = Id::unique(SEARCH_ID);
        if ctx.memory(|m| m.has_focus(search)) {
            if press(K::Escape, Modifiers::NONE) {
                self.filter.clear();
                ctx.memory_mut(|m| m.surrender_focus(search));
            }
            if press(K::Enter, Modifiers::NONE) || press(K::ArrowDown, Modifiers::NONE) {
                ctx.memory_mut(|m| m.surrender_focus(search));
                if let Some(d) = self.visible().first() {
                    self.selected = Some(d.key.clone());
                }
            }
            return;
        }
        if ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        if press(K::Escape, Modifiers::NONE) {
            if self.theme_menu {
                self.theme_menu = false;
            } else {
                self.filter.clear();
            }
        }
        if press(K::Slash, Modifiers::NONE) || press(K::F, Modifiers::COMMAND) {
            self.focus_search = true;
        }
        if press(K::R, Modifiers::NONE) || press(K::F5, Modifiers::NONE) {
            self.refresh();
        }
        let copy = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)));
        if (copy || press(K::C, Modifiers::COMMAND))
            && let Some(d) = self.selected_device().cloned()
        {
            ctx.copy_text(d.details_text());
            self.toast_ok("Copied the details", &d.title);
        }
        if press(K::Enter, Modifiers::NONE)
            && let Some((_, a)) = self.selected_device().and_then(|d| d.primary.clone())
        {
            self.act(ctx, a);
        }
        for (k, step) in [(K::ArrowDown, 1), (K::ArrowUp, -1), (K::PageDown, 8), (K::PageUp, -8), (K::Home, -10_000), (K::End, 10_000)] {
            if press(k, Modifiers::NONE) {
                self.move_selection(step);
            }
        }
    }

    /// Moves in list order: by category, as the list shows them.
    fn move_selection(&mut self, step: isize) {
        let mut rows: Vec<&Device> = self.visible();
        rows.sort_by_key(|d| d.category);
        if rows.is_empty() {
            return;
        }
        let cur = self.selected.as_ref().and_then(|k| rows.iter().position(|d| &d.key == k));
        let next = match cur {
            None => 0,
            Some(i) => (i as isize + step).clamp(0, rows.len() as isize - 1) as usize,
        };
        self.selected = Some(rows[next].key.clone());
        self.scroll_to_selected = true;
    }

    fn show_toast(&mut self, ctx: &egui::Context, t: &Theme) {
        let Some(toast) = &self.toast else { return };
        let age = toast.at.elapsed().as_secs_f32();
        let life = if toast.ok { 3.0 } else { 6.0 };
        if age > life {
            self.toast = None;
            return;
        }
        if age < 0.12 || age > life - 0.3 {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        let enter = 1.0 - (1.0 - (age / 0.12).clamp(0.0, 1.0)).powi(3);
        let alpha = ((life - age) / 0.3).clamp(0.0, 1.0) * enter;
        let lift = 8.0 * (1.0 - enter);
        egui::Area::new(Id::unique("toast"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -28.0 + lift))
            .interactable(false)
            .show(ctx, |ui| {
                ui.set_opacity(alpha);
                ui.set_max_width(ctx.content_rect().width() - 24.0);
                parts::float_frame(t).inner_margin(Margin { left: 14, right: 16, top: 10, bottom: 10 }).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let p = ui.painter().clone();
                        let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                        let (ic, c) = if toast.ok { (Icon::Check, t.foam) } else { (Icon::X, t.love) };
                        parts::icon(&p, r.center(), ic, 15.0, c);
                        ui.label(egui::RichText::new(&toast.title).font(theme::font(W::SemiBold, 13.0)).color(t.text));
                        if !toast.detail.is_empty() {
                            let detail = egui::RichText::new(&toast.detail).font(theme::font(W::Medium, 12.0)).color(t.subtle);
                            ui.add(egui::Label::new(detail).truncate());
                        }
                    });
                });
            });
    }

    fn screenshot(&mut self, ctx: &egui::Context) {
        // A --pair-with shot waits for the pairing question.
        let waiting = self.pair_with.is_some()
            || self.pairing.as_ref().is_some_and(|s| {
                let st = s.state();
                matches!(st.phase, Phase::Pairing { .. }) && st.prompt.is_none()
            });
        let Some(shot) = &mut self.shot else { return };
        ctx.request_repaint();
        ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        shot.frames += 1;
        let need = 3;
        if !shot.requested && !waiting && shot.samples >= need && shot.frames >= 10 {
            let slot = shot.image.clone();
            ctx.request_screenshot(move |img| {
                if let Ok(mut s) = slot.lock() {
                    *s = Some(img);
                }
            });
            shot.requested = true;
        }
        let image = shot.image.lock().ok().and_then(|mut s| s.take());
        if let Some(img) = image {
            match save_png(&shot.path, &img) {
                Ok(()) => eprintln!("saved {}", shot.path.display()),
                Err(e) => eprintln!("screenshot failed: {e}"),
            }
            ctx.send_viewport_cmd(ViewportCommand::Close);
        } else if shot.started.elapsed() > Duration::from_secs(40) {
            eprintln!("screenshot timed out");
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let t = self.palette(&ctx).theme();
        if self.applied != Some(t) {
            let v = t.visuals();
            ctx.set_visuals_of(egui::Theme::Dark, v.clone());
            ctx.set_visuals_of(egui::Theme::Light, v);
            self.applied = Some(t);
        }
        crate::theme::window::title_bar(ui, &t, "Manifest");
        self.take_samples();
        self.take_outcomes(&ctx);
        self.keys(&ctx);
        self.check_pairing();
        if !self.busy.is_empty() || self.pairing.is_some() {
            ctx.request_repaint_after(Duration::from_millis(16));
        } else if !self.new_at.is_empty() {
            ctx.request_repaint_after(Duration::from_secs(1));
        }

        egui::Frame::NONE.fill(t.base).inner_margin(theme::layout::page_margin(ui)).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            views::show(ui, &t, self);
        });
        if self.theme_menu {
            views::theme_menu::show(&ctx, &t, self);
        }
        self.bug.show(&ctx, &t);
        views::pair::show(&ctx, &t, self);
        self.show_toast(&ctx, &t);
        self.screenshot(&ctx);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.applied.unwrap_or(Theme::MAIN).base.to_normalized_gamma_f32()
    }
}

fn save_png(path: &std::path::Path, img: &ColorImage) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let [w, h] = img.size;
    let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&bytes).map_err(|e| e.to_string())
}
