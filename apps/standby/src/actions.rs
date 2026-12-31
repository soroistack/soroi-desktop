//! Jobs that change the machine. They run on a thread and send one Outcome back.
#![cfg_attr(target_os = "macos", allow(dead_code, unused_imports))]

use std::process::Command;
use std::sync::mpsc::Sender;
use std::time::Duration;

use eframe::egui;

use crate::demo;
use crate::model::{Config, Profile};
use crate::sys::helper::Request;
use crate::sys::{awake, hypridle};

pub enum Job {
    /// `battery` is the battery the charge limit is for, when it has thresholds.
    Apply { draft: Box<Config>, live: Box<Config>, battery: Option<String>, tlp: bool },
    Now(Profile),
    FullCharge(String),
    KeepAwake(bool),
}

pub struct Outcome {
    pub ok: bool,
    pub title: String,
    pub detail: String,
}

impl Outcome {
    fn ok(title: &str, detail: impl Into<String>) -> Outcome {
        Outcome { ok: true, title: title.into(), detail: detail.into() }
    }

    fn fail(title: &str, detail: impl Into<String>) -> Outcome {
        Outcome { ok: false, title: title.into(), detail: detail.into() }
    }
}

pub fn spawn(ctx: egui::Context, tx: Sender<Outcome>, job: Job, demo: Option<demo::Shared>) {
    std::thread::spawn(move || {
        let out = match demo {
            Some(d) => run_demo(&d, job),
            None => run(job),
        };
        let _ = tx.send(out);
        ctx.request_repaint();
    });
}

/// Runs the root helper through pkexec, which shows the polkit password prompt.
#[cfg(not(target_os = "macos"))]
fn as_root(r: &Request) -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let out = Command::new("pkexec").arg("--disable-internal-agent").arg(exe).arg("--apply-system").args(r.to_args()).output().map_err(|e| format!("pkexec: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    match out.status.code() {
        Some(0) => Ok(stdout),
        Some(126) => Err("The password prompt was closed".into()),
        code => {
            let err = String::from_utf8_lossy(&out.stderr);
            if err.contains("No authentication agent") {
                return Err("No password window is running. Start your polkit agent and try again".into());
            }
            let line = err.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
            Err(if line.is_empty() { format!("pkexec exited with {code:?}") } else { line.trim_start_matches("standby: ").to_string() })
        }
    }
}

#[cfg(target_os = "macos")]
fn run(job: Job) -> Outcome {
    use crate::sys::mac;
    match job {
        Job::Apply { draft, .. } => match mac::apply(&draft) {
            Ok(()) => Outcome::ok("Applied", ""),
            Err(e) => Outcome::fail("Nothing changed", e),
        },
        Job::Now(p) => {
            let on_ac = !soroi_desktop_mac::run("pmset", &["-g", "batt"]).unwrap_or_default().contains("'Battery Power'");
            match mac::now(p, on_ac) {
                Ok(()) => Outcome::ok(p.label(), "Until you plug in or unplug"),
                Err(e) => Outcome::fail("Profile not changed", e),
            }
        }
        Job::FullCharge(_) => Outcome::fail("Charge limit still on", "macOS manages charging itself"),
        Job::KeepAwake(_) => Outcome::fail("Nothing changed", "Not available on macOS"),
    }
}

#[cfg(not(target_os = "macos"))]
fn run(job: Job) -> Outcome {
    match job {
        Job::Apply { draft, live, battery, tlp } => {
            let mut notes = Vec::new();
            if draft.idle_differs(&live) {
                if let Err(e) = hypridle::write(&draft.idle) {
                    return Outcome::fail("Idle timers not saved", e);
                }
                match hypridle::restart() {
                    Ok(n) => notes.push(n.to_string()),
                    Err(e) => return Outcome::fail("Saved, but hypridle did not restart", e),
                }
            }
            if draft.system_differs(&live) {
                let tlp_changed = draft.profile_ac != live.profile_ac || draft.profile_bat != live.profile_bat || draft.limit != live.limit;
                let profiles = draft.profile_ac.zip(draft.profile_bat).filter(|_| tlp && tlp_changed);
                // The drop-in holds the limit too, so it always goes along. Otherwise a profile change drops it.
                let charge = battery.map(|b| (b, draft.limit));
                let r = Request {
                    tlp: profiles.map(|(ac, bat)| (ac, bat, charge)),
                    lid: (draft.lid != live.lid).then(|| draft.lid.clone()),
                    cpu_watts: (draft.cpu_watts != live.cpu_watts).then_some(draft.cpu_watts),
                    zram_tuned: (draft.zram_tuned != live.zram_tuned).then_some(draft.zram_tuned),
                    ..Default::default()
                };
                if let Err(e) = as_root(&r) {
                    let title = if notes.is_empty() { "Nothing changed" } else { "Idle timers saved, the rest did not change" };
                    return Outcome::fail(title, e);
                }
            }
            Outcome::ok("Applied", notes.join(" · "))
        }
        Job::Now(p) => match as_root(&Request { now: Some(p), ..Default::default() }) {
            Ok(_) => Outcome::ok(p.label(), "Until you plug in or unplug"),
            Err(e) => Outcome::fail("Profile not changed", e),
        },
        Job::FullCharge(b) => match as_root(&Request { fullcharge: Some(b), ..Default::default() }) {
            Ok(_) => Outcome::ok("Charging to full", "The limit comes back on the next boot or Apply"),
            Err(e) => Outcome::fail("Charge limit still on", e),
        },
        Job::KeepAwake(on) => match awake::set(on) {
            Ok(()) => awake_outcome(on),
            Err(e) => Outcome::fail("Keep awake not changed", e),
        },
    }
}

fn awake_outcome(on: bool) -> Outcome {
    if on { Outcome::ok("Keeping awake", "Your idle timers are paused") } else { Outcome::ok("Idle timers are back", "") }
}

fn run_demo(d: &demo::Shared, job: Job) -> Outcome {
    std::thread::sleep(Duration::from_millis(400));
    let mut s = d.lock().unwrap_or_else(|e| e.into_inner());
    match job {
        Job::Apply { draft, .. } => {
            if let Some(b) = &mut s.battery {
                b.thresholds = draft.limit.or(b.thresholds);
                if let Some((_, mode)) = &mut b.charge_types {
                    *mode = if draft.limit.is_some() { "Custom" } else { "Standard" }.into();
                }
            }
            if let Some(c) = &mut s.cpu {
                c.chosen = draft.cpu_watts;
                c.now = draft.cpu_watts.unwrap_or(c.firmware);
            }
            s.config = *draft;
            Outcome::ok("Applied", "Demo: nothing on this machine changed")
        }
        Job::Now(p) => {
            s.tlp.now = Some((p, true));
            Outcome::ok(p.label(), "Demo: nothing on this machine changed")
        }
        Job::FullCharge(_) => {
            s.config.limit = None;
            Outcome::ok("Charging to full", "Demo: nothing on this machine changed")
        }
        Job::KeepAwake(on) => {
            s.awake = on;
            awake_outcome(on)
        }
    }
}
