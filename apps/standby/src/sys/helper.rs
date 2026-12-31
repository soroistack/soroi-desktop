//! The part that runs as root, through `pkexec standby --apply-system key=value...`.
//! It takes only known keys with checked values and writes only its two drop-in files.

use std::fs;
use std::path::Path;
use std::process::Command;

use crate::model::{LID_VALID, Lid, Limit, LimitRange, Profile};
use crate::sys::{battery, cpu, logind, memory, tlp};

/// Both profiles, then the battery and its limit (None charges to full).
pub type TlpPart = (Profile, Profile, Option<(String, Option<Limit>)>);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Request {
    /// The TLP drop-in: both profiles and the limit for one battery (None charges to full).
    pub tlp: Option<TlpPart>,
    pub lid: Option<Lid>,
    pub cpu_watts: Option<Option<u32>>,
    pub zram_tuned: Option<bool>,
    /// Switch the profile now, until the next plug or unplug.
    pub now: Option<Profile>,
    /// Charge this battery to full once.
    pub fullcharge: Option<String>,
}

fn battery_ok(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() == 4 && b[..3].iter().all(u8::is_ascii_uppercase) && b[3].is_ascii_digit() && Path::new("/sys/class/power_supply").join(name).exists()
}

fn lid_ok(v: &str) -> Result<String, String> {
    if LID_VALID.contains(&v) { Ok(v.to_string()) } else { Err(format!("unknown lid action {v}")) }
}

impl Request {
    pub fn to_args(&self) -> Vec<String> {
        let mut a = Vec::new();
        if let Some((ac, bat, charge)) = &self.tlp {
            a.push(format!("profile-ac={}", ac.key()));
            a.push(format!("profile-bat={}", bat.key()));
            if let Some((b, l)) = charge {
                a.push(match l {
                    Some(l) => format!("charge={b}:{}-{}", l.start, l.stop),
                    None => format!("charge={b}:off"),
                });
            }
        }
        if let Some(l) = &self.lid {
            a.push(format!("lid={}", l.battery));
            a.push(format!("lid-ac={}", l.plugged));
            a.push(format!("lid-docked={}", l.docked));
        }
        if let Some(w) = self.cpu_watts {
            a.push(w.map_or("cpu-watts=firmware".into(), |w| format!("cpu-watts={w}")));
        }
        if let Some(on) = self.zram_tuned {
            a.push(format!("zram-tuned={on}"));
        }
        if let Some(p) = self.now {
            a.push(format!("now={}", p.key()));
        }
        if let Some(b) = &self.fullcharge {
            a.push(format!("fullcharge={b}"));
        }
        a
    }

    pub fn parse(args: &[String]) -> Result<Request, String> {
        let (mut ac, mut bat, mut charge) = (None, None, None);
        let (mut lb, mut lp, mut ld) = (None, None, None);
        let mut r = Request::default();
        for a in args {
            let (k, v) = a.split_once('=').ok_or(format!("bad argument {a}"))?;
            let profile = || Profile::from_key(v).filter(|p| p.key() == v).ok_or(format!("unknown profile {v}"));
            match k {
                "profile-ac" => ac = Some(profile()?),
                "profile-bat" => bat = Some(profile()?),
                "now" => r.now = Some(profile()?),
                "charge" => {
                    let (b, l) = v.split_once(':').ok_or("charge needs BATTERY:START-STOP or BATTERY:off")?;
                    if !battery_ok(b) {
                        return Err(format!("unknown battery {b}"));
                    }
                    let limit = if l == "off" {
                        None
                    } else {
                        let (s, e) = l.split_once('-').ok_or("charge needs START-STOP")?;
                        let lim = Limit { start: s.parse().map_err(|_| "bad start")?, stop: e.parse().map_err(|_| "bad stop")? };
                        if lim.stop > 100 || lim.start >= lim.stop {
                            return Err(format!("bad charge limit {l}"));
                        }
                        Some(lim)
                    };
                    charge = Some((b.to_string(), limit));
                }
                "fullcharge" if battery_ok(v) => r.fullcharge = Some(v.to_string()),
                "cpu-watts" if v == "firmware" => r.cpu_watts = Some(None),
                "cpu-watts" => {
                    let watts = cpu::WATTS.into_iter().find(|w| w.to_string() == v).ok_or(format!("unknown CPU limit {v}"))?;
                    r.cpu_watts = Some(Some(watts));
                }
                "zram-tuned" => r.zram_tuned = Some(v.parse().map_err(|_| format!("bad argument {a}"))?),
                "lid" => lb = Some(lid_ok(v)?),
                "lid-ac" => lp = Some(lid_ok(v)?),
                "lid-docked" => ld = Some(lid_ok(v)?),
                _ => return Err(format!("bad argument {a}")),
            }
        }
        match (ac, bat) {
            (Some(ac), Some(bat)) => r.tlp = Some((ac, bat, charge)),
            (None, None) if charge.is_none() => {}
            _ => return Err("profile-ac and profile-bat go together".into()),
        }
        match (lb, lp, ld) {
            (Some(battery), Some(plugged), Some(docked)) => r.lid = Some(Lid { battery, plugged, docked }),
            (None, None, None) => {}
            _ => return Err("lid, lid-ac and lid-docked go together".into()),
        }
        Ok(r)
    }
}

