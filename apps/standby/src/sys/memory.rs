use std::fs;
use std::path::Path;

pub const DROP_IN: &str = "/etc/sysctl.d/90-standby.conf";

pub struct Key {
    pub name: &'static str,
    pub kernel: u32,
    pub zram: u32,
}

pub const KEYS: [Key; 4] = [
    Key { name: "vm.swappiness", kernel: 60, zram: 180 },
    Key { name: "vm.page-cluster", kernel: 3, zram: 0 },
    Key { name: "vm.watermark_boost_factor", kernel: 15000, zram: 0 },
    Key { name: "vm.watermark_scale_factor", kernel: 10, zram: 125 },
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    pub total_gb: f32,
    pub used_gb: f32,
    pub swapped_gb: f32,
    pub packed_gb: f32,
}

pub fn read() -> Option<State> {
    let swaps = fs::read_to_string("/proc/swaps").ok()?;
    let device = swaps.lines().find_map(|l| l.strip_prefix("/dev/zram"))?.split_whitespace().next()?;
    let stat = fs::read_to_string(format!("/sys/block/zram{device}/mm_stat")).ok()?;
    let mut sizes = stat.split_whitespace().filter_map(|n| n.parse::<f64>().ok());
    let (swapped, _, packed) = (sizes.next()?, sizes.next()?, sizes.next()?);
    let info = fs::read_to_string("/proc/meminfo").ok()?;
    let bytes = |key: &str| Some(info.lines().find_map(|l| l.strip_prefix(key))?.split_whitespace().next()?.parse::<f64>().ok()? * 1024.0);
    let (total, free) = (bytes("MemTotal:")?, bytes("MemAvailable:")?);
    Some(State { total_gb: gb(total), used_gb: gb(total - free), swapped_gb: gb(swapped), packed_gb: gb(packed) })
}

fn gb(bytes: f64) -> f32 {
    ((bytes / f64::from(1 << 30)) * 10.0).round() as f32 / 10.0
}

pub fn is_tuned() -> bool {
    Path::new(DROP_IN).exists()
}

pub fn render() -> String {
    KEYS.iter().fold("# Written by Standby: swap settings for compressed memory (zram).\n".to_string(), |s, k| s + &format!("{}={}\n", k.name, k.zram))
}
