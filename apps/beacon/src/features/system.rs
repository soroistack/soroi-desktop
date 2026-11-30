//! Session and power commands, and the built-in pages.

use crate::items::{Accent, Action, Item, Page, Run, Visual};
use crate::theme::parts::Icon;

fn cmd(argv: &[&str]) -> Run {
    Run::Command(argv.iter().map(|s| s.to_string()).collect())
}

fn confirm(title: &str, body: &str, verb: &str, run: Run) -> Run {
    Run::Confirm { title: title.into(), body: body.into(), verb: verb.into(), run: Box::new(run) }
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
        command(
            "system:lock",
            "Lock Screen",
            "",
            &["lock"],
            Icon::Lock,
            Accent::Pine,
            cmd(&["loginctl", "lock-session"]),
        ),
        command("system:suspend", "Suspend", "", &["sleep"], Icon::Moon, Accent::Foam, cmd(&["systemctl", "suspend"])),
        command(
            "system:reboot",
            "Restart",
            "",
            &["reboot"],
            Icon::Restart,
            Accent::Gold,
            confirm(
                "Restart the computer?",
                "Open apps close. Unsaved work is lost.",
                "Restart",
                cmd(&["systemctl", "reboot"]),
            ),
        ),
        command(
            "system:shutdown",
            "Shut Down",
            "",
            &["power off", "poweroff", "turn off"],
            Icon::Power,
            Accent::Love,
            confirm(
                "Shut down the computer?",
                "Open apps close. Unsaved work is lost.",
                "Shut Down",
                cmd(&["systemctl", "poweroff"]),
            ),
        ),
        command(
            "system:logout",
            "Log Out",
            "",
            &["logout", "sign out", "exit"],
            Icon::LogOut,
            Accent::Rose,
            confirm("Log out?", "Open apps close. Unsaved work is lost.", "Log Out", log_out()),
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
    ]
}
