//! Hyprland with Lua config: writes ~/.config/hypr/soroi.lua and requires it from hyprland.lua.

use std::path::PathBuf;

use super::{Existing, Included, Plan, config_dir, keys, read_dir_text};
use crate::catalog::{Rule, Wire};

const FILE: &str = "soroi.lua";

fn dir() -> PathBuf {
    config_dir().join("hypr")
}

pub fn file() -> PathBuf {
    dir().join(FILE)
}

fn included() -> Included {
    Included {
        main: dir().join("hyprland.lua"),
        ours: file(),
        line: "require(\"soroi\")".into(),
        comment: "-- Soroi Desktop: autostart, binds and window rules from soroi-setup".into(),
    }
}

/// Keeps the name the Dayglass README uses, so a hand-made rule counts.
pub fn rule_name(app: &str, rule: Rule) -> String {
    match rule {
        Rule::Popover => format!("{app}-popover"),
        Rule::Launcher => app.to_string(),
    }
}

/// Reads every Lua file in ~/.config/hypr except the one setup writes.
pub fn existing() -> Existing {
    parse(&read_dir_text(&dir(), Some("lua"), FILE))
}

/// `hl.dsp.exec_cmd` runs on a key press, so only a plain `hl.exec_cmd` counts as a start.
fn parse(text: &str) -> Existing {
    let live = text.lines().filter(|l| !l.trim_start().starts_with("--"));
    let mut ex = Existing { binds: keys::bound_lua(text), ..Default::default() };
    for l in live {
        if l.contains("exec_cmd(") && !l.contains("dsp.exec_cmd(") {
            ex.starts.push(l.trim().to_string());
        }
        if let Some(rest) = l.split("name = \"").nth(1)
            && let Some(name) = rest.split('"').next()
        {
            ex.rules.push(name.to_string());
        }
    }
    ex
}

fn lua_str(s: &str) -> String {
    let mut out = String::from('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn render(plan: &Plan) -> String {
    let mut out = String::from(
        "-- Written by soroi-setup. Each run rewrites this file, so put your own lines in hyprland.lua.\n\
         -- `soroi-setup --remove-config` deletes it and its require line.\n",
    );
    let starts: Vec<&str> = plan
        .keep
        .iter()
        .filter_map(|(_, i)| match i {
            Wire::Start { cmd, .. } => Some(*cmd),
            _ => None,
        })
        .collect();
    if !starts.is_empty() {
        out.push_str("\nhl.on(\"hyprland.start\", function()\n");
        for cmd in starts {
            out.push_str(&format!("  hl.exec_cmd({})\n", lua_str(cmd)));
        }
        out.push_str("end)\n");
    }
    let mut binds = String::new();
    let mut rules = String::new();
    for (app, item) in &plan.keep {
        match *item {
            Wire::Bind { keys, cmd, .. } => binds.push_str(&format!(
                "hl.bind({}, hl.dsp.exec_cmd({})) -- {}\n",
                lua_str(keys),
                lua_str(cmd),
                app.label
            )),
            Wire::Rule { app, rule } => {
                let body = match rule {
                    Rule::Popover => "float = true,\n  pin = true,\n  size = \"400 700\",\n  move = \"5 43\",",
                    Rule::Launcher => "pin = true,\n  stay_focused = true,\n  dim_around = true,",
                };
                rules.push_str(&format!(
                    "\nhl.window_rule({{\n  name = {},\n  match = {{ class = {} }},\n  {body}\n}})\n",
                    lua_str(&rule_name(app, rule)),
                    lua_str(&format!("^({app})$")),
                ));
            }
            Wire::Start { .. } => {}
        }
    }
    if !binds.is_empty() {
        out.push('\n');
        out.push_str(&binds);
    }
    out.push_str(&rules);
    out
}

pub fn write(plan: &Plan) -> Result<Vec<String>, String> {
    let inc = included();
    if !inc.main.exists() {
        return Err(if dir().join("hyprland.conf").exists() {
            "Hyprland reads hyprland.conf here. soroi-setup writes Lua config (Hyprland 0.55 or newer).".into()
        } else {
            format!("{} does not exist. Start Hyprland once, so it writes its config.", super::tilde(&inc.main))
        });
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
    fn renders_starts_binds_and_rules() {
        let apps: Vec<_> = ["beacon", "backdrop", "dayglass"].iter().map(|n| catalog::find(n).unwrap()).collect();
        let env = Env { arch: true, apt: false, wayland: true, mac: false };
        let p = plan(&apps, Desktop::Hyprland, &env, &Existing::default());
        let lua = render(&p);
        assert!(lua.contains("  hl.exec_cmd(\"awww-daemon\")\n  hl.exec_cmd(\"backdrop --daemon\")"));
        assert!(lua.contains("hl.bind(\"SUPER + space\", hl.dsp.exec_cmd(\"beacon\")) -- Beacon"));
        assert!(lua.contains("name = \"dayglass-popover\",\n  match = { class = \"^(dayglass)$\" },\n  float = true,"));
        assert!(lua.contains("name = \"beacon\",\n  match = { class = \"^(beacon)$\" },\n  pin = true,"));
    }

    #[test]
    fn a_bind_that_runs_an_app_is_not_a_start() {
        let ex = parse(
            "hl.bind(\"SUPER + Q\", hl.dsp.exec_cmd(\"pkill skyline || skyline\"))\n\
             hl.on(\"hyprland.start\", function()\n  hl.exec_cmd(\"hypridle\")\nend)\n",
        );
        assert!(!ex.has_start("skyline"));
        assert!(ex.has_start("hypridle"));
        assert!(ex.has_bind("SUPER+Q"));
    }

    #[test]
    fn writes_through_a_symlink_and_removes_cleanly() {
        let root = std::env::temp_dir().join(format!("soroi-setup-hypr-{}", std::process::id()));
        let real = root.join("dotfiles");
        let hypr = root.join("hypr");
        std::fs::create_dir_all(&real).unwrap();
        std::fs::create_dir_all(&hypr).unwrap();
        std::fs::write(real.join("hyprland.lua"), "x()\n").unwrap();
        std::os::unix::fs::symlink(real.join("hyprland.lua"), hypr.join("hyprland.lua")).unwrap();
        let inc = Included { main: hypr.join("hyprland.lua"), ours: hypr.join(FILE), ..included() };
        inc.write("-- soroi\n").unwrap();
        assert!(hypr.join("hyprland.lua").is_symlink());
        assert!(std::fs::read_to_string(real.join("hyprland.lua")).unwrap().contains("require(\"soroi\")"));
        assert!(hypr.join(FILE).exists());
        inc.remove().unwrap();
        assert_eq!(std::fs::read_to_string(real.join("hyprland.lua")).unwrap(), "x()\n");
        assert!(!hypr.join(FILE).exists());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
