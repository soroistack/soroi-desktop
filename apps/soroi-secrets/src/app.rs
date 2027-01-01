use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use eframe::egui::{self, Ui, ViewportCommand};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::backup;
use crate::cloud::{Cloud, Connection};
use crate::connect::Link;
use crate::generate::{self, Recipe};
use crate::ipc::{self, Ask, Pending};
use crate::model::{ItemData, Kind};
use crate::requests;
use crate::settings::Settings;
use crate::store::Store;
use crate::theme::{self, Choice, Palette, Theme};
use crate::vault::{NewAccount, Session};
use crate::views;

#[derive(Default)]
pub struct Options {
    pub theme: Option<Choice>,
    pub demo: bool,
    /// Started for a request from the browser, `run` or the fill shortcut. The window shows only
    /// the request and the app quits when it is answered.
    pub serve: bool,
    pub settings: bool,
}

impl Options {
    pub fn parse(args: &[String]) -> Result<Options, String> {
        let mut o = Options::default();
        let mut it = args.iter();
        while let Some(a) = it.next() {
            match a.as_str() {
                "--theme" => {
                    o.theme = Some(
                        Choice::from_key(it.next().ok_or("--theme needs a value")?)
                            .ok_or("unknown theme")?,
                    )
                }
                "--demo" => o.demo = true,
                "--serve" => o.serve = true,
                "--settings" => o.settings = true,
                _ => return Err(format!("unknown argument {a}")),
            }
        }
        Ok(o)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    All,
    Kind(Kind),
    Trash,
}

pub enum Gate {
    Welcome,
    Create {
        password: String,
        repeat: String,
    },
    Restore {
        file: String,
        password: String,
        secret: String,
    },
    Lock {
        password: String,
        use_password: bool,
    },
    Recover {
        secret: String,
        code: String,
        password: String,
        repeat: String,
    },
    /// Work that needs the vault closed for a moment, like the first upload to Soroi.
    Busy(String),
    /// The codes to save after create or restore. `restored` means the old recovery code is gone.
    Kit {
        kit: Option<NewAccount>,
        saved: Option<PathBuf>,
        confirmed: bool,
    },
}

pub struct Draft {
    pub id: Option<String>,
    pub data: ItemData,
    pub urls: String,
    pub reveal: bool,
}

pub enum Done {
    Session(Session),
    Created(Session, NewAccount),
    /// Connected to Soroi, or tried to. `kit` holds new codes when the account changed id.
    Linked {
        session: Session,
        conn: Option<Connection>,
        kit: Option<NewAccount>,
        error: Option<String>,
    },
    Failed(String),
}

pub struct Toast {
    pub ok: bool,
    pub text: String,
    pub at: Instant,
}

/// A request on screen, with what the person has typed into it so far.
pub struct Req {
    pub ask: Ask,
    pub reply: Option<Sender<Value>>,
    pub search: String,
    pub selected: usize,
    pub name: String,
    pub username: String,
    pub password: Zeroizing<String>,
    pub reveal: bool,
    /// An existing item to update instead of a new one.
    pub target: Option<String>,
    pub recipe: Recipe,
    pub saving: bool,
    /// The passkey window picked its first target.
    pub prepared: bool,
    pub always: bool,
    pub error: Option<String>,
    pub unlock: String,
    pub opened: Instant,
}

impl Req {
    pub fn new(p: Pending) -> Req {
        let (name, username, password, saving) = match &p.ask {
            Ask::Save {
                origin,
                username,
                password,
                ..
            } => (host(origin), username.clone(), password.clone(), true),
            Ask::Generate {
                origin, username, ..
            } => (
                host(origin),
                username.clone(),
                generate::password(Recipe::default()).to_string(),
                true,
            ),
            Ask::PasskeyCreate { rp_id, rp_name, .. } => (
                if rp_name.is_empty() {
                    rp_id.clone()
                } else {
                    rp_name.clone()
                },
                String::new(),
                String::new(),
                false,
            ),
            _ => (String::new(), String::new(), String::new(), false),
        };
        Req {
            ask: p.ask,
            reply: Some(p.reply),
            search: String::new(),
            selected: 0,
            name,
            username,
            password: Zeroizing::new(password),
            reveal: false,
            target: None,
            recipe: Recipe::default(),
            saving,
            prepared: false,
            always: false,
            error: None,
            unlock: String::new(),
            opened: Instant::now(),
        }
    }

