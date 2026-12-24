//! Session and power commands, and the built-in pages.

use crate::items::{Accent, Action, Item, Page, Run, Visual};
use crate::theme::parts::Icon;

fn cmd(argv: &[&str]) -> Run {
    Run::Command(argv.iter().map(|s| s.to_string()).collect())
}

fn confirm(title: &str, body: &str, verb: &str, run: Run) -> Run {
    Run::Confirm { title: title.into(), body: body.into(), verb: verb.into(), run: Box::new(run) }
}

/// A System Events command, such as `restart` or `log out`. macOS asks open apps to save first.
fn system_events(verb: &str) -> Run {
    cmd(&["osascript", "-e", &format!("tell application \"System Events\" to {verb}")])
}

/// The lock, sleep, restart, shut down and log out commands of this system.
struct Power {
    lock: Run,
    suspend: Run,
    reboot: Run,
    shutdown: Run,
    logout: Run,
}

fn power() -> Power {
    if cfg!(target_os = "macos") {
        // Turning the display off locks the Mac when "Require password" is on, which is the default.
        return Power {
            lock: cmd(&["pmset", "displaysleepnow"]),
            suspend: cmd(&["pmset", "sleepnow"]),
            reboot: system_events("restart"),
            shutdown: system_events("shut down"),
            logout: system_events("log out"),
        };
    }
    Power {
        lock: cmd(&["loginctl", "lock-session"]),
        suspend: cmd(&["systemctl", "suspend"]),
        reboot: cmd(&["systemctl", "reboot"]),
        shutdown: cmd(&["systemctl", "poweroff"]),
        logout: log_out(),
    }
}

/// Ends the session. Hyprland gets its own exit dispatcher, other desktops a logind request.
fn log_out() -> Run {
    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() {
        cmd(&["hyprctl", "dispatch", "hl.dsp.exit()"])
    } else {
        let session = std::env::var("XDG_SESSION_ID").unwrap_or_default();
        cmd(&["loginctl", "terminate-session", &session])
    }
}

fn command(id: &str, title: &str, sub: &str, keywords: &[&str], icon: Icon, accent: Accent, run: Run) -> Item {
    Item {
        id: id.into(),
        title: title.into(),
        subtitle: sub.into(),
        keywords: keywords.iter().map(|k| k.to_string()).collect(),
        visual: Visual::Glyph(icon, accent),
        kind: "Command",
        actions: vec![Action::new(title, icon, run).hint("Enter")],
    }
}

pub fn items() -> Vec<Item> {
    let p = power();
    vec![
        command(
            "claude:ask",
            "Ask Claude",
            "Chat with Claude",
            &["ai", "chat", "question"],
            Icon::Sparkle,
            Accent::Iris,
            Run::AskClaude(String::new()),
        ),
        command("system:lock", "Lock Screen", "", &["lock"], Icon::Lock, Accent::Pine, p.lock),
        command("system:suspend", "Suspend", "", &["sleep"], Icon::Moon, Accent::Foam, p.suspend),
        command(
            "system:reboot",
            "Restart",
            "",
            &["reboot"],
            Icon::Restart,
            Accent::Gold,
            confirm("Restart the computer?", "Open apps close. Unsaved work is lost.", "Restart", p.reboot),
        ),
        command(
            "system:shutdown",
            "Shut Down",
            "",
            &["power off", "poweroff", "turn off"],
            Icon::Power,
            Accent::Love,
            confirm("Shut down the computer?", "Open apps close. Unsaved work is lost.", "Shut Down", p.shutdown),
        ),
        command(
            "system:logout",
            "Log Out",
            "",
            &["logout", "sign out", "exit"],
            Icon::LogOut,
            Accent::Rose,
            confirm("Log out?", "Open apps close. Unsaved work is lost.", "Log Out", p.logout),
        ),
        command(
            "beacon:theme",
            "Change Theme",
            "Beacon",
            &["theme", "colors", "appearance", "dark", "light"],
            Icon::Palette,
            Accent::Iris,
            Run::Page(Page::Theme),
        ),
        command(
            "beacon:report-bug",
            "Send Feedback",
            "Beacon",
            &["report a bug", "idea", "problem", "issue"],
            Icon::Forward,
            Accent::Love,
            Run::ReportBug,
        ),
        command(
            "beacon:crash-reports",
            "Crash Reports On or Off",
            "Beacon",
            &["crash", "privacy", "telemetry", "errors"],
            Icon::Lock,
            Accent::Gold,
            Run::CrashReports,
        ),
    ]
}
