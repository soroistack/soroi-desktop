//! niri: writes soroi.kdl next to config.kdl and includes it. `include` needs niri 25.11 or newer.
//! niri reloads its config when the file changes.

use std::path::PathBuf;

use super::{Existing, Included, Plan, config_dir, keys, needs_shell, read_dir_text, tilde};
use crate::catalog::{Rule, Wire};

const FILE: &str = "soroi.kdl";

fn main_file() -> PathBuf {
    std::env::var_os("NIRI_CONFIG").map(PathBuf::from).unwrap_or_else(|| config_dir().join("niri/config.kdl"))
}

pub fn file() -> PathBuf {
    main_file().with_file_name(FILE)
}

fn included() -> Included {
    Included {
        main: main_file(),
        ours: file(),
        line: format!("include \"{FILE}\""),
        comment: "// Soroi Desktop: autostart, binds and window rules from soroi-setup".into(),
    }
}

pub fn existing() -> Existing {
    let dir = main_file().parent().map(PathBuf::from).unwrap_or_default();
    parse(&read_dir_text(&dir, Some("kdl"), FILE))
}

/// Keys in `binds` blocks, `spawn-at-startup` lines and `app-id` matches in window rules.
fn parse(text: &str) -> Existing {
    let mut ex = Existing::default();
    let mut depth = 0i32;
    let mut in_binds = false;
    for line in text.lines().map(str::trim).filter(|l| !l.starts_with("//")) {
        if !in_binds && line.starts_with("binds") && line.contains('{') {
            in_binds = true;
        } else if in_binds
            && depth == 1
            && let Some(combo) = line.split_whitespace().next().filter(|w| *w != "}")
        {
            ex.binds.push(keys::normalize(combo));
        }
        if in_binds {
            depth += line.matches('{').count() as i32 - line.matches('}').count() as i32;
            if depth <= 0 {
                in_binds = false;
                depth = 0;
            }
        }
        if line.starts_with("spawn-at-startup") || line.starts_with("spawn-sh-at-startup") {
            ex.starts.push(line.to_string());
        }
        if let Some(rest) = line.split("app-id=").nth(1) {
            let v = rest.trim_start_matches(['r', '#', '"']);
            if let Some(id) = v.split('"').next() {
                ex.rules.push(id.trim_matches(|c| "^$()".contains(c)).to_string());
            }
        }
    }
    ex
}

fn kdl_str(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// niri runs a program without a shell. Commands with `||` and the like go through `sh -c`.
fn args(cmd: &str) -> String {
    let parts: Vec<String> = if needs_shell(cmd) {
        vec!["sh".into(), "-c".into(), cmd.into()]
    } else {
        cmd.split_whitespace().map(String::from).collect()
    };
    parts.iter().map(|p| kdl_str(p)).collect::<Vec<_>>().join(" ")
}

pub fn render(plan: &Plan) -> String {
    let mut out = String::from(
        "// Written by soroi-setup. Each run rewrites this file, so put your own lines in config.kdl.\n\
         // `soroi-setup --remove-config` deletes it and its include line.\n",
    );
    let mut starts = String::new();
    let mut binds = String::new();
    let mut rules = String::new();
    for (_, item) in &plan.keep {
        match *item {
            Wire::Start { cmd, .. } => starts.push_str(&format!("spawn-at-startup {}\n", args(cmd))),
            Wire::Bind { keys, cmd, .. } => {
                binds.push_str(&format!("    {} {{ spawn {}; }}\n", keys::niri(keys), args(cmd)))
            }
            Wire::Rule { app, rule } => {
                let what = match rule {
                    Rule::Popover => {
                        "    open-floating true\n    default-column-width { fixed 400; }\n    \
                         default-window-height { fixed 700; }\n    \
                         default-floating-position x=5 y=43 relative-to=\"top-left\"\n"
                    }
                    Rule::Launcher => "    open-floating true\n",
                };
                rules.push_str(&format!(
                    "\nwindow-rule {{\n    match app-id={}\n{what}}}\n",
                    kdl_str(&format!("^{app}$"))
                ));
            }
        }
    }
    if !starts.is_empty() {
        out.push('\n');
        out.push_str(&starts);
    }
    if !binds.is_empty() {
        out.push_str(&format!("\nbinds {{\n{binds}}}\n"));
    }
    out.push_str(&rules);
    out
}

pub fn write(plan: &Plan) -> Result<Vec<String>, String> {
    let inc = included();
    if !inc.main.exists() {
        return Err(format!("{} does not exist. Start niri once, so it writes its config.", tilde(&inc.main)));
    }
    inc.write(&render(plan))
}

pub fn remove() -> Result<Vec<String>, String> {
    included().remove()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog;
    use crate::desktop::{Desktop, Env, plan};

    #[test]
    fn reads_binds_starts_and_rules() {
        let ex = parse(
            "binds {\n    Mod+T hotkey-overlay-title=\"Terminal\" { spawn \"alacritty\"; }\n    \
             Mod+Space { spawn \"fuzzel\"; }\n    // Mod+E { spawn \"x\"; }\n}\n\
             spawn-at-startup \"waybar\"\nwindow-rule {\n    match app-id=r#\"^dayglass$\"#\n}\n",
        );
        assert_eq!(ex.binds, ["SUPER+t", "SUPER+space"]);
        assert_eq!(ex.starts, ["spawn-at-startup \"waybar\""]);
        assert_eq!(ex.rules, ["dayglass"]);
    }

    #[test]
    fn renders_kdl() {
        let apps: Vec<_> = ["beacon", "latch", "dayglass"].iter().map(|n| catalog::find(n).unwrap()).collect();
        let env = Env { arch: true, apt: false, wayland: true, mac: false };
        let kdl = render(&plan(&apps, Desktop::Niri, &env, &Existing::default()));
        assert!(kdl.contains("spawn-at-startup \"beacon\" \"--clipboard-watch\"\n"));
        assert!(kdl.contains("binds {\n    Super+Space { spawn \"beacon\"; }\n"));
        assert!(kdl.contains("    Super+L { spawn \"sh\" \"-c\" \"pidof latch || latch\"; }\n"));
        assert!(kdl.contains("window-rule {\n    match app-id=\"^dayglass$\"\n    open-floating true\n"));
    }
}