fn tlp_bin() -> &'static str {
    if Path::new("/usr/bin/tlp").exists() { "/usr/bin/tlp" } else { "/usr/sbin/tlp" }
}

fn run(args: &[&str]) -> Result<(), String> {
    let out = Command::new(args[0]).args(&args[1..]).output().map_err(|e| format!("{}: {e}", args[0]))?;
    if out.status.success() {
        return Ok(());
    }
    let text = format!("{}\n{}", String::from_utf8_lossy(&out.stderr), String::from_utf8_lossy(&out.stdout));
    let msg = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("failed");
    Err(format!("{}: {msg}", args.join(" ")))
}

/// Writes `text` to `path` only when it changed. Returns true when it wrote.
fn put(path: &str, text: &str, dry: bool) -> Result<bool, String> {
    if fs::read_to_string(path).ok().as_deref() == Some(text) {
        return Ok(false);
    }
    if dry {
        println!("--- {path}\n{text}");
        return Ok(true);
    }
    let p = Path::new(path);
    if let Some(dir) = p.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let tmp = p.with_extension("standby-tmp");
    fs::write(&tmp, text).map_err(|e| format!("{}: {e}", tmp.display()))?;
    fs::rename(&tmp, p).map_err(|e| format!("{path}: {e}"))?;
    Ok(true)
}

/// Turns a firmware limit off. TLP leaves the battery as it is when its config has no thresholds.
fn charge_to_full(name: &str, dry: bool) -> Result<(), String> {
    let dir = Path::new("/sys/class/power_supply").join(name);
    let Some(b) = battery::read_battery(&dir) else { return Ok(()) };
    let mut writes: Vec<(&str, String)> = Vec::new();
    match (&b.charge_types, b.thresholds) {
        (Some((all, mode)), _) if mode == "Custom" => {
            let next = ["Standard", "Adaptive", "Fast"].into_iter().find(|m| all.iter().any(|a| a == m)).unwrap_or("Standard");
            writes.push(("charge_types", next.into()));
        }
        (None, Some(t)) if t.stop < 100 => {
            // Stop first, so the start never goes over it.
            writes.push(("charge_control_end_threshold", "100".into()));
            if b.range.is_some_and(|r| r.has_start) {
                writes.push(("charge_control_start_threshold", LimitRange::GENERIC.start_min.to_string()));
            }
        }
        _ => {}
    }
    for (f, v) in writes {
        if dry {
            println!("write {v} to {}", dir.join(f).display());
        } else {
            fs::write(dir.join(f), &v).map_err(|e| format!("{f}: {e}"))?;
        }
    }
    Ok(())
}

