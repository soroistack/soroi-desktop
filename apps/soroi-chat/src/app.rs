use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use eframe::egui::{self, Event, Frame, Key, Modifiers, Rect, Ui};

use crate::account::Account;
use crate::api::Api;
use crate::backend::{Msg, Worker};
use crate::client::{Client, Effect, View};
use crate::demo::Demo;
use crate::settings::Settings;
use crate::theme::{self, Choice, Palette, Theme};
use crate::views::{self, Action, PickFor, composer, palette, picker, settings::NewRoom, viewer};
use crate::{drafts, emoji, instance, signin, text};

#[derive(Default)]
pub struct Options {
    pub theme: Option<Choice>,
    pub demo: bool,
    pub server: Option<String>,
}

impl Options {
    pub fn parse(args: &[String]) -> Result<Options, String> {
        let mut o = Options::default();
        let mut it = args.iter();
        while let Some(a) = it.next() {
            let mut value = || it.next().cloned().ok_or(format!("{a} needs a value"));
            match a.as_str() {
                "--theme" => o.theme = Some(Choice::from_key(&value()?).ok_or("unknown theme")?),
                "--demo" => o.demo = true,
                "--server" => o.server = Some(value()?),
                _ => return Err(format!("unknown argument {a}")),
            }
        }
        Ok(o)
    }
}

/// The "Connect to Soroi" form.
pub struct Connect {
    pub server: String,
    pub pending: Option<signin::Pending>,
    pub error: Option<String>,
}

/// What floats over the window. One at a time, and Esc closes it.
pub enum Overlay {
    None,
    Palette(palette::Palette),
    Picker(picker::Picker),
    Viewer(viewer::Viewer),
    NewRoom(NewRoom),
    Delete(String),
    Settings,
    Theme(Rect),
    Shortcuts,
}

