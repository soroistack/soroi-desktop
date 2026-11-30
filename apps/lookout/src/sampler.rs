use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;
use sysinfo::{
    CpuRefreshKind, MemoryRefreshKind, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System, ThreadKind,
    UpdateKind, Users,
};

use crate::battery::{self, Battery};
use crate::theme::{self, Palette};

pub const INTERVAL: Duration = Duration::from_millis(1500);
/// Theme checks spawn `gsettings`, so they run less often than the samples.
const THEME_EVERY: u32 = 2;
const USERS_EVERY: u32 = 40;
const BATTERY_EVERY: u32 = 2;

#[derive(Clone, Debug)]
pub struct Proc {
    pub pid: u32,
    pub ppid: Option<u32>,
    pub uid: u32,
    pub user: Arc<str>,
    pub cpu: f32,
    pub mem: u64,
    pub threads: u32,
    pub state: char,
    pub cpu_time_ms: u64,
    pub name: String,
    pub cmd: String,
    pub kernel: bool,
    /// The working folder. It tells which project a dev server or a build runs in.
    pub cwd: Option<String>,
    /// The cgroup v2 path on Linux. The tree starts a new group where it changes.
    pub cgroup: Option<String>,
}

pub struct Snapshot {
    pub cpu_total: f32,
    pub cores: Vec<f32>,
    pub freq_mhz: u64,
    pub mem_total: u64,
    pub mem_used: u64,
    pub swap_total: u64,
    pub swap_used: u64,
    pub load: [f64; 3],
    pub uptime: u64,
    /// `Some` only while the machine runs on battery.
    pub battery: Option<Battery>,
    pub procs: Vec<Proc>,
    /// `Some` only on samples that checked the desktop theme.
    pub system_theme: Option<Option<Palette>>,
}

/// `demo` is the uid of the user that owns the made-up "mine" processes. With it the thread sends demo data.
pub fn spawn(ctx: egui::Context, interval: Duration, demo: Option<u32>) -> Receiver<Snapshot> {
    let (tx, rx) = mpsc::channel();
    thread::Builder::new()
        .name("sampler".into())
        .spawn(move || {
            if let Some(me) = demo {
                let mut d = crate::demo::Demo::new(me);
                while tx.send(d.sample()).is_ok() {
                    ctx.request_repaint();
                    thread::sleep(interval);
                }
                return;
            }
            let Ok(mut sampler) = Sampler::new() else {
                eprintln!("lookout: cannot read system information");
                return;
            };
            // CPU usage needs two readings. The first one only sets the baseline.
            sampler.refresh();
            thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL.max(Duration::from_millis(300)));
            loop {
                let started = Instant::now();
                let snap = sampler.sample();
                if tx.send(snap).is_err() {
                    return;
                }
                ctx.request_repaint();
                thread::sleep(interval.saturating_sub(started.elapsed()));
            }
        })
        .expect("spawn sampler thread");
    rx
}

struct Sampler {
    sys: System,
    users: Users,
    user_names: HashMap<u32, Arc<str>>,
    battery: Option<Battery>,
    tick: u32,
}

impl Sampler {
    fn new() -> Result<Self, sysinfo::Error> {
        Ok(Sampler { sys: System::new()?, users: Users::new_with_refreshed_list()?, user_names: HashMap::new(), battery: None, tick: 0 })
    }

