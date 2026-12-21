//! One thread does all reads and writes, in order, so two changes never write the same file at once.
//! In demo mode it changes nothing on this machine.

use std::sync::mpsc::{self, Receiver, Sender};

use eframe::egui;

use crate::demo;
use crate::state::{self, Snapshot};
use crate::sys::apps::Cat;
use crate::sys::hypr::{self, Input, Provider, Sidecar};
use crate::sys::light::{self, Control, Night};
use crate::sys::network::{self, Network};
use crate::sys::{Paths, gtk, qt, run, shortcuts};

#[derive(Clone, Debug)]
pub enum Change {
    Gtk(gtk::Set),
    Qt(qt::Set),
    /// GTK and Qt both: the icon theme and fonts.
    Icons(String),
    Font { mono: bool, family: String, size: f32 },
    Cursor { theme: String, size: u32 },
    Input(Input),
    Brightness(Control, u32),
    /// Shows a temperature while the slider moves, without saving.
    NightPreview(u32),
    Night(Night),
    Default(Cat, String),
    /// The shortcuts are in the sidecar.
    Shortcuts,
    InstallSunset,
    Dns { uuid: String, device: String, servers: Vec<String> },
}

pub enum Job {
    Read,
    Network,
    PublicIp,
    Apply { change: Change, sidecar: Box<Sidecar> },
}

pub enum Msg {
    Snapshot(Box<Snapshot>),
    /// External screens come later: DDC reads are slow.
    Screens(Vec<light::Screen>),
    Network(Result<Network, String>),
    PublicIp(Result<String, String>),
    Done { ok: bool, title: String, detail: String, reread: bool },
}

pub fn spawn(ctx: egui::Context, paths: Paths, demo: bool) -> (Sender<Job>, Receiver<Msg>) {
    let (tx, jobs) = mpsc::channel::<Job>();
    let (out, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let send = |m: Msg| {
            let _ = out.send(m);
            ctx.request_repaint();
        };
        let mut provider = Provider::Missing;
        while let Ok(first) = jobs.recv() {
            let mut batch = vec![first];
            batch.extend(jobs.try_iter());
            for job in coalesce(batch) {
                match job {
                    Job::Read => {
                        if demo {
                            send(Msg::Snapshot(Box::new(demo::snapshot())));
                            continue;
                        }
                        let s = state::read(&paths);
                        provider = s.provider;
                        send(Msg::Snapshot(Box::new(s)));
                        send(Msg::Screens(light::externals()));
                    }
                    Job::Network => send(Msg::Network(network::read())),
                    // On its own thread: a slow network must not hold back a save.
                    Job::PublicIp => {
                        let (out, ctx) = (out.clone(), ctx.clone());
                        std::thread::spawn(move || {
                            let _ = out.send(Msg::PublicIp(if demo { Ok(demo::PUBLIC_IP.into()) } else { network::public_ip() }));
                            ctx.request_repaint();
                        });
                    }
                    Job::Apply { change, sidecar } => {
                        let quiet = matches!(change, Change::Brightness(..) | Change::NightPreview(_));
                        let reread = !demo && matches!(change, Change::InstallSunset | Change::Shortcuts);
                        let res = if demo { Ok(demo::done(&change)) } else { apply(&paths, provider, &change, &sidecar) };
                        match res {
                            Ok(_) if quiet => {}
                            Ok(detail) => send(Msg::Done { ok: true, title: "Saved".into(), detail, reread }),
                            Err(e) => send(Msg::Done { ok: false, title: "Could not save".into(), detail: e, reread: true }),
                        }
                    }
                }
            }
        }
    });
    (tx, rx)
}

