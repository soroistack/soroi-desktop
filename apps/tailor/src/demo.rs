//! `--demo`: made-up settings for screenshots. Icon, cursor and font previews still need real files,
//! so those lists come from this machine. Changes stay in memory.

use std::path::{Path, PathBuf};

use crate::state::Snapshot;
use crate::sys::claude::{Claude, Request, Tool};
use crate::sys::gtk::{self, Hinting, Scheme, Smoothing, Swatch, Theme};
use crate::sys::hypr::{Input, Provider};
use crate::sys::light::{Control, Mode, Night, Screen, State};
use crate::sys::network::{Connection, Network};
use crate::sys::qt::{self, Style};
use crate::sys::xkb::Catalog;
use crate::sys::shortcuts::{Bind, Shortcut};
use crate::sys::{Paths, apps, cursor, fonts, icons};
use crate::worker::Change;

pub const PUBLIC_IP: &str = "203.0.113.24";
pub const ROUTER: &str = "192.168.1.1";

fn sw(bg: u32, fg: u32, accent: u32, view: u32) -> Option<Swatch> {
    let c = |v: u32| [(v >> 16) as u8, (v >> 8) as u8, v as u8];
    Some(Swatch { bg: c(bg), fg: c(fg), accent: c(accent), view: c(view) })
}

fn theme(name: &str, swatch: Option<Swatch>) -> Theme {
    Theme { name: name.into(), swatch }
}

pub fn snapshot() -> Snapshot {
    let paths = Paths::system();
    let gtk_themes = vec![
        theme("Adwaita", sw(0xfafafa, 0x323238, 0x3584e4, 0xffffff)),
        theme("Adwaita-dark", sw(0x222226, 0xffffff, 0x3584e4, 0x1d1d20)),
        theme("Catppuccin-Mocha", sw(0x1e1e2e, 0xcdd6f4, 0xcba6f7, 0x181825)),
        theme("Everforest-Dark", sw(0x2d353b, 0xd3c6aa, 0xa7c080, 0x272e33)),
        theme("Gruvbox-Dark", sw(0x282828, 0xebdbb2, 0xd79921, 0x1d2021)),
        theme("Nordic", sw(0x2e3440, 0xd8dee9, 0x88c0d0, 0x3b4252)),
        theme("Orchis-Light", sw(0xf2f2f2, 0x2b2b2b, 0x1a73e8, 0xffffff)),
        theme("rose-pine-gtk", sw(0x191724, 0xe0def4, 0xc4a7e7, 0x1f1d2e)),
        theme("rose-pine-dawn-gtk", sw(0xfaf4ed, 0x575279, 0x907aa9, 0xfffaf3)),
        theme("Tokyonight-Dark", sw(0x1a1b26, 0xc0caf5, 0x7aa2f7, 0x16161e)),
    ];
    let cursors = cursor::themes(&paths.home);
    let cursor = cursors.iter().find(|c| c.xcursor).map(|c| c.name.clone()).unwrap_or_else(|| "Adwaita".into());
    let families = fonts::families();
    let pick = |want: &[&str], mono: bool| {
        want.iter()
            .find(|w| families.iter().any(|f| f.name == **w))
            .map(|w| w.to_string())
            .or_else(|| families.iter().find(|f| f.mono == mono).map(|f| f.name.clone()))
            .unwrap_or_else(|| "Sans".into())
    };
    let ui_font = pick(&["Cantarell", "Adwaita Sans", "Noto Sans", "DejaVu Sans"], false);
    let mono_font = pick(&["JetBrains Mono", "Adwaita Mono", "DejaVu Sans Mono"], true);
    let empty = Paths { config: std::env::temp_dir().join("tailor-demo-none"), home: paths.home.clone(), live: false };
    let all = apps::desktop_apps();
    let installed = apps::launchable(&all);
    let mut apps = apps::choices(&empty, &all);
    for c in &mut apps {
        c.current = c.apps.first().map(|a| a.id.clone());
    }
    let shortcut = |keys: &str, i: usize| {
        let a = apps.get(i).and_then(|c| c.apps.first())?;
        Some(Shortcut { keys: keys.into(), command: a.command.clone(), app: a.id.clone(), replaces: keys == "SUPER + E" })
    };
    let shortcuts: Vec<Shortcut> =
        [("SUPER + B", 0), ("SUPER + E", 1), ("SUPER + Return", 2), ("SUPER + SHIFT + M", 6)].iter().filter_map(|(k, i)| shortcut(k, *i)).collect();
    let bind = |keys: &str, action: &str, runs_command: bool| Bind { keys: keys.into(), action: action.into(), runs_command };
    let binds = vec![
        bind("SUPER+e", "thunar", true),
        bind("SUPER+space", "beacon", true),
        bind("SUPER+v", "beacon --clipboard", true),
        bind("SUPER+l", "loginctl lock-session", true),
        bind("print", "viewfinder", true),
        bind("SUPER+c", "hl.dsp.window.close()", false),
    ];
    Snapshot {
        gtk: gtk::Current {
            theme: "rose-pine-gtk".into(),
            icons: "Adwaita".into(),
            scheme: Scheme::Dark,
            font: fonts::join(&ui_font, 11.0),
            mono: fonts::join(&mono_font, 11.0),
            hinting: Hinting::Slight,
            smoothing: Smoothing::Grayscale,
            cursor,
            cursor_size: 24,
        },
        qt: qt::Current { style: Style::Kvantum, kvantum: "KvArcDark".into(), platform_theme: Some("qt6ct".into()), kvantum_installed: true },
        gtk_themes,
        icon_themes: icons::themes(&paths.home),
        kv_themes: qt::kvantum_themes(&paths),
        cursors,
        hyprcursor: String::new(),
        families,
        input: Input {
            kb_layout: "us,ee".into(),
            kb_variant: ",nodeadkeys".into(),
            kb_options: "grp:alt_shift_toggle,caps:escape".into(),
            tp_natural_scroll: true,
            ..Input::default()
        },
        touchpad: true,
        provider: Provider::Lua,
        wired: true,
        screens: vec![
            Screen { internal: true, label: "Built-in display".into(), detail: "eDP-1".into(), state: State::Ready { control: Control::Demo, percent: 72 } },
            Screen { internal: false, label: "DELL U2723QE".into(), detail: "DP-1".into(), state: State::Ready { control: Control::Demo, percent: 55 } },
            Screen {
                internal: false,
                label: "DELL U2723QE".into(),
                detail: "DP-3".into(),
                state: State::Blocked("This screen does not answer. Turn on DDC/CI in the screen's own menu.".into()),
            },
        ],
        night: Night { mode: Mode::Schedule, temperature: 4200, from: 21 * 60, to: 7 * 60 },
        sunset_installed: true,
        sunset_running: true,
        apps,
        can_bind: true,
        shortcuts,
        binds,
        installed: std::sync::Arc::new(installed),
        xkb: std::sync::Arc::new(Catalog::load()),
        network: Ok(Network {
            connections: vec![
                Connection {
                    name: "Home".into(),
                    uuid: Some("demo-wifi".into()),
                    device: "wlan0".into(),
                    kind: "Wi-Fi".into(),
                    ip4: vec!["192.168.1.20".into()],
                    ip6: vec!["2001:db8:4a7::20".into()],
                    dns: vec![ROUTER.into()],
                    own_dns: Vec::new(),
                },
                Connection {
                    name: "Dock".into(),
                    uuid: Some("demo-wired".into()),
                    device: "enp5s0".into(),
                    kind: "Wired".into(),
                    ip4: vec!["192.168.1.34".into()],
                    ip6: Vec::new(),
                    dns: vec!["1.1.1.1".into(), "9.9.9.9".into()],
                    own_dns: vec!["1.1.1.1".into(), "9.9.9.9".into()],
                },
            ],
            local_dns: None,
        }),
    }
}