    fn refresh(&mut self) {
        self.sys.refresh_cpu_specifics(CpuRefreshKind::nothing().with_usage().with_frequency());
        self.sys.refresh_memory_specifics(MemoryRefreshKind::everything());
        self.sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing()
                .with_cpu()
                .with_memory()
                .with_user(UpdateKind::OnlyIfNotSet)
                .with_cmd(UpdateKind::OnlyIfNotSet)
                .with_cwd(UpdateKind::Always)
                .with_tasks(),
        );
    }

    fn user_name(&mut self, uid: u32, sys_uid: Option<&sysinfo::Uid>) -> Arc<str> {
        if let Some(n) = self.user_names.get(&uid) {
            return n.clone();
        }
        let name: Arc<str> = sys_uid
            .and_then(|u| self.users.get_user_by_id(u))
            .map(|u| u.name().into())
            .unwrap_or_else(|| uid.to_string().into());
        self.user_names.insert(uid, name.clone());
        name
    }

    fn sample(&mut self) -> Snapshot {
        if self.tick % USERS_EVERY == USERS_EVERY - 1 {
            self.users.refresh();
            self.user_names.clear();
        }
        self.refresh();
        let cpus = self.sys.cpus();
        let cores: Vec<f32> = cpus.iter().map(|c| c.usage()).collect();
        let freq_mhz = if cpus.is_empty() { 0 } else { cpus.iter().map(|c| c.frequency()).sum::<u64>() / cpus.len() as u64 };

        let raw: Vec<_> = self
            .sys
            .processes()
            .values()
            .filter(|p| p.thread_kind() != Some(ThreadKind::Userland))
            .map(|p| {
                let threads = p.tasks().map(|t| t.len()).unwrap_or(0).max(1) as u32;
                let name = p.name().to_string_lossy().into_owned();
                let cmd = p.cmd().iter().map(|a| a.to_string_lossy()).collect::<Vec<_>>().join(" ");
                let sys_uid = p.user_id().cloned();
                let pid = p.pid().as_u32();
                let uid = sys_uid.as_ref().map(|u| **u).unwrap_or(0);
                (
                    sys_uid,
                    Proc {
                        pid,
                        ppid: p.parent().map(|pp| pp.as_u32()),
                        uid,
                        user: Arc::from(""),
                        cpu: p.cpu_usage(),
                        mem: p.memory(),
                        threads,
                        state: state_letter(p.status()),
                        cpu_time_ms: p.accumulated_cpu_time(),
                        cmd,
                        name,
                        kernel: p.thread_kind() == Some(ThreadKind::Kernel),
                        cwd: p.cwd().map(|c| c.to_string_lossy().into_owned()).filter(|c| !c.is_empty()),
                        cgroup: cgroup(pid),
                    },
                )
            })
            .collect();
        let procs = raw
            .into_iter()
            .map(|(sys_uid, mut p)| {
                p.user = self.user_name(p.uid, sys_uid.as_ref());
                p
            })
            .collect();

        let load = System::load_average().map(|l| [l.one, l.five, l.fifteen]).unwrap_or_default();
        let system_theme = self.tick.is_multiple_of(THEME_EVERY).then(theme::detect_system);
        if self.tick.is_multiple_of(BATTERY_EVERY) {
            self.battery = battery::read();
        }
        self.tick = self.tick.wrapping_add(1);
        Snapshot {
            cpu_total: self.sys.global_cpu_usage(),
            cores,
            freq_mhz,
            mem_total: self.sys.total_memory(),
            mem_used: self.sys.used_memory(),
            swap_total: self.sys.total_swap(),
            swap_used: self.sys.used_swap(),
            load,
            uptime: System::uptime().unwrap_or(0),
            battery: self.battery,
            procs,
            system_theme,
        }
    }
}

// Apps and services can move to another cgroup soon after they start, so this reads it on every sample.
#[cfg(target_os = "linux")]
fn cgroup(pid: u32) -> Option<String> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
    text.lines().find_map(|l| l.strip_prefix("0::")).map(|c| c.trim().to_string())
}

#[cfg(not(target_os = "linux"))]
fn cgroup(_pid: u32) -> Option<String> {
    None
}

/// The one-letter states that `ps` and htop show.
fn state_letter(s: ProcessStatus) -> char {
    match s {
        ProcessStatus::Run => 'R',
        ProcessStatus::Sleep => 'S',
        ProcessStatus::Idle => 'I',
        ProcessStatus::UninterruptibleDiskSleep => 'D',
        ProcessStatus::Zombie => 'Z',
        ProcessStatus::Stop => 'T',
        ProcessStatus::Tracing => 't',
        ProcessStatus::Dead => 'X',
        ProcessStatus::Parked => 'P',
        ProcessStatus::Waking | ProcessStatus::Wakekill => 'W',
        _ => '?',
    }
}