/// Keeps only the last of the slider moves that queue up while a slow one runs.
fn coalesce(batch: Vec<Job>) -> Vec<Job> {
    let mut out: Vec<Job> = Vec::new();
    for job in batch {
        let replace = out.iter().rposition(|j| match (j, &job) {
            (Job::Apply { change: Change::Brightness(a, _), .. }, Job::Apply { change: Change::Brightness(b, _), .. }) => a == b,
            (Job::Apply { change: Change::NightPreview(_), .. }, Job::Apply { change: Change::NightPreview(_), .. }) => true,
            (Job::Read, Job::Read) | (Job::Network, Job::Network) => true,
            _ => false,
        });
        match replace {
            Some(i) => {
                out.remove(i);
                out.push(job);
            }
            None => out.push(job),
        }
    }
    out
}

/// Writes tailor.lua when there is a hyprland.lua to load it. Without one, settings last for this session.
fn save_hypr(paths: &Paths, provider: Provider, s: &Sidecar) -> Result<String, String> {
    let has_lua = hypr::hypr_dir(&paths.config).join("hyprland.lua").is_file();
    if provider == Provider::Hyprlang || !has_lua {
        return Ok("For this session. Saving needs a hyprland.lua config".into());
    }
    hypr::save(&paths.config, s)?;
    Ok(String::new())
}

