//! The Network part of the sidebar: phones and shares from `remote`, refreshed and mounted on threads
//! so a slow server never blocks the window.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::remote::{self, Kind, MountError, Remote};
use crate::soroi::{self, Account, signin};

const REFRESH: Duration = Duration::from_secs(4);

/// The "Connect to server" dialog.
#[derive(Default)]
pub struct Connect {
    pub address: String,
    pub user: String,
    pub password: String,
    /// The server asked for a login, so the dialog shows the user and password fields.
    pub needs_login: bool,
    pub error: Option<String>,
    pub focus: bool,
}

/// An unmount on its thread, with the folder it frees.
type Unmounting = (Option<PathBuf>, Receiver<Result<(), String>>);

struct Mounting {
    uri: String,
    rx: Receiver<Result<PathBuf, MountError>>,
}

pub enum Event {
    Mounted { uri: String, kind: Kind, path: PathBuf },
    NeedsLogin { uri: String },
    Failed(MountError),
    Unmounted { path: Option<PathBuf> },
    UnmountFailed(String),
    SignedIn,
    SignInFailed(String),
    /// Items went to the Soroi Files trash. `error` names the first one that did not.
    SoroiTrashed { done: usize, error: Option<String> },
    /// A local file is in Soroi Files for "Send to Sign". `rel` is its WebDAV path.
    SignUploaded(Result<PathBuf, String>),
}

/// A browser sign-in to Soroi Files that waits for its callback.
struct SigningIn {
    _pending: signin::Pending,
    rx: Receiver<signin::Event>,
}

pub struct Net {
    /// GVfs is installed. Without it the section only says what to install.
    pub available: bool,
    pub remotes: Vec<Remote>,
    pub dialog: Option<Connect>,
    refresh_rx: Option<Receiver<Vec<Remote>>>,
    refreshed: Option<Instant>,
    mounting: Option<Mounting>,
    unmounting: Option<Unmounting>,
    /// The Soroi Files account. None until the person connects it in Settings.
    pub soroi: Option<Account>,
    signing_in: Option<SigningIn>,
    trashing: Option<Receiver<(usize, Option<String>)>>,
    sign_upload: Option<Receiver<Result<PathBuf, String>>>,
    demo: bool,
}

impl Net {
    pub fn new(demo: bool, connect: bool) -> Net {
        let (available, remotes) = if demo { (true, demo_remotes()) } else { (cfg!(target_os = "linux") && remote::available(), Vec::new()) };
        let dialog = connect.then(|| Connect { focus: true, ..Connect::default() });
        let soroi = if demo { Some(demo_account()) } else { Account::load() };
        Net {
            available,
            remotes,
            dialog,
            refresh_rx: None,
            refreshed: None,
            mounting: None,
            unmounting: None,
            soroi,
            signing_in: None,
            trashing: None,
            sign_upload: None,
            demo,
        }
    }

    pub fn signing_in(&self) -> bool {
        self.signing_in.is_some()
    }

    /// Opens the browser to sign in to Soroi Files. The callback arrives in `poll`.
    pub fn sign_in(&mut self, ctx: &egui::Context, server: &str) -> Result<(), String> {
        if self.demo {
            return Ok(());
        }
        let (tx, rx) = channel();
        let pending = signin::start(server, ctx.clone(), tx)?;
        self.signing_in = Some(SigningIn { _pending: pending, rx });
        Ok(())
    }

    pub fn cancel_sign_in(&mut self) {
        self.signing_in = None;
    }

    /// Forgets the token and unmounts Soroi Files.
    pub fn sign_out(&mut self, ctx: &egui::Context) {
        if self.demo {
            return;
        }
        if let Some(r) = self.soroi_remote().filter(|r| r.path.is_some()) {
            self.unmount(ctx, &r);
        }
        Account::forget();
        self.soroi = None;
        self.refreshed = None;
    }

    /// The Soroi Files row: the mount when it is mounted, else a row that mounts it.
    pub fn soroi_remote(&self) -> Option<Remote> {
        let a = self.soroi.as_ref()?;
        let uri = a.dav_uri();
        Some(self.remotes.iter().find(|r| remote::same_uri(&r.uri, &uri)).cloned().unwrap_or(Remote {
            label: soroi::LABEL.into(),
            kind: Kind::Soroi,
            uri,
            path: None,
        }))
    }

    /// The folder of the Soroi Files mount, when it is mounted.
    pub fn soroi_mount(&self) -> Option<PathBuf> {
        self.soroi_remote()?.path
    }

    pub fn mount_soroi(&mut self, ctx: &egui::Context) {
        let Some(a) = &self.soroi else { return };
        let (uri, token) = (a.dav_uri(), a.token.clone());
        self.mount(ctx, uri, Some((soroi::DAV_USER.into(), token)));
    }