/// Applies the request. With `dry`, prints what it would do and changes nothing.
pub fn apply(r: &Request, dry: bool) -> Result<Vec<String>, String> {
    let mut done = Vec::new();
    let tlp = tlp_bin();
    if let Some((ac, bat, charge)) = &r.tlp {
        let limit = charge.as_ref().and_then(|(b, l)| l.map(|l| (b.as_str(), l)));
        if put(tlp::DROP_IN, &tlp::render(*ac, *bat, limit), dry)? {
            if dry {
                println!("run {tlp} start");
            } else {
                run(&[tlp, "start"])?;
            }
            done.push("TLP settings".to_string());
        }
        if let Some((b, None)) = charge {
            charge_to_full(b, dry)?;
        }
    }
    if let Some(lid) = &r.lid
        && put(logind::DROP_IN, &logind::render(lid), dry)?
    {
        if dry {
            println!("run systemctl reload systemd-logind");
        } else {
            run(&["systemctl", "reload", "systemd-logind"])?;
        }
        done.push("lid actions".to_string());
    }
    if let Some(watts) = r.cpu_watts {
        let firmware = cpu::read().ok_or("this CPU has no power limit to change")?.firmware;
        let limit = format!("{}000000", watts.unwrap_or(firmware));
        if let Some(w) = watts {
            put(cpu::RULE, &cpu::render(firmware, w), dry)?;
        }
        if dry {
            println!("write {limit} to {}", cpu::LIMIT_FILE);
        } else {
            fs::write(cpu::LIMIT_FILE, limit).map_err(|e| format!("CPU power limit: {e}"))?;
        }
        if watts.is_none() && Path::new(cpu::RULE).exists() {
            if dry {
                println!("remove {}", cpu::RULE);
            } else {
                fs::remove_file(cpu::RULE).map_err(|e| format!("{}: {e}", cpu::RULE))?;
            }
        }
        done.push("CPU power limit".to_string());
    }
    if let Some(on) = r.zram_tuned {
        if on {
            put(memory::DROP_IN, &memory::render(), dry)?;
        } else if dry {
            println!("remove {}", memory::DROP_IN);
        } else {
            fs::remove_file(memory::DROP_IN).map_err(|e| format!("{}: {e}", memory::DROP_IN))?;
        }
        for k in &memory::KEYS {
            let pair = format!("{}={}", k.name, if on { k.zram } else { k.kernel });
            if dry {
                println!("run sysctl -w {pair}");
            } else {
                run(&["sysctl", "-w", &pair])?;
            }
        }
        done.push("swap settings".to_string());
    }
    if let Some(p) = r.now {
        if dry {
            println!("run {tlp} {}", p.command());
        } else {
            run(&[tlp, p.command()])?;
        }
        done.push(format!("{} now", p.label()));
    }
    if let Some(b) = &r.fullcharge {
        if dry {
            println!("run {tlp} fullcharge {b}");
        } else {
            run(&[tlp, "fullcharge", b])?;
        }
        done.push("full charge once".to_string());
    }
    Ok(done)
}

/// The `--apply-system` and `--print-system` entry. Returns the exit code.
pub fn main(args: &[String], dry: bool) -> i32 {
    let r = match Request::parse(args) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("standby: {e}");
            return 2;
        }
    };
    if !dry && unsafe { libc::geteuid() } != 0 {
        eprintln!("standby: --apply-system needs root. Standby runs it through pkexec.");
        return 1;
    }
    match apply(&r, dry) {
        Ok(done) => {
            println!("{}", if done.is_empty() { "nothing to change".to_string() } else { done.join(", ") });
            0
        }
        Err(e) => {
            eprintln!("standby: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn request_round_trips() {
        let r = Request {
            tlp: Some((Profile::Performance, Profile::PowerSaver, None)),
            lid: Some(Lid { battery: "suspend".into(), plugged: "lock".into(), docked: "ignore".into() }),
            cpu_watts: Some(Some(35)),
            zram_tuned: Some(true),
            now: Some(Profile::Balanced),
            fullcharge: None,
        };
        assert_eq!(Request::parse(&r.to_args()).unwrap(), r);
    }

    #[test]
    fn rejects_unknown_values() {
        assert!(Request::parse(&args("profile-ac=PRF")).is_err());
        assert!(Request::parse(&args("profile-ac=AC profile-bat=BAL")).is_err());
        assert!(Request::parse(&args("lid=rm lid-ac=suspend lid-docked=ignore")).is_err());
        assert!(Request::parse(&args("lid=suspend")).is_err());
        assert!(Request::parse(&args("now=PRF;reboot")).is_err());
        assert!(Request::parse(&args("fullcharge=../../x")).is_err());
        assert!(Request::parse(&args("charge=BAT0:90-80 profile-ac=PRF profile-bat=BAL")).is_err());
        assert!(Request::parse(&args("cpu-watts=200")).is_err());
        assert!(Request::parse(&args("extra=1")).is_err());
    }
}
