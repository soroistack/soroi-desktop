//! Sway and i3: writes soroi.conf next to the main config and includes it.
//! i3 needs 4.20 or newer for `include`.

use std::collections::HashMap;
use std::path::PathBuf;

use super::{Existing, Included, Plan, config_dir, keys, needs_shell, read_dir_text, tilde};
use crate::catalog::{Rule, Wire};

const FILE: &str = "soroi.conf";

fn name(i3: bool) -> &'static str {
    if i3 { "i3" } else { "sway" }
}

fn dir(i3: bool) -> PathBuf {
    config_dir().join(name(i3))
}

pub fn file(i3: bool) -> PathBuf {
    dir(i3).join(FILE)
}

fn included(i3: bool) -> Included {
    Included {
        main: dir(i3).join("config"),
        ours: file(i3),
        line: format!("include {}", file(i3).display()),
        comment: "# Soroi Desktop: autostart, binds and window rules from soroi-setup".into(),
    }
}

/// Keys from `bindsym`, commands from `exec`, app ids from `for_window`, in the main config and config.d.
pub fn existing(i3: bool) -> Existing {
    let mut text = read_dir_text(&dir(i3), None, FILE);
    text.push_str(&read_dir_text(&dir(i3).join("config.d"), None, FILE));
    parse(&text)
}

fn parse(text: &str) -> Existing {
    let mut vars = HashMap::new();
    let mut ex = Existing::default();
    for line in text.lines().map(str::trim).filter(|l| !l.starts_with('#')) {
        let mut words = line.split_whitespace();
        match words.next() {
            Some("set") => {
                if let (Some(k), Some(v)) = (words.next(), words.next()) {
                    vars.insert(k.to_string(), v.to_string());
                }
            }
            Some("bindsym") => {
                if let Some(keys) = words.find(|w| !w.starts_with("--")) {
                    let resolved =
                        keys.split('+').map(|p| vars.get(p).map_or(p, String::as_str)).collect::<Vec<_>>().join("+");
                    ex.binds.push(keys::normalize(&resolved));
                }
            }
            Some("exec" | "exec_always") => ex.starts.push(line.to_string()),
            // A bar block makes Sway start its own swaybar.
            Some("bar") => ex.starts.push("swaybar".to_string()),
            Some(w) if w.starts_with("for_window") => {
                for key in ["app_id=\"", "class=\""] {
                    if let Some(v) = line.split(key).nth(1).and_then(|r| r.split('"').next()) {
                        ex.rules.push(v.trim_matches(|c| "^$()".contains(c)).to_string());
                    }
                }
            }
            _ => {}
        }
    }
    ex
}

/// Sway and i3 run `exec` through sh. Quotes keep `||` and `;` inside the one command.
fn command(cmd: &str, i3: bool) -> String {
    let c =
        if needs_shell(cmd) { format!("\"{}\"", cmd.replace('\\', "\\\\").replace('"', "\\\"")) } else { cmd.into() };
    if i3 { format!("exec --no-startup-id {c}") } else { format!("exec {c}") }
}

pub fn render(plan: &Plan, i3: bool) -> String {
    let mut out = String::from(
        "# Written by soroi-setup. Each run rewrites this file, so put your own lines in the main config.\n\
         # `soroi-setup --remove-config` deletes it and its include line.\n",
    );
    let criteria = if i3 { "class" } else { "app_id" };
    let mut starts = String::new();
    let mut binds = String::new();
    let mut rules = String::new();
    for (_, item) in &plan.keep {
        match *item {
            Wire::Start { cmd, .. } => starts.push_str(&format!("{}\n", command(cmd, i3))),
            Wire::Bind { keys, cmd, .. } => {
                binds.push_str(&format!("bindsym {} {}\n", keys::sway(keys), command(cmd, i3)))
            }
            Wire::Rule { app, rule } => {
                let what = match rule {
                    Rule::Popover => "floating enable, sticky enable, resize set 400 700, move position 5 43",
                    Rule::Launcher => "floating enable, sticky enable",
                };
                rules.push_str(&format!("for_window [{criteria}=\"^{app}$\"] {what}\n"));
            }
        }
    }
    for part in [starts, binds, rules] {
        if !part.is_empty() {
            out.push('\n');
            out.push_str(&part);
        }
    }
    out
}