    pub fn answer(&mut self, v: Value) {
        if let Some(r) = self.reply.take() {
            let _ = r.send(v);
        }
    }
}

impl Drop for Req {
    fn drop(&mut self) {
        self.answer(ipc::cancelled());
    }
}

pub fn host(origin: &str) -> String {
    origin
        .split_once("://")
        .map_or(origin, |(_, h)| h)
        .to_string()
}

/// Text to type once the request window is gone, so it goes to the window that asked.
pub type TypeLater = Arc<Mutex<Option<(String, Zeroizing<String>)>>>;

pub struct App {
    pub settings: Settings,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    pub demo: bool,
    pub serve: bool,
    pub store: Store,
    pub session: Option<Session>,
    pub gate: Gate,
    pub work: Option<Receiver<Done>>,
    pub filter: Filter,
    pub search: String,
    pub selected: Option<String>,
    pub draft: Option<Draft>,
    pub revealed: Vec<String>,
    pub history: bool,
    pub show_settings: bool,
    pub bug: soroi_desktop_report::BugDialog,
    pub change_pw: (String, String, String),
    pub toast: Option<Toast>,
    requests_rx: Receiver<Pending>,
    pub queue: VecDeque<Req>,
    pub type_later: TypeLater,
    last_active: Instant,
    clipboard: Option<arboard::Clipboard>,
    clear_at: Option<(Instant, Zeroizing<String>)>,
    last_backup_check: Option<Instant>,
    pub main_shown: bool,
    pub listening: Result<(), String>,
    pub cloud: Cloud,
    pub link: Link,
    pub signing_out: Option<JoinHandle<bool>>,
    /// The connect step to show again when the work for it fails.
    pub link_retry: Option<Link>,
    pub relay: crate::relay::Relay,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        opts: Options,
        listener: Option<std::os::unix::net::UnixListener>,
        first: Option<Pending>,
        type_later: TypeLater,
    ) -> App {
        theme::install(&cc.egui_ctx);
        let mut settings = Settings::load();
        if let Some(t) = opts.theme {
            settings.theme = t;
        }
        let (tx, rx) = mpsc::channel();
        let store = Store::open();
        let listening = match listener {
            Some(l) => Ok(l),
            None if opts.demo => Err("demo".to_string()),
            None => ipc::bind(),
        }
        .map(|l| ipc::listen(l, cc.egui_ctx.clone(), tx.clone()));
        if let Err(e) = &listening
            && !opts.demo
        {
            eprintln!("soroi-secrets: {e}");
        }
        let mut app = App {
            settings,
            system_palette: theme::detect_system(),
            applied: None,
            demo: opts.demo,
            serve: opts.serve,
            gate: Gate::Welcome,
            store,
            session: None,
            work: None,
            filter: Filter::All,
            search: String::new(),
            selected: None,
            draft: None,
            revealed: vec![],
            history: false,
            show_settings: opts.settings,
            bug: Default::default(),
            change_pw: Default::default(),
            toast: None,
            requests_rx: rx,
            queue: VecDeque::new(),
            type_later,
            last_active: Instant::now(),
            clipboard: arboard::Clipboard::new().ok(),
            clear_at: None,
            last_backup_check: None,
            main_shown: !opts.serve,
            listening,
            cloud: Cloud::new(if opts.demo { None } else { Connection::load() }),
            link: Link::Idle,
            signing_out: None,
            link_retry: None,
            relay: Default::default(),
        };
        // The first request came in before the window, on the same socket.
        if let Some(p) = first {
            app.queue.push_back(Req::new(p));
        }
        drop(tx);
        if opts.demo {
            match crate::demo::session() {
                Ok(s) => app.session = Some(s),
                Err(e) => app.toast(false, e),
            }
        }
        app.gate = app.locked_gate();
        if app.session.is_none()
            && app.store.has_account()
            && Session::has_quick(&app.store)
            && app.serve
        {
            // A request from the browser or a shortcut: the keyring unlock is the same consent as a click.
            if let Some(Ok(s)) = Session::unlock_quick(app.store.clone()) {
                app.session = Some(s);
            }
        }
        app.after_unlock();
        app
    }

    pub fn locked_gate(&self) -> Gate {
        if self.store.has_account() {
            Gate::Lock {
                password: String::new(),
                use_password: false,
            }
        } else {
            Gate::Welcome
        }
    }

