//! The Network part of the sidebar: phones and shares from `remote`, refreshed and mounted on threads
//! so a slow server never blocks the window.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::remote::{self, Kind, MountError, Remote};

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
    demo: bool,
}

impl Net {
    pub fn new(demo: bool, connect: bool) -> Net {
        let (available, remotes) = if demo { (true, demo_remotes()) } else { (cfg!(target_os = "linux") && remote::available(), Vec::new()) };
        let dialog = connect.then(|| Connect { focus: true, ..Connect::default() });
        Net { available, remotes, dialog, refresh_rx: None, refreshed: None, mounting: None, unmounting: None, demo }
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
        if !self.available || self.demo {
            return out;
        }
        if let Some(rx) = &self.refresh_rx {
            match rx.try_recv() {
                Ok(list) => {
                    self.remotes = list;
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
            let kind = if uri.starts_with("mtp://") || uri.starts_with("gphoto2://") { Kind::Phone } else { Kind::Share };
            out.push(match res {
                Ok(path) => Event::Mounted { uri, kind, path },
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

/// Made-up phones and shares for `--demo` screenshots.
fn demo_remotes() -> Vec<Remote> {
    vec![
        Remote { label: "Pixel 8".into(), kind: Kind::Phone, uri: "mtp://Google_Pixel_8/".into(), path: None },
        Remote { label: "photos on nas".into(), kind: Kind::Share, uri: "smb://nas/photos/".into(), path: None },
    ]
}