pub fn home_folders(home: &Path) -> Vec<PathBuf> {
    ["Documents", "Downloads", "Music", "Pictures", "Projects", "Videos"].map(|f| home.join(f)).to_vec()
}

pub fn claude(home: &Path) -> Claude {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
    let tool = |name: &str, title: &str, app: &str, changes: bool| Tool { name: name.into(), title: title.into(), app: app.into(), changes };
    let request = |ago: u64, title: &str, args: &str, refused: &str| Request {
        at: now - ago,
        agent: "Claude".into(),
        title: title.into(),
        args: args.into(),
        refused: refused.into(),
    };
    Claude {
        tools: vec![
            tool("burrow_find_files", "Find files by name", "burrow", false),
            tool("burrow_search_text", "Search inside files", "burrow", false),
            tool("headroom_disk_usage", "See what fills a folder", "headroom", false),
            tool("pdf_read", "Read a PDF", "pdf", false),
            tool("dayglass_events", "Read the calendar", "dayglass", false),
            tool("viewfinder_screenshot", "Take a screenshot", "viewfinder", false),
            tool("burrow_trash", "Move files to the trash", "burrow", true),
            tool("dayglass_add_event", "Add a calendar event", "dayglass", true),
            tool("matinee_play", "Play a video on the screen", "matinee", true),
            tool("tailor_set", "Change a desktop setting", "tailor", true),
        ],
        state: "connected".into(),
        server: "https://account.soroi.dev".into(),
        allowed: ["burrow_find_files", "pdf_read", "dayglass_events", "dayglass_add_event"].map(String::from).to_vec(),
        folders: vec![home.join("Documents")],
        log: vec![
            request(40, "Read a PDF", r#"{"path":"~/Documents/üürileping 2026.pdf"}"#, ""),
            request(95, "Find files by name", r#"{"words":"üürileping"}"#, ""),
            request(7300, "Take a screenshot", "{}", "The person did not allow it."),
        ],
        ..Default::default()
    }
}

/// The toast detail a real save would show.
pub fn done(change: &Change) -> String {
    match change {
        Change::Qt(_) => "Qt apps pick it up when they start".into(),
        _ => "Demo mode: nothing changed on this machine".into(),
    }
}
