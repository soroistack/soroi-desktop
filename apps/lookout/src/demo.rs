//! Made-up system data for `--demo`. Screenshots for the README and the website use it,
//! so they never show the paths or process names of a real machine.

use std::collections::HashMap;
use std::sync::Arc;

use crate::sampler::{Proc, Snapshot};

pub const HOST: &str = "archlinux";
pub const OS: &str = "Arch Linux";
pub const CPU_BRAND: &str = "AMD Ryzen 7 7840U w/ Radeon 780M Graphics";
const CORES: usize = 16;
const GIB: u64 = 1024 * 1024 * 1024;
const MIB: u64 = 1024 * 1024;

/// pid, parent pid, owner (true: the user), name, command line, base CPU %, RSS in MiB, threads.
type DemoProc = (u32, u32, bool, &'static str, &'static str, f32, u64, u32);

const PROCS: &[DemoProc] = &[
    (1, 0, false, "systemd", "/sbin/init", 0.0, 14, 1),
    (412, 1, false, "systemd-journald", "/usr/lib/systemd/systemd-journald", 0.1, 38, 1),
    (455, 1, false, "systemd-udevd", "/usr/lib/systemd/systemd-udevd", 0.0, 12, 1),
    (701, 1, false, "NetworkManager", "/usr/bin/NetworkManager --no-daemon", 0.2, 22, 4),
    (713, 1, false, "dbus-broker-launch", "/usr/bin/dbus-broker-launch --scope system", 0.0, 4, 1),
    (744, 1, false, "bluetoothd", "/usr/lib/bluetooth/bluetoothd", 0.0, 6, 1),
    (790, 1, false, "sddm", "/usr/bin/sddm", 0.0, 18, 3),
    (1102, 1, true, "systemd", "/usr/lib/systemd/systemd --user", 0.0, 13, 1),
    (1131, 1102, true, "pipewire", "/usr/bin/pipewire", 0.8, 24, 3),
    (1132, 1102, true, "wireplumber", "/usr/bin/wireplumber", 0.3, 31, 6),
    (1133, 1102, true, "pipewire-pulse", "/usr/bin/pipewire-pulse", 0.4, 19, 3),
    (1180, 790, true, "Hyprland", "Hyprland --watchdog-fd 4", 4.2, 168, 17),
    (1244, 1180, true, "waybar", "waybar", 0.6, 74, 12),
    (1251, 1180, true, "mako", "mako", 0.0, 21, 3),
    (1270, 1180, true, "kitty", "kitty", 1.1, 142, 9),
    (1288, 1270, true, "zsh", "-zsh", 0.0, 9, 1),
    (1302, 1288, true, "nvim", "nvim src/main.rs", 0.7, 96, 4),
    (1340, 1302, true, "rust-analyzer", "/usr/bin/rust-analyzer", 6.5, 1840, 22),
    (1355, 1270, true, "zsh", "-zsh", 0.0, 9, 1),
    (1381, 1355, true, "cargo", "cargo build --release", 3.0, 210, 18),
    (1390, 1381, true, "rustc", "rustc --crate-name eframe --edition=2024", 96.0, 1210, 9),
    (1391, 1381, true, "rustc", "rustc --crate-name egui --edition=2024", 88.0, 980, 9),
    (1420, 1180, true, "firefox", "/usr/lib/firefox/firefox", 7.4, 612, 98),
    (1461, 1420, true, "Isolated Web Co", "/usr/lib/firefox/firefox -contentproc -childID 3 -isForBrowser tab", 12.5, 488, 31),
    (1475, 1420, true, "Isolated Web Co", "/usr/lib/firefox/firefox -contentproc -childID 5 -isForBrowser tab", 2.1, 236, 27),
    (1490, 1420, true, "WebExtensions", "/usr/lib/firefox/firefox -contentproc -childID 1 -isForBrowser", 0.4, 198, 24),
    (1502, 1420, true, "RDD Process", "/usr/lib/firefox/firefox -contentproc -parentBuildID rdd", 0.2, 61, 7),
    (1530, 1180, true, "spotify", "/opt/spotify/spotify --enable-features=UseOzonePlatform", 1.9, 402, 41),
    (1561, 1180, true, "Telegram", "/usr/bin/Telegram --", 0.5, 288, 46),
    (1590, 1180, true, "lookout", "lookout", 1.4, 82, 6),
    (1612, 1102, true, "xdg-desktop-portal", "/usr/lib/xdg-desktop-portal", 0.0, 17, 6),
    (1618, 1102, true, "xdg-desktop-portal-hyprland", "/usr/lib/xdg-desktop-portal-hyprland", 0.0, 23, 4),
    (1650, 1102, true, "gvfsd", "/usr/lib/gvfsd", 0.0, 8, 3),
    (2004, 1, false, "postgres", "/usr/bin/postgres -D /var/lib/postgres/data", 0.1, 31, 1),
    (2011, 2004, false, "postgres", "postgres: checkpointer", 0.0, 8, 1),
    (2012, 2004, false, "postgres", "postgres: background writer", 0.0, 7, 1),
    (2013, 2004, false, "postgres", "postgres: walwriter", 0.0, 7, 1),
    (2014, 2004, false, "postgres", "postgres: autovacuum launcher", 0.0, 8, 1),
    (2100, 1, false, "docker", "/usr/bin/dockerd -H fd://", 0.3, 92, 21),
    (2131, 2100, false, "containerd", "containerd --config /var/run/docker/containerd/containerd.toml", 0.2, 48, 14),
    (2210, 1, false, "sshd", "sshd: /usr/bin/sshd -D [listener] 0 of 10-100 startups", 0.0, 9, 1),
    (2300, 1, false, "cupsd", "/usr/bin/cupsd -l", 0.0, 11, 1),
    (2400, 1, true, "node", "node node_modules/.bin/vite --port 5173", 1.2, 164, 11),
    (2410, 2400, true, "esbuild", "node_modules/@esbuild/linux-x64/bin/esbuild --service=0.25.0 --ping", 0.3, 28, 9),
    (2, 0, false, "kthreadd", "", 0.0, 0, 1),
    (31, 2, false, "kworker/3:1-events", "", 0.1, 0, 1),
    (32, 2, false, "ksoftirqd/3", "", 0.0, 0, 1),
    (44, 2, false, "kswapd0", "", 0.0, 0, 1),
];

