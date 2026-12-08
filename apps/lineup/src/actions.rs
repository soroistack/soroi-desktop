#![cfg_attr(target_os = "macos", allow(dead_code, unused_imports))]

use std::sync::mpsc::Sender;
use std::time::Duration;

use eframe::egui;

use crate::demo;
use crate::hypr::ctl::{self, Provider};
use crate::hypr::lua;
use crate::hypr::model::Monitor;
use crate::hypr::sidecar;
use crate::layout::{self, R, Setup};
use crate::screens::{self, Backend, gnome};

pub enum Job {
    /// Sends the setups to Hyprland. `revert` only changes the message.
    Apply { setups: Vec<(String, Setup)>, revert: bool },
    Save,
    Forget { file: &'static str, output: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Applied,
    Reverted,
    Saved,
    Forgot,
}

pub struct Outcome {
    pub kind: Kind,
    pub ok: bool,
    pub title: String,
    pub detail: String,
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

#[cfg(target_os = "macos")]
fn run(job: Job) -> Outcome {
    use crate::hypr::mac;
    match job {
        Job::Apply { setups, revert } => {
            let kind = if revert { Kind::Reverted } else { Kind::Applied };
            match mac::apply(&setups) {
                Ok(note) if note.is_empty() => Outcome { kind, ok: true, title: String::new(), detail: String::new() },
                Ok(note) => Outcome { kind, ok: false, title: "macOS changed the layout".into(), detail: note },
                Err(e) => Outcome { kind, ok: false, title: "Could not apply".into(), detail: e },
            }
        }
        Job::Save => match mac::save() {
            Ok(()) => Outcome { kind: Kind::Saved, ok: true, title: "Layout saved".into(), detail: "macOS keeps it after login".into() },
            Err(e) => Outcome { kind: Kind::Saved, ok: false, title: "Could not save".into(), detail: e },
        },
        Job::Forget { .. } => Outcome { kind: Kind::Forgot, ok: true, title: "Forgotten".into(), detail: String::new() },
    }
}

#[cfg(not(target_os = "macos"))]
fn run(job: Job) -> Outcome {
    match job {
        Job::Apply { setups, revert } => {
            let kind = if revert { Kind::Reverted } else { Kind::Applied };
            let backend = screens::current();
            let result = if backend == Backend::Hyprland { apply(&setups) } else { apply_other(backend, &setups) };
            match result {
                Ok(warn) if warn.is_empty() => Outcome { kind, ok: true, title: String::new(), detail: String::new() },
                Ok(warn) => Outcome { kind, ok: false, title: format!("{} changed the layout", backend.name()), detail: warn },
                Err(e) => Outcome { kind, ok: false, title: "Could not apply".into(), detail: e },
            }
        }
        Job::Save if screens::current() != Backend::Hyprland => save_other(screens::current()),
        Job::Save => {
            if ctl::provider() != Provider::Lua {
                return Outcome {
                    kind: Kind::Saved,
                    ok: false,
                    title: "Not saved".into(),
                    detail: "Lineup saves layouts for hyprland.lua only. This layout lasts until you log out.".into(),
                };
            }
            let dir = sidecar::hypr_dir();
            let result = ctl::monitors().and_then(|live| {
                sidecar::persist(&dir, &live, &|| {
                    ctl::reload()?;
                    std::thread::sleep(Duration::from_millis(1500));
                    ctl::monitors()
                })
            });
            match result {
                Ok(s) => {
                    let mut detail = home_path(&s.path);
                    if s.changed_config {
                        detail.push_str(", required from hyprland.lua");
                    }
                    Outcome { kind: Kind::Saved, ok: true, title: "Layout saved".into(), detail }
                }
                Err(e) => Outcome { kind: Kind::Saved, ok: false, title: "Could not save".into(), detail: e },
            }
        }
        Job::Forget { file, output } => match sidecar::forget(&sidecar::hypr_dir(), file, &output) {
            Ok(()) => Outcome { kind: Kind::Forgot, ok: true, title: "Forgotten".into(), detail: short(&output) },
            Err(e) => Outcome { kind: Kind::Forgot, ok: false, title: "Could not forget".into(), detail: e },
        },
    }
}

fn short(output: &str) -> String {
    output.strip_prefix("desc:").unwrap_or(output).to_string()
}

fn home_path(p: &std::path::Path) -> String {
    match dirs::home_dir().and_then(|h| p.strip_prefix(h).ok().map(|r| r.to_path_buf())) {
        Some(r) => format!("~/{}", r.display()),
        None => p.display().to_string(),
    }
}

fn send(m: &Monitor, all: &[Monitor], s: &Setup, lua_ok: bool) -> Result<(), String> {
    let r = if lua_ok { ctl::eval(&lua::spec(&lua::output_id(m, all), s, true)) } else { ctl::keyword(&lua::keyword(&m.name, s)) };
    r.map_err(|e| format!("{}: {e}", m.name))
}

/// Turns screens off first when another one stays on, so their room is free. When every screen
/// that is on now turns off (laptop to desk), the new ones turn on first, so the session never has none.
/// Returns a note when Hyprland ended up with something else.
fn apply(setups: &[(String, Setup)]) -> Result<String, String> {
    let live = ctl::monitors()?;
    let lua_ok = ctl::provider() != Provider::Hyprlang;
    let find = |n: &str| live.iter().find(|m| m.name == n);
    let target = |n: &str| setups.iter().find(|(m, _)| m == n).map(|(_, s)| s);
    if !setups.iter().any(|(_, s)| s.placed()) {
        return Err("At least one screen must stay on.".into());
    }
    for (n, _) in setups {
        if find(n).is_none() {
            return Err(format!("{n} was unplugged. Check the layout again."));
        }
    }
    let keep_on = live.iter().any(|m| !m.disabled && m.mirror_of.is_none() && target(&m.name).is_some_and(Setup::placed));
    let leaving: Vec<&Monitor> = live
        .iter()
        .filter(|m| !m.disabled && target(&m.name).is_some_and(|s| !s.placed()))
        .collect();
    let offs: Vec<(&Monitor, &Setup)> =
        setups.iter().filter(|(_, s)| !s.on).filter_map(|(n, s)| find(n).filter(|m| !m.disabled).map(|m| (m, s))).collect();
    if keep_on {
        for (m, s) in &offs {
            send(m, &live, s, lua_ok)?;
        }
    }
    let current: Vec<(String, R)> = live
        .iter()
        .filter(|m| !m.disabled && m.mirror_of.is_none() && !leaving.iter().any(|l| l.name == m.name))
        .map(|m| (m.name.clone(), Setup::of(m).rect()))
        .collect();
    let targets: Vec<(String, R)> = setups.iter().filter(|(_, s)| s.placed()).map(|(n, s)| (n.clone(), s.rect())).collect();
    let changed = |n: &str| find(n).is_some_and(|m| target(n).is_some_and(|s| !s.same_look(&Setup::of(m))));
    for (n, x, y) in layout::plan_moves(&current, &targets, &changed) {
        let (Some(m), Some(s)) = (find(&n), target(&n)) else { continue };
        send(m, &live, &Setup { x, y, ..s.clone() }, lua_ok)?;
    }
    for (n, s) in setups.iter().filter(|(_, s)| s.on && s.mirror.is_some()) {
        if let Some(m) = find(n).filter(|m| !s.same(&Setup::of(m))) {
            send(m, &live, s, lua_ok)?;
        }
    }
    if !keep_on {
        for (m, s) in &offs {
            send(m, &live, s, lua_ok)?;
        }
    }
    std::thread::sleep(Duration::from_millis(400));
    Ok(differences(setups, &ctl::monitors()?))
}

/// Sends the whole layout at once, then reads back what the desktop made of it.
fn apply_other(backend: Backend, setups: &[(String, Setup)]) -> Result<String, String> {
    if !setups.iter().any(|(_, s)| s.placed()) {
        return Err("At least one screen must stay on.".into());
    }
    let live = backend.monitors()?;
    for (n, _) in setups {
        if !live.iter().any(|m| &m.name == n) {
            return Err(format!("{n} was unplugged. Check the layout again."));
        }
    }
    backend.apply(setups, &live)?;
    std::thread::sleep(Duration::from_millis(600));
    Ok(differences(&screens::from_origin(setups), &backend.monitors()?))
}

fn save_other(backend: Backend) -> Outcome {
    let saved = |detail: &str| Outcome { kind: Kind::Saved, ok: true, title: "Layout saved".into(), detail: detail.into() };
    match backend {
        Backend::Gnome => match gnome::save() {
            Ok(()) => saved("If GNOME asks, choose Keep Changes"),
            Err(e) => Outcome { kind: Kind::Saved, ok: false, title: "Could not save".into(), detail: e },
        },
        Backend::Kde => saved("KDE keeps it by itself"),
        _ => Outcome {
            kind: Kind::Saved,
            ok: false,
            title: "Kept until you log out".into(),
            detail: format!("Lineup cannot save layouts for {} yet. Put them in its config to keep them.", backend.name()),
        },
    }
}

/// Notes where the desktop's layout differs from the one Lineup sent.
fn differences(setups: &[(String, Setup)], after: &[Monitor]) -> String {
    let mut notes = Vec::new();
    for (n, s) in setups {
        let Some(m) = after.iter().find(|m| &m.name == n) else { continue };
        let got = Setup::of(m);
        if got.on != s.on {
            notes.push(format!("{n} is {}", if got.on { "still on" } else { "off" }));
        } else if s.placed() && (got.x, got.y) != (s.x, s.y) {
            notes.push(format!("{n} sits at {}, {}", got.x, got.y));
        } else if s.on && !got.mode.same_res(&s.mode) {
            notes.push(format!("{n} runs {}x{}", got.mode.w, got.mode.h));
        } else if s.on && (got.scale - s.scale).abs() > 0.01 {
            notes.push(format!("{n} picked scale {}", layout::scale_label(got.scale)));
        }
    }
    notes.join(", ")
}

fn run_demo(d: &demo::Shared, job: Job) -> Outcome {
    std::thread::sleep(Duration::from_millis(350));
    let mut d = d.lock().unwrap_or_else(|e| e.into_inner());
    match job {
        Job::Apply { setups, revert } => {
            demo::apply(&mut d, &setups);
            let kind = if revert { Kind::Reverted } else { Kind::Applied };
            Outcome { kind, ok: true, title: String::new(), detail: String::new() }
        }
        Job::Save => Outcome {
            kind: Kind::Saved,
            ok: true,
            title: "Layout saved".into(),
            detail: format!("~/.config/hypr/{}", sidecar::FILE),
        },
        Job::Forget { output, .. } => {
            d.remembered.retain(|r| r.output != output);
            Outcome { kind: Kind::Forgot, ok: true, title: "Forgotten".into(), detail: short(&output) }
        }
    }
}