pub struct App {
    /// None until a Soroi account is connected.
    pub client: Option<Box<Client>>,
    pub connect: Connect,
    pub overlay: Overlay,
    pub settings: Settings,
    /// The sidebar is open over a narrow window.
    pub sidebar: bool,
    pub toast: Option<(String, Instant)>,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    signin_tx: Sender<signin::Event>,
    signin_rx: Receiver<signin::Event>,
    wakes: Receiver<()>,
    listening: bool,
    /// Tells the server about a sign-out.
    signing_out: Option<JoinHandle<()>>,
    pub bug: soroi_desktop_report::BugDialog,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        let ctx = &cc.egui_ctx;
        theme::install(ctx);
        // The fade at the edges of a list looks like dirt on light themes.
        ctx.global_style_mut(|s| s.spacing.scroll.fade.strength = 0.0);
        let mut settings = Settings::load();
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        if let Some(s) = opts.server.or_else(|| std::env::var("SOROI_CHAT_URL").ok()) {
            settings.server = s;
        }
        let client = if opts.demo {
            let worker = Worker::new(ctx, |out| {
                std::sync::Arc::new(Demo::new(move |s| {
                    out.send(Msg::Live(s));
                }))
            });
            Some(Box::new(Client::new(worker, None, true, settings.notifications)))
        } else {
            Account::load().map(|a| connected(ctx, a, settings.notifications))
        };
        let (signin_tx, signin_rx) = channel();
        let (wake_tx, wakes) = channel();
        if !opts.demo {
            instance::listen(ctx.clone(), wake_tx);
        }
        App {
            client,
            connect: Connect {
                server: settings.server.clone(),
                pending: None,
                error: None,
            },
            overlay: Overlay::None,
            settings,
            sidebar: false,
            toast: None,
            system_palette: theme::detect_system(),
            applied: None,
            signin_tx,
            signin_rx,
            wakes,
            listening: !opts.demo,
            signing_out: None,
            bug: Default::default(),
        }
    }

    pub fn palette(&self, ctx: &egui::Context) -> Palette {
        match self.settings.theme {
            Choice::Fixed(p) => p,
            Choice::System => self.system_palette.unwrap_or_else(|| match ctx.system_theme() {
                Some(egui::Theme::Light) => Palette::RosePineDawn,
                _ => Palette::RosePine,
            }),
        }
    }

    pub fn toast(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), Instant::now()));
    }

    /// Starts the browser sign-in.
    pub fn start_connect(&mut self, ctx: &egui::Context) {
        let c = &mut self.connect;
        let server = c.server.trim().trim_end_matches('/').to_string();
        if !(server.starts_with("https://") || server.starts_with("http://")) {
            c.error = Some("The address starts with https://".into());
            return;
        }
        c.error = None;
        match signin::start(&server, ctx.clone(), self.signin_tx.clone()) {
            Ok(p) => c.pending = Some(p),
            Err(e) => c.error = Some(e),
        }
    }

    /// Forgets the account, and the files of its chats on this computer.
    fn forget(&mut self) -> Option<Box<Client>> {
        self.overlay = Overlay::None;
        self.connect.error = None;
        let c = self.client.take().filter(|c| c.account.is_some())?;
        Account::forget();
        emoji::forget_recent();
        c.worker.cache.close();
        Some(c)
    }

    pub fn sign_out(&mut self, ctx: &egui::Context) {
        if let Some(mut c) = self.forget() {
            c.forget_drafts();
            self.signing_out = c.account.take().map(|a| signin::sign_out(a, ctx.clone(), self.signin_tx.clone()));
        }
    }

    /// The server ended the sign-in. What the person wrote stays for the next one.
    fn signed_out(&mut self) {
        if let Some(mut c) = self.forget() {
            c.save_drafts(true);
        }
        self.connect.error = Some("Your Soroi sign-in ended. Connect again to see your chats.".into());
    }

    fn take_sign_in(&mut self, ctx: &egui::Context) {
        while let Ok(ev) = self.signin_rx.try_recv() {
            if let signin::Event::NotSignedOut = ev {
                let text = "Soroi did not answer. To finish the sign-out, revoke Chat desktop on the Security page of your Soroi account.";
                match self.client {
                    Some(_) => self.toast(text),
                    None => self.connect.error = Some(text.into()),
                }
                continue;
            }
            self.connect.pending = None;
            match ev {
                signin::Event::Done(a) => {
                    if let Err(e) = a.save() {
                        eprintln!("soroi-chat: cannot save the sign-in: {e}");
                    }
                    self.connect.error = None;
                    self.settings.server = a.server.clone();
                    self.settings.save();
                    self.client = Some(connected(ctx, a, self.settings.notifications));
                    instance::focus(ctx);
                }
                signin::Event::Failed(e) => self.connect.error = Some(e),
                signin::Event::NotSignedOut => {}
            }
        }
    }

    fn take_messages(&mut self, ctx: &egui::Context) {
        let Some(c) = &mut self.client else { return };
        for e in c.take(ctx) {
            match e {
                Effect::Toast(s) => self.toast(s),
                Effect::Focus => {
                    self.overlay = Overlay::None;
                    instance::focus(ctx);
                }
                Effect::SignedOut => return self.signed_out(),
            }
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if self.bug.is_open() {
            return;
        }
        let hit = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        if !matches!(self.overlay, Overlay::None) {
            if hit(Modifiers::NONE, Key::Escape) {
                views::shell::apply(ctx, self, Action::Close);
            }
            return;
        }
        let ctrl = Modifiers::COMMAND;
        if hit(ctrl, Key::Comma) {
            return views::shell::apply(ctx, self, Action::Settings);
        }
        if hit(ctrl, Key::Slash) {
            return views::shell::apply(ctx, self, Action::Shortcuts);
        }
        let Some(c) = &mut self.client else { return };
        // The keys with Shift come first, because a shorter one matches them too.
        for (key, down) in [(Key::ArrowDown, true), (Key::ArrowUp, false)] {
            if hit(Modifiers::ALT | Modifiers::SHIFT, key) {
                c.step(down, true);
            } else if hit(Modifiers::ALT, key) {
                c.step(down, false);
            }
        }
        let current = c.key(c.thread.is_some());
        let selected = [c.room.clone(), current.clone()]
            .iter()
            .flatten()
            .any(|k| composer::has_selection(ctx, k));
        let action = if hit(ctrl | Modifiers::SHIFT, Key::A) {
            Some(Action::Activity)
        } else if !selected && hit(ctrl, Key::K) {
            Some(Action::Jump)
        } else if hit(ctrl, Key::N) {
            Some(Action::NewDirect)
        } else {
            message_key(ctx, c)
        };
        // Typing with the keyboard nowhere goes to the composer.
        let typed = ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::Text(_) | Event::Paste(_))));
        if action.is_none() && typed && c.view == View::Room && c.cursor.is_none() && ctx.memory(|m| m.focused().is_none()) {
            c.focus = current;
        }
        if let Some(a) = action {
            views::shell::apply(ctx, self, a);
        }
    }

    /// Esc goes one step back. It runs after the views, because an open list or an edit takes Esc first.
    fn escape(&mut self, ctx: &egui::Context) {
        let Some(c) = self.client.as_mut().filter(|_| matches!(self.overlay, Overlay::None)) else {
            return;
        };
        if !ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            return;
        }
        if self.sidebar {
            self.sidebar = false;
        } else if c.cursor.is_some() {
            c.cursor = None;
            c.focus = c.key(c.thread.is_some());
        } else if c.view != View::Room {
            c.view = View::Room;
            c.focus = c.key(c.thread.is_some());
        } else if c.thread.is_some() {
            c.close_thread();
        }
    }

    fn drops(&mut self, ctx: &egui::Context) {
        let paths: Vec<_> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if let Some(c) = &mut self.client
            && !paths.is_empty()
            && c.view == View::Room
            && c.can_write()
            && let (Some(room), Some(key)) = (c.room.clone(), c.key(c.thread.is_some()))
        {
            c.attach_paths(&room, &key, &paths);
        }
    }

    pub fn frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let t = self.palette(&ctx).theme();
        if self.applied != Some(t) {
            let v = t.visuals();
            ctx.set_visuals_of(egui::Theme::Dark, v.clone());
            ctx.set_visuals_of(egui::Theme::Light, v);
            self.applied = Some(t);
        }
        theme::window::title_bar(ui, &t, "Chat");
        self.keys(&ctx);
        self.drops(&ctx);
        Frame::NONE.fill(t.base).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            views::shell::show(ui, &t, self);
        });
        self.bug.show(&ctx, &t);
        self.escape(&ctx);
        if let Some(c) = &mut self.client {
            c.tick();
        }
    }
}