pub fn write(plan: &Plan, i3: bool) -> Result<Vec<String>, String> {
    let inc = included(i3);
    let mut done = Vec::new();
    if !inc.main.exists() {
        // A fresh install reads the system config. Users start from a copy of it.
        let system = PathBuf::from(format!("/etc/{}/config", name(i3)));
        if !system.exists() {
            return Err(format!("{} does not exist, and neither does {}.", tilde(&inc.main), system.display()));
        }
        std::fs::create_dir_all(dir(i3)).map_err(|e| e.to_string())?;
        std::fs::copy(&system, &inc.main).map_err(|e| format!("cannot copy {}: {e}", system.display()))?;
        done.push(format!("copied {} to {}", system.display(), tilde(&inc.main)));
    }
    done.extend(inc.write(&render(plan, i3))?);
    done.extend(reload(i3));
    Ok(done)
}

pub fn remove(i3: bool) -> Result<Vec<String>, String> {
    let mut done = included(i3).remove()?;
    if !done.is_empty() {
        done.extend(reload(i3));
    }
    Ok(done)
}

/// Reloads a running Sway or i3, so the binds work at once. `exec` lines run only at the next login.
fn reload(i3: bool) -> Option<String> {
    let (sock, msg) = if i3 { ("I3SOCK", "i3-msg") } else { ("SWAYSOCK", "swaymsg") };
    std::env::var_os(sock)?;
    let ok = std::process::Command::new(msg)
        .arg("reload")
        .stdout(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    Some(if ok { format!("reloaded {}", name(i3)) } else { format!("{msg} reload failed") })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog;
    use crate::desktop::{Desktop, Env, plan};

    #[test]
    fn a_bar_block_counts_as_swaybar() {
        assert_eq!(parse("bar {\n  position top\n}").starts, ["swaybar"]);
        assert!(parse("# bar {\nbindsym Mod4+b bar mode toggle").starts.is_empty());
    }

    #[test]
    fn reads_binds_with_variables_and_flags() {
        let ex = parse(
            "set $mod Mod4\nbindsym $mod+Return exec foot\nbindsym --release $mod+space exec x\n\
             # bindsym $mod+e exec y\nexec awww-daemon\nfor_window [app_id=\"^beacon$\"] floating enable\n",
        );
        assert_eq!(ex.binds, ["SUPER+return", "SUPER+space"]);
        assert_eq!(ex.starts, ["exec awww-daemon"]);
        assert_eq!(ex.rules, ["beacon"]);
    }

    #[test]
    fn renders_sway_and_i3() {
        let apps: Vec<_> =
            ["beacon", "backdrop", "latch", "dayglass"].iter().map(|n| catalog::find(n).unwrap()).collect();
        let env = Env { arch: true, apt: false, wayland: true, mac: false };
        let sway = render(&plan(&apps, Desktop::Sway, &env, &Existing::default()), false);
        assert!(sway.contains("\nexec beacon --clipboard-watch\nexec awww-daemon\nexec backdrop --daemon\n"));
        assert!(sway.contains("bindsym Mod4+space exec beacon\n"));
        assert!(sway.contains("bindsym Mod4+l exec \"pidof latch || latch\"\n"));
        assert!(sway.contains(
            "for_window [app_id=\"^dayglass$\"] floating enable, sticky enable, resize set 400 700, move position 5 43\n"
        ));
        let i3 = render(&plan(&apps, Desktop::I3, &env, &Existing::default()), true);
        assert!(i3.contains("bindsym Mod4+space exec --no-startup-id beacon\n"));
        assert!(i3.contains("for_window [class=\"^beacon$\"] floating enable, sticky enable\n"));
        assert!(!i3.contains("backdrop"), "i3 is X11, so Backdrop and Latch do not fit");
    }
}