    pub fn palette(&self, ctx: &egui::Context) -> Palette {
        match self.settings.theme {
            Choice::Fixed(p) => p,
            Choice::System => self
                .system_palette
                .unwrap_or_else(|| match ctx.system_theme() {
                    Some(egui::Theme::Light) => Palette::RosePineDawn,
                    _ => Palette::RosePine,
                }),
        }
    }

    pub fn toast(&mut self, ok: bool, text: impl Into<String>) {
        self.toast = Some(Toast {
            ok,
            text: text.into(),
            at: Instant::now(),
        });
    }

    pub fn spawn(&mut self, ctx: &egui::Context, f: impl FnOnce() -> Done + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(f());
            ctx.request_repaint();
        });
        self.work = Some(rx);
    }

    fn poll_work(&mut self) {
        let Some(rx) = &self.work else { return };
        let Ok(done) = rx.try_recv() else { return };
        self.work = None;
        match done {
            Done::Session(s) => {
                let restored = s.account.recovery_keyset.is_empty();
                self.session = Some(s);
                self.gate = if restored {
                    Gate::Kit {
                        kit: None,
                        saved: None,
                        confirmed: false,
                    }
                } else {
                    self.locked_gate()
                };
                self.after_unlock();
            }
            Done::Created(s, kit) => {
                self.session = Some(s);
                self.gate = Gate::Kit {
                    kit: Some(kit),
                    saved: None,
                    confirmed: false,
                };
                self.after_unlock();
            }
            Done::Linked {
                session,
                conn,
                kit,
                error,
            } => {
                self.finish_link(session, conn, kit, error);
                self.after_unlock();
            }
            Done::Failed(e) => {
                if let Some(l) = self.link_retry.take() {
                    self.link = l;
                }
                self.toast(false, e)
            }
        }
    }

    fn after_unlock(&mut self) {
        self.last_active = Instant::now();
        self.backup_if_due();
    }

    pub fn busy(&self) -> bool {
        self.work.is_some()
    }

    /// Locks now: drops the keys and every opened item. It also forgets the keyring unlock, so
    /// a person at an unlocked computer cannot open a locked vault with one click.
    pub fn lock(&mut self) {
        if let Some(s) = &self.session {
            s.forget_quick();
        }
        self.cloud.stop();
        self.session = None;
        self.draft = None;
        self.revealed.clear();
        self.history = false;
        self.gate = self.locked_gate();
    }

    pub fn backup_if_due(&mut self) {
        let due = self
            .last_backup_check
            .is_none_or(|t| t.elapsed() > Duration::from_secs(3600));
        if !due || !self.settings.backups || self.demo {
            return;
        }
        self.last_backup_check = Some(Instant::now());
        let Some(s) = &self.session else { return };
        if s.entries.is_empty() {
            return;
        }
        if let Err(e) = backup::daily(s, &self.settings.backup_dir) {
            self.toast(false, format!("Backup failed: {e}"));
        }
    }

    /// Copies a value and clears it from the clipboard later, if it is still there.
    pub fn copy(&mut self, ctx: &egui::Context, value: &str, what: &str) {
        let done = self.clipboard.as_mut().is_some_and(|c| {
            #[cfg(target_os = "linux")]
            {
                use arboard::SetExtLinux;
                c.set()
                    .exclude_from_history()
                    .text(value.to_string())
                    .is_ok()
            }
            #[cfg(not(target_os = "linux"))]
            {
                c.set_text(value.to_string()).is_ok()
            }
        });
        if !done {
            ctx.copy_text(value.to_string());
        }
        let secs = self.settings.clear_clipboard_secs;
        if secs > 0 {
            self.clear_at = Some((
                Instant::now() + Duration::from_secs(secs as u64),
                Zeroizing::new(value.to_string()),
            ));
            self.toast(true, format!("{what} copied. Cleared in {secs} s"));
        } else {
            self.toast(true, format!("{what} copied"));
        }
    }

    fn clear_clipboard(&mut self, ctx: &egui::Context) {
        let Some((at, _)) = &self.clear_at else {
            return;
        };
        if Instant::now() < *at {
            ctx.request_repaint_after(Duration::from_millis(500));
            return;
        }
        let (_, value) = self.clear_at.take().expect("checked above");
        if let Some(c) = self.clipboard.as_mut()
            && c.get_text().ok().is_some_and(|now| *now == *value)
        {
            let _ = c.clear();
        }
    }

    fn auto_lock(&mut self, ctx: &egui::Context) {
        let active = ctx.input(|i| !i.events.is_empty() || i.pointer.delta() != egui::Vec2::ZERO);
        if active || !self.queue.is_empty() {
            self.last_active = Instant::now();
        }
        let mins = self.settings.lock_minutes;
        if mins == 0 || self.session.is_none() || self.demo {
            return;
        }
        if self.last_active.elapsed() > Duration::from_secs(mins as u64 * 60) {
            self.lock();
        } else {
            ctx.request_repaint_after(Duration::from_secs(5));
        }
    }

    fn take_requests(&mut self, ctx: &egui::Context) {
        while let Ok(p) = self.requests_rx.try_recv() {
            if let Ask::PasskeyCancel { request_id } = &p.ask {
                // Dropping a request answers it with "cancelled".
                self.queue
                    .retain(|r| r.ask.passkey_request() != Some(request_id.as_str()));
                let _ = p.reply.send(json!({ "ok": true }));
                continue;
            }
            if let Some((answer, job)) = requests::fast(self.session.as_ref(), &p.ask) {
                if let Some((address, value)) = job {
                    type_now(address, value);
                }
                let _ = p.reply.send(answer);
                continue;
            }
            match &p.ask {
                Ask::Focus => {
                    let _ = p.reply.send(json!({ "ok": true }));
                    self.main_shown = true;
                    ctx.send_viewport_cmd(ViewportCommand::InnerSize(egui::vec2(1180.0, 760.0)));
                    ctx.send_viewport_cmd(ViewportCommand::Title("Secrets".into()));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
                _ => self.queue.push_back(Req::new(p)),
            }
        }
    }
}