fn connected(ctx: &egui::Context, a: Account, notifications: bool) -> Box<Client> {
    let worker = Worker::server(Api::new(&a.server, &a.token), ctx);
    let mut c = Client::new(worker, Some(a), false, notifications);
    if let Some(path) = drafts::path() {
        c.restore(path);
    }
    Box::new(c)
}

/// The keys for the picked message.
fn message_key(ctx: &egui::Context, c: &mut Client) -> Option<Action> {
    let id = c.cursor.as_ref()?.id.clone();
    let hit = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
    if hit(Key::ArrowUp) || hit(Key::K) {
        return Some(Action::Cursor(true));
    }
    if hit(Key::ArrowDown) || hit(Key::J) {
        return Some(Action::Cursor(false));
    }
    let m = c.message(&id)?;
    if hit(Key::Enter) || hit(Key::T) {
        return Some(Action::Thread(m.parent.clone().unwrap_or(id)));
    }
    if hit(Key::R) && c.can_write() {
        let at = ctx
            .data(|d| d.get_temp(views::message::picked_rect()))
            .unwrap_or(Rect::from_center_size(ctx.content_rect().center(), egui::Vec2::ZERO));
        return Some(Action::Pick(PickFor::Message(id), at));
    }
    if hit(Key::E) {
        return Some(Action::Edit(id));
    }
    if hit(Key::C) {
        return Some(Action::Copy(id));
    }
    if (hit(Key::Delete) || hit(Key::Backspace)) && c.can_delete(m) {
        return Some(Action::Delete(id));
    }
    if hit(Key::O) {
        let images: Vec<_> = m.files.iter().filter(|f| f.is_image()).cloned().collect();
        if !images.is_empty() {
            return Some(Action::Show(images, 0));
        }
        if let Some(f) = m.files.first() {
            return Some(Action::File(f.clone(), false));
        }
        return text::first_link(&m.body).map(Action::Link);
    }
    None
}

impl eframe::App for App {
    /// Runs also while the window is hidden, so messages go out and notifications come.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(c) = &mut self.client {
            c.set_focus(ctx.input(|i| i.raw.focused));
        }
        self.take_sign_in(ctx);
        self.take_messages(ctx);
        while self.wakes.try_recv().is_ok() {
            instance::focus(ctx);
        }
        // The clock moves "Today" on, and a message that hangs shows "Sending…".
        let wait = if self.client.as_ref().is_some_and(|c| c.waits()) { 1 } else { 60 };
        let save = self.client.as_mut().and_then(|c| c.save_drafts(false));
        ctx.request_repaint_after(save.unwrap_or(Duration::from_secs(wait)));
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(c) = &mut self.client {
            c.save_drafts(true);
        }
        if let Some(t) = self.signing_out.take() {
            let _ = t.join();
        }
        if self.listening {
            instance::release();
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.applied.unwrap_or(Theme::MAIN).base.to_normalized_gamma_f32()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hidden_window_still_takes_messages() {
        let ctx = egui::Context::default();
        let opts = Options {
            demo: true,
            ..Default::default()
        };
        let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()), opts);
        let mut frame = eframe::Frame::_new_kittest();
        let start = Instant::now();
        // eframe calls only `logic` while the window is hidden.
        while !app.client.as_ref().unwrap().rooms_loaded {
            assert!(start.elapsed() < Duration::from_secs(5), "nothing came in");
            eframe::App::logic(&mut app, &ctx, &mut frame);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