/// Working folders, under the home folder of whoever runs the demo.
const CWDS: &[(u32, &str)] = &[
    (1288, "Code/lookout"),
    (1302, "Code/lookout"),
    (1340, "Code/lookout"),
    (1355, "Code/lookout"),
    (1381, "Code/lookout"),
    (1390, "Code/lookout"),
    (1391, "Code/lookout"),
    (2400, "Code/shop"),
    (2410, "Code/shop"),
];

/// cgroups of the desktop session and the apps started from it. Children get their parent's cgroup.
const CGROUPS: &[(u32, &str)] = &[
    (1180, "session-2.scope"),
    (1270, "app-kitty-1270.scope"),
    (1420, "app-firefox-1420.scope"),
    (1530, "app-spotify-1530.scope"),
    (1561, "app-telegram-1561.scope"),
    (1590, "app-lookout-1590.scope"),
];

pub struct Demo {
    me: u32,
    tick: u64,
    seed: u64,
    cpu_time: Vec<f32>,
}

impl Demo {
    pub fn new(me: u32) -> Demo {
        Demo { me, tick: 0, seed: 0x9e37_79b9_7f4a_7c15, cpu_time: vec![0.0; PROCS.len()] }
    }

    /// A number from 0 to 1. A fixed seed makes every run look the same.
    fn rand(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed % 10_000) as f32 / 10_000.0
    }

    pub fn sample(&mut self) -> Snapshot {
        self.tick += 1;
        let t = self.tick as f32;
        let wave = |p: f32| (t / p).sin() * 0.5 + 0.5;
        let busy = 0.25 + 0.35 * wave(9.0) + 0.1 * wave(3.1);
        let cores: Vec<f32> = (0..CORES)
            .map(|i| {
                let base = if i < 2 { 70.0 } else { 100.0 * busy * (0.4 + 0.6 * ((i as f32 * 1.7 + t / 5.0).sin() * 0.5 + 0.5)) };
                (base + self.rand() * 12.0 - 6.0).clamp(0.0, 100.0)
            })
            .collect();
        let cpu_total = cores.iter().sum::<f32>() / CORES as f32;

        let user: Arc<str> = Arc::from("alex");
        let root: Arc<str> = Arc::from("root");
        let home = dirs::home_dir().unwrap_or_default();
        let mut cgroups: HashMap<u32, &str> = HashMap::new();
        let mut procs = Vec::with_capacity(PROCS.len());
        for (i, &(pid, ppid, mine, name, cmd, cpu, mem, threads)) in PROCS.iter().enumerate() {
            let cpu = if cpu > 0.0 { (cpu * (0.6 + 0.8 * self.rand()) * (0.5 + busy)).max(0.0) } else { 0.0 };
            self.cpu_time[i] += cpu * 15.0;
            let kernel = ppid == 2 || pid == 2;
            let cgroup = CGROUPS.iter().find(|c| c.0 == pid).map(|c| c.1).or_else(|| cgroups.get(&ppid).copied());
            if let Some(c) = cgroup {
                cgroups.insert(pid, c);
            }
            procs.push(Proc {
                pid,
                ppid: (ppid != 0).then_some(ppid),
                uid: if mine { self.me } else { 0 },
                user: if mine { user.clone() } else { root.clone() },
                cpu,
                mem: mem * MIB + (self.rand() * 4.0) as u64 * MIB,
                threads,
                state: if cpu > 50.0 { 'R' } else if kernel && name.starts_with("kworker") { 'I' } else { 'S' },
                cpu_time_ms: 3_600_000 * (pid as u64 % 7) + self.cpu_time[i] as u64,
                name: name.into(),
                cmd: cmd.into(),
                kernel,
                cwd: CWDS.iter().find(|c| c.0 == pid).map(|c| home.join(c.1).to_string_lossy().into_owned()),
                cgroup: cgroup.map(String::from),
            });
        }
        let mem_total = 32 * GIB;
        let mem_used = ((11.6 + 1.4 * wave(14.0)) * GIB as f32) as u64;
        let load1 = 2.4 + 3.0 * busy as f64;
        Snapshot {
            cpu_total,
            cores,
            freq_mhz: 2600 + (1500.0 * busy) as u64,
            mem_total,
            mem_used,
            swap_total: 8 * GIB,
            swap_used: 340 * MIB,
            load: [load1, load1 * 0.85, load1 * 0.7],
            uptime: 3 * 86_400 + 4 * 3600 + 12 * 60 + self.tick,
            battery: None,
            procs,
            system_theme: None,
        }
    }
}