    /// Sends items of the mount to the Soroi Files trash on a thread. The result arrives in `poll`.
    pub fn trash_soroi(&mut self, ctx: &egui::Context, rels: Vec<PathBuf>) {
        let Some(a) = self.soroi.clone() else { return };
        if self.demo || self.trashing.is_some() {
            return;
        }
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut done = 0;
            let mut error = None;
            for rel in &rels {
                match soroi::trash(&a, rel) {
                    Ok(()) => done += 1,
                    Err(e) => {
                        let name = rel.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                        error = Some(format!("{name}: {e}"));
                        break;
                    }
                }
            }
            let _ = tx.send((done, error));
            ctx.request_repaint();
        });
        self.trashing = Some(rx);
    }

    pub fn sign_uploading(&self) -> bool {
        self.sign_upload.is_some()
    }

    /// Uploads a local file for "Send to Sign" on a thread. The result arrives in `poll`.
    pub fn upload_for_sign(&mut self, ctx: &egui::Context, local: PathBuf) {
        let Some(a) = self.soroi.clone() else { return };
        if self.demo || self.sign_upload.is_some() {
            return;
        }
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(soroi::sign::upload(&a, &local));
            ctx.request_repaint();
        });
        self.sign_upload = Some(rx);
    }

    /// Marks the Soroi Files mount in a fresh list, so it shows with its own name and icon.
    fn tag(&self, mut list: Vec<Remote>) -> Vec<Remote> {
        if let Some(a) = &self.soroi {
            let uri = a.dav_uri();
            for r in list.iter_mut().filter(|r| remote::same_uri(&r.uri, &uri)) {
                r.kind = Kind::Soroi;
                r.label = soroi::LABEL.into();
            }
        }
        list
    }

    /// The location that is being mounted now, to show "Connecting".
    pub fn busy(&self) -> Option<&str> {
        self.mounting.as_ref().map(|m| m.uri.as_str())
    }

    pub fn mount(&mut self, ctx: &egui::Context, uri: String, login: Option<(String, String)>) {
        if self.demo || self.mounting.is_some() {
            return;
        }
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        let u = uri.clone();
        std::thread::spawn(move || {
            let res = remote::mount(&u, login.as_ref().map(|(a, b)| (a.as_str(), b.as_str())));
            let _ = tx.send(res);
            ctx.request_repaint();
        });
        self.mounting = Some(Mounting { uri, rx });
    }

    pub fn unmount(&mut self, ctx: &egui::Context, r: &Remote) {
        if self.demo || self.unmounting.is_some() {
            return;
        }
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        let uri = r.uri.clone();
        std::thread::spawn(move || {
            let _ = tx.send(remote::unmount(&uri));
            ctx.request_repaint();
        });
        self.unmounting = Some((r.path.clone(), rx));
    }

    /// Runs each frame: starts a refresh when it is due and hands back finished work.
    pub fn poll(&mut self, ctx: &egui::Context) -> Vec<Event> {
        let mut out = Vec::new();
        if let Some(s) = &self.signing_in {
            match s.rx.try_recv() {
                Ok(signin::Event::Done(a)) => {
                    self.signing_in = None;
                    match a.save() {
                        Ok(()) => {
                            self.soroi = Some(a);
                            self.refreshed = None;
                            out.push(Event::SignedIn);
                        }
                        Err(e) => out.push(Event::SignInFailed(format!("Cannot save the sign-in: {e}"))),
                    }
                }
                Ok(signin::Event::Failed(e)) => {
                    self.signing_in = None;
                    out.push(Event::SignInFailed(e));
                }
                Err(TryRecvError::Disconnected) => self.signing_in = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = &self.trashing
            && let Ok((done, error)) = rx.try_recv()
        {
            self.trashing = None;
            out.push(Event::SoroiTrashed { done, error });
        }
        if let Some(rx) = &self.sign_upload
            && let Ok(res) = rx.try_recv()
        {
            self.sign_upload = None;
            out.push(Event::SignUploaded(res));
        }
        if !self.available || self.demo {
            return out;
        }
        if let Some(rx) = &self.refresh_rx {
            match rx.try_recv() {
                Ok(list) => {
                    self.remotes = self.tag(list);
                    self.refresh_rx = None;
                }
                Err(TryRecvError::Disconnected) => self.refresh_rx = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        if self.refresh_rx.is_none() && self.refreshed.is_none_or(|at| at.elapsed() > REFRESH) {
            self.refreshed = Some(Instant::now());
            let (tx, rx) = channel();
            let c = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(remote::list());
                c.request_repaint();
            });
            self.refresh_rx = Some(rx);
        }
        ctx.request_repaint_after(REFRESH);
        if let Some(m) = &self.mounting
            && let Ok(res) = m.rx.try_recv()
        {
            let uri = m.uri.clone();
            self.mounting = None;
            self.refreshed = None;
            let soroi = self.soroi.as_ref().is_some_and(|a| remote::same_uri(&a.dav_uri(), &uri));
            let kind = if soroi {
                Kind::Soroi
            } else if uri.starts_with("mtp://") || uri.starts_with("gphoto2://") {
                Kind::Phone
            } else {
                Kind::Share
            };
            out.push(match res {
                Ok(path) => Event::Mounted { uri, kind, path },
                Err(MountError::NeedsLogin | MountError::WrongLogin) if soroi => Event::Failed(MountError::Failed(
                    "Soroi Files refused this computer's sign-in. Connect again in Settings.".into(),
                )),
                Err(MountError::NeedsLogin) => Event::NeedsLogin { uri },
                Err(error) => Event::Failed(error),
            });
        }
        if let Some((path, rx)) = &self.unmounting
            && let Ok(res) = rx.try_recv()
        {
            let path = path.clone();
            self.unmounting = None;
            self.refreshed = None;
            out.push(match res {
                Ok(()) => Event::Unmounted { path },
                Err(e) => Event::UnmountFailed(e),
            });
        }
        out
    }
}

/// A made-up Soroi Files sign-in for `--demo` screenshots.
fn demo_account() -> Account {
    Account {
        server: soroi::DEFAULT_SERVER.into(),
        token: String::new(),
        workspace: "Acme".into(),
        email: "maria@example.com".into(),
    }
}

/// Made-up phones and shares for `--demo` screenshots.
fn demo_remotes() -> Vec<Remote> {
    vec![
        Remote { label: "Pixel 8".into(), kind: Kind::Phone, uri: "mtp://Google_Pixel_8/".into(), path: None },
        Remote { label: "photos on nas".into(), kind: Kind::Share, uri: "smb://nas/photos/".into(), path: None },
    ]
}
