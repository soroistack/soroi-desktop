//! Where the timer lives: on this computer, in Soroi Time, or in memory for `--demo`. Calls run on a
//! worker thread, so a slow network never blocks the window or the tray.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

use chrono::Utc;

use crate::account::Account;
use crate::local::Data;
use crate::model::{Rule, State};
use crate::remote::{Api, ApiError};

pub enum Backend {
    Local(PathBuf),
    Soroi(Api),
    /// Kept in memory for `--demo`, with a clock moved by the given time.
    Memory(Data, chrono::Duration),
}

impl Backend {
    /// Soroi when connected, else the local file.
    pub fn from_saved() -> Result<Backend, String> {
        if let Some(a) = Account::load() {
            return Ok(Backend::Soroi(Api::new(&a.server, &a.token)));
        }
        crate::local::default_path().map(Backend::Local).ok_or_else(|| "No data folder.".to_string())
    }

    pub fn is_soroi(&self) -> bool {
        matches!(self, Backend::Soroi(_))
    }

    fn local(&mut self, change: impl FnOnce(&mut Data)) -> Result<State, Failure> {
        match self {
            Backend::Local(path) => {
                let now = Utc::now();
                let mut data = Data::load(path).map_err(Failure::Other)?;
                change(&mut data);
                data.save(path).map_err(Failure::Other)?;
                Ok(data.state(now))
            }
            Backend::Memory(data, shift) => {
                change(data);
                Ok(data.state(Utc::now() + *shift))
            }
            Backend::Soroi(_) => unreachable!(),
        }
    }

    pub fn run(&mut self, cmd: &Cmd) -> Result<State, Failure> {
        if let Backend::Soroi(api) = self {
            let res = match cmd {
                Cmd::Refresh => api.state(),
                Cmd::Start { description, project_id } => api.start(description, project_id.as_deref()),
                Cmd::Stop => api.stop(),
                Cmd::AddProject(_) => Err(ApiError::Server("Make projects in Soroi Time on the web.".into())),
                Cmd::FixTimes => api.fix(),
                Cmd::SetRule(_) | Cmd::SetMultiplier(..) => {
                    Err(ApiError::Server("Owners and admins set billing in Soroi Time on the web.".into()))
                }
            };
            return res.map_err(|e| if e == ApiError::Unauthorized { Failure::SignedOut } else { Failure::Other(e.to_string()) });
        }
        if let (Backend::Local(path), Cmd::Refresh) = (&*self, cmd) {
            return Data::load(path).map(|d| d.state(Utc::now())).map_err(Failure::Other);
        }
        let now = match self {
            Backend::Memory(_, shift) => Utc::now() + *shift,
            _ => Utc::now(),
        };
        match cmd {
            Cmd::Refresh => self.local(|_| {}),
            Cmd::Start { description, project_id } => self.local(|d| d.start(description, project_id.clone(), now)),
            Cmd::Stop => self.local(|d| {
                d.stop(now);
            }),
            Cmd::AddProject(name) => self.local(|d| {
                d.add_project(name);
            }),
            Cmd::FixTimes => self.local(|d| {
                d.fix_week(now);
            }),
            Cmd::SetRule(rule) => self.local(|d| d.rule = *rule),
            Cmd::SetMultiplier(id, percent) => self.local(|d| d.set_multiplier(id, *percent)),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    Refresh,
    Start { description: String, project_id: Option<String> },
    Stop,
    AddProject(String),
    /// Makes this week's short entries as long as the rule asks.
    FixTimes,
    SetRule(Rule),
    SetMultiplier(String, u32),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    SignedOut,
    Other(String),
}

pub enum Job {
    Run(Cmd),
    Switch(Backend),
}

pub struct Reply {
    pub result: Result<State, Failure>,
    pub soroi: bool,
}

/// Runs jobs in order on one thread. `wake` tells the window or the tray that a reply waits.
pub fn spawn(mut backend: Backend, wake: impl Fn() + Send + 'static) -> (Sender<Job>, Receiver<Reply>) {
    let (jobs, job_rx) = channel::<Job>();
    let (reply_tx, replies) = channel();
    std::thread::spawn(move || {
        for job in job_rx {
            let cmd = match job {
                Job::Switch(b) => {
                    backend = b;
                    Cmd::Refresh
                }
                Job::Run(cmd) => cmd,
            };
            let result = backend.run(&cmd);
            if reply_tx.send(Reply { result, soroi: backend.is_soroi() }).is_err() {
                break;
            }
            wake();
        }
    });
    (jobs, replies)
}