pub fn apply(paths: &Paths, provider: Provider, change: &Change, sidecar: &Sidecar) -> Result<String, String> {
    let live = paths.live;
    match change {
        Change::Gtk(set) => gtk::apply(paths, set).map(|_| String::new()),
        Change::Qt(set) => {
            qt::apply(paths, set)?;
            if let qt::Set::Style(_) = set {
                save_hypr(paths, provider, sidecar)?;
            }
            Ok("Qt apps pick it up when they start".into())
        }
        Change::Icons(name) => {
            gtk::apply(paths, &gtk::Set::Icons(name.clone()))?;
            qt::apply(paths, &qt::Set::Icons(name.clone()))?;
            Ok(String::new())
        }
        Change::Font { mono, family, size } => {
            let spec = crate::sys::fonts::join(family, *size);
            if *mono {
                gtk::apply(paths, &gtk::Set::Mono(spec))?;
                qt::apply(paths, &qt::Set::Mono(family.clone(), *size))?;
            } else {
                gtk::apply(paths, &gtk::Set::Font(spec))?;
                qt::apply(paths, &qt::Set::Font(family.clone(), *size))?;
            }
            Ok(String::new())
        }
        Change::Cursor { theme, size } => {
            gtk::apply(paths, &gtk::Set::Cursor(theme.clone(), *size))?;
            if live && provider != Provider::Missing {
                let hc = if sidecar.hyprcursor.is_empty() { theme } else { &sidecar.hyprcursor };
                hypr::set_cursor(hc, *size)?;
            }
            save_hypr(paths, provider, sidecar)
        }
        Change::Input(i) => {
            if live {
                hypr::apply_input(provider, i)?;
            }
            save_hypr(paths, provider, sidecar)
        }
        Change::Brightness(kind, p) => {
            if live {
                soroi_desktop_brightness::set(kind, *p)?;
            }
            Ok(String::new())
        }
        Change::NightPreview(k) => {
            if live {
                light::preview(*k);
            }
            Ok(String::new())
        }
        Change::Night(n) => {
            light::save_night(paths, n)?;
            let note = save_hypr(paths, provider, sidecar)?;
            if !light::sunset_installed() {
                return Ok("Install hyprsunset to turn it on".into());
            }
            if live {
                light::restart_sunset(provider, n)?;
            }
            Ok(note)
        }
        Change::Default(cat, id) => crate::sys::apps::set(paths, *cat, id).map(|_| String::new()),
        Change::Shortcuts => {
            let file = hypr::hypr_dir(&paths.config).join(hypr::FILE);
            let old = std::fs::read_to_string(&file).ok();
            hypr::save(&paths.config, sidecar)?;
            if live && let Err(e) = shortcuts::apply(&sidecar.shortcuts) {
                // Put back the file that worked, so Hyprland shows no config error.
                crate::sys::ini::write(&file, &old.unwrap_or_default())?;
                run("hyprctl", &["reload", "config-only"])?;
                return Err(e);
            }
            Ok(String::new())
        }
        Change::InstallSunset => {
            run("pkexec", &["pacman", "-S", "--needed", "--noconfirm", "hyprsunset"])?;
            let night = light::read_night(paths);
            if live && night.mode != light::Mode::Off {
                light::restart_sunset(provider, &night)?;
            }
            Ok("hyprsunset is installed".into())
        }
        Change::Dns { uuid, device, servers } => {
            if live { network::set_dns(uuid, device, servers) } else { Ok(String::new()) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys::hypr::Input;
    use crate::sys::light::Mode;

    #[test]
    fn applies_each_change_to_its_files() {
        let dir = std::env::temp_dir().join(format!("tailor-worker-{}", std::process::id()));
        let paths = Paths { config: dir.clone(), home: dir.clone(), live: false };
        std::fs::create_dir_all(dir.join("hypr")).unwrap();
        std::fs::write(dir.join("hypr/hyprland.lua"), "hl.config({ input = { kb_layout = \"us\" } })\n").unwrap();
        let mut side = Sidecar {
            input: Input::default(),
            cursor: "Adwaita".into(),
            cursor_size: 24,
            hyprcursor: String::new(),
            qt_style: "kvantum".into(),
            night_light: false,
            shortcuts: Vec::new(),
        };
        let run = |c: Change, s: &Sidecar| apply(&paths, Provider::Missing, &c, s).unwrap();
        run(Change::Gtk(gtk::Set::Theme("Nordic".into())), &side);
        run(Change::Icons("Papirus".into()), &side);
        run(Change::Font { mono: true, family: "JetBrains Mono".into(), size: 10.5 }, &side);
        side.cursor = "Bibata".into();
        run(Change::Cursor { theme: "Bibata".into(), size: 24 }, &side);
        side.input.kb_layout = "ee,us".into();
        run(Change::Input(side.input.clone()), &side);
        side.night_light = true;
        run(Change::Night(Night { mode: Mode::Always, ..Night::default() }), &side);
        run(Change::Default(Cat::Browser, "firefox.desktop".into()), &side);
        side.shortcuts = vec![shortcuts::Shortcut {
            keys: "SUPER + E".into(),
            command: "nautilus".into(),
            app: "org.gnome.Nautilus.desktop".into(),
            replaces: true,
        }];
        run(Change::Shortcuts, &side);
        assert_eq!(shortcuts::read(&dir), side.shortcuts);
        // Another page's save keeps them.
        run(Change::Input(side.input.clone()), &side);
        assert_eq!(shortcuts::read(&dir), side.shortcuts);
        run(Change::Brightness(Control::Demo, 50), &side);

        let read = |f: &str| std::fs::read_to_string(dir.join(f)).unwrap();
        assert!(read("gtk-3.0/settings.ini").contains("gtk-theme-name=Nordic"));
        assert!(read("gtk-4.0/settings.ini").contains("gtk-icon-theme-name=Papirus"));
        assert!(read("qt6ct/qt6ct.conf").contains("icon_theme=Papirus"));
        assert!(read("qt6ct/qt6ct.conf").contains("fixed=\"JetBrains Mono,10.5,"));
        assert!(read("gtk-3.0/settings.ini").contains("gtk-cursor-theme-name=Bibata"));
        let lua = read("hypr/tailor.lua");
        assert!(lua.contains("hl.env(\"XCURSOR_THEME\", \"Bibata\")"));
        assert!(lua.contains("kb_layout = \"ee,us\""));
        assert!(lua.contains("hl.exec_cmd(\"hyprsunset\")"));
        assert!(read("hypr/hyprland.lua").ends_with("require(\"tailor\")\n"));
        assert!(read("hypr/hyprsunset.conf").starts_with("# Written by Tailor. Mode: always"));
        assert!(read("mimeapps.list").contains("x-scheme-handler/https=firefox.desktop;"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