/// Types after the request window has closed: focuses the window that asked, checks it has
/// focus, then types. A value never goes to a window it was not picked for.
pub fn type_into(address: &str, value: &str) {
    std::thread::sleep(Duration::from_millis(250));
    if !address.is_empty() {
        crate::autotype::focus_window(address);
        std::thread::sleep(Duration::from_millis(120));
        if crate::autotype::active_window().address != address {
            eprintln!(
                "soroi-secrets: the window to type into is gone or lost focus; typed nothing"
            );
            return;
        }
    }
    if let Err(e) = crate::autotype::type_text(value) {
        eprintln!("soroi-secrets: auto-type: {e}");
    }
}

pub fn type_now(address: String, value: Zeroizing<String>) {
    std::thread::spawn(move || type_into(&address, &value));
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
        crate::theme::window::title_bar(ui, &t, "Secrets");
        self.poll_work();
        self.poll_link(&ctx);
        if let Some(s) = self.session.as_mut() {
            self.cloud.tick(&ctx, s);
        }
        // A request window started by the browser or a shortcut does not answer agents.
        if !self.serve && !self.demo {
            let conn = self
                .cloud
                .conn
                .as_ref()
                .filter(|_| !matches!(self.cloud.status, crate::cloud::Status::SignedOut(_)));
            if let Some(e) = self.relay.tick(&ctx, conn, self.session.as_mut()) {
                self.toast(false, e);
            }
            if std::mem::take(&mut self.relay.changed) {
                self.cloud.soon();
            }
        }
        self.take_requests(&ctx);
        self.auto_lock(&ctx);
        self.clear_clipboard(&ctx);
        if self.session.is_some() {
            self.backup_if_due();
        }
        if self.main_shown {
            views::shell(ui, &t, self);
            if !self.queue.is_empty() {
                views::request::window(&ctx, &t, self);
            }
            if !self.relay.waiting.is_empty() {
                views::agent::window(&ctx, &t, self);
            }
        } else {
            views::request::root(ui, &t, self);
            if self.queue.is_empty() && self.work.is_none() {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
        if self
            .toast
            .as_ref()
            .is_some_and(|t| t.at.elapsed() > Duration::from_secs(4))
        {
            self.toast = None;
        }
        if self.toast.is_some() || self.busy() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.queue.clear();
        if let Some(t) = self.signing_out.take() {
            let _ = t.join();
        }
        if self.listening.is_ok() && !self.demo {
            ipc::release();
        }
    }
}

pub fn settings_path() -> PathBuf {
    crate::settings::config_dir().join("settings")
}
