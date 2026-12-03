//! The processor and the machine. They have no single sysfs device, so they come from procfs and DMI.
#![cfg_attr(target_os = "macos", allow(dead_code, unused_imports))]

use std::collections::HashSet;
use std::path::Path;

use super::model::Machine;
use super::raw::Cpu;
use super::sysfs::{self, num, read};

#[derive(Default)]
pub struct CpuReader {
    /// Idle and total jiffies of the last read, for the load.
    last: Option<(u64, u64)>,
}

impl CpuReader {
    pub fn read(&mut self) -> Cpu {
        let info = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
        let first = info.split("\n\n").next().unwrap_or_default();
        let field = |k: &str| {
            first.lines().find_map(|l| {
                let (key, v) = l.split_once(':')?;
                (key.trim() == k).then(|| v.trim().to_string())
            })
        };
        let flags = field("flags").unwrap_or_default();
        let has = |f: &str| flags.split_whitespace().any(|x| x == f);
        let base = Path::new("/sys/devices/system/cpu");
        let cpus: Vec<String> = std::fs::read_dir(base)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.strip_prefix("cpu").is_some_and(|r| !r.is_empty() && r.chars().all(|c| c.is_ascii_digit())))
            .collect();
        let threads = cpus.len().max(1);
        let cores = cpus.iter().filter_map(|c| read(base.join(c).join("topology/core_cpus_list"))).collect::<HashSet<_>>().len().max(1);
        let count = |p: &str| read(p).map(|s| list_len(&s));
        let hybrid = match (count("/sys/devices/cpu_core/cpus"), count("/sys/devices/cpu_atom/cpus")) {
            (Some(p), Some(e)) if e > 0 => {
                // Performance cores run two threads each. Efficient cores run one.
                let p_cores = if has("ht") { p.div_ceil(2) } else { p };
                Some((p_cores, e))
            }
            _ => None,
        };
        let freqs: Vec<f32> = cpus.iter().filter_map(|c| num::<f32>(base.join(c).join("cpufreq/scaling_cur_freq"))).collect();
        let mhz = if freqs.is_empty() {
            field("cpu MHz").and_then(|m| m.parse().ok()).unwrap_or(0.0)
        } else {
            freqs.iter().sum::<f32>() / freqs.len() as f32 / 1000.0
        };
        let max_mhz = cpus.iter().filter_map(|c| num::<f32>(base.join(c).join("cpufreq/cpuinfo_max_freq"))).fold(0.0, f32::max) / 1000.0;
        let mut caches = Vec::new();
        for i in 0..6 {
            let d = base.join(format!("cpu0/cache/index{i}"));
            let (Some(level), Some(kind), Some(size)) = (read(d.join("level")), read(d.join("type")), read(d.join("size"))) else {
                continue;
            };
            let name = match kind.as_str() {
                "Data" => format!("L{level}d"),
                "Instruction" => format!("L{level}i"),
                _ => format!("L{level}"),
            };
            caches.push((name, parse_size(&size)));
        }
        let virt = if has("vmx") {
            Some("Intel VT-x".to_string())
        } else if has("svm") {
            Some("AMD-V".to_string())
        } else {
            None
        };
        let scaling = match (read(base.join("cpu0/cpufreq/scaling_driver")), read(base.join("cpu0/cpufreq/scaling_governor"))) {
            (Some(d), Some(g)) => Some(format!("{d}, {g}")),
            (d, g) => d.or(g),
        };
        Cpu {
            model: field("model name").or_else(|| field("Model")).unwrap_or_else(|| "Processor".into()),
            vendor: field("vendor_id").unwrap_or_default(),
            threads,
            cores,
            hybrid,
            mhz,
            max_mhz,
            caches,
            virt,
            microcode: field("microcode"),
            scaling,
            temp: cpu_temp(),
            load: self.load(),
        }
    }

    fn load(&mut self) -> f32 {
        let stat = std::fs::read_to_string("/proc/stat").unwrap_or_default();
        let Some(line) = stat.lines().next() else {
            return 0.0;
        };
        let v: Vec<u64> = line.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
        if v.len() < 5 {
            return 0.0;
        }
        let idle = v[3] + v[4];
        let total: u64 = v.iter().sum();
        let load = match self.last {
            Some((pi, pt)) if total > pt => 1.0 - (idle.saturating_sub(pi)) as f32 / (total - pt) as f32,
            _ => 0.0,
        };
        self.last = Some((idle, total));
        load.clamp(0.0, 1.0)
    }
}

/// "0-3,8" has 5 entries.
fn list_len(s: &str) -> usize {
    s.split(',')
        .filter_map(|part| match part.split_once('-') {
            Some((a, b)) => Some(b.trim().parse::<usize>().ok()?.saturating_sub(a.trim().parse().ok()?) + 1),
            None => part.trim().parse::<usize>().ok().map(|_| 1),
        })
        .sum()
}

/// "48K" or "12288K" in bytes.
fn parse_size(s: &str) -> u64 {
    let (n, k) = match s.strip_suffix('K') {
        Some(n) => (n, 1024),
        None => match s.strip_suffix('M') {
            Some(n) => (n, 1024 * 1024),
            None => (s, 1),
        },
    };
    n.trim().parse::<u64>().unwrap_or(0) * k
}

fn cpu_temp() -> Option<f32> {
    for (_, path) in sysfs::class("hwmon") {
        let name = read(path.join("name")).unwrap_or_default();
        if !matches!(name.as_str(), "coretemp" | "k10temp" | "zenpower" | "cpu_thermal") {
            continue;
        }
        // The package or Tctl sensor comes first. Its label says so on Intel.
        let mut best = None;
        for i in 1..=4 {
            let Some(t) = num::<f32>(path.join(format!("temp{i}_input"))) else {
                continue;
            };
            let label = read(path.join(format!("temp{i}_label"))).unwrap_or_default();
            if label.starts_with("Package") || label == "Tctl" || label == "Tdie" {
                return Some(t / 1000.0);
            }
            best.get_or_insert(t / 1000.0);
        }
        if best.is_some() {
            return best;
        }
    }
    None
}

pub fn machine() -> Machine {
    let dmi = |f: &str| read(format!("/sys/class/dmi/id/{f}")).filter(|s| !s.contains("To be filled") && !s.contains("Default string"));
    let product = dmi("product_name").or_else(|| read("/sys/firmware/devicetree/base/model")).unwrap_or_default();
    Machine {
        vendor: dmi("sys_vendor").unwrap_or_default(),
        model: product.trim_end_matches('\0').to_string(),
        kernel: read("/proc/sys/kernel/osrelease").unwrap_or_default(),
        hostname: read("/proc/sys/kernel/hostname").unwrap_or_else(|| "localhost".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_lists_and_sizes() {
        assert_eq!(list_len("0-3"), 4);
        assert_eq!(list_len("0-3,8,10-11"), 7);
        assert_eq!(parse_size("48K"), 48 * 1024);
        assert_eq!(parse_size("12M"), 12 * 1024 * 1024);
    }
}
