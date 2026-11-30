//! Writes ~/.config/hypr/soroi.lua and requires it from hyprland.lua, like Lineup does with its file.

mod keys;

use std::path::{Path, PathBuf};

use crate::catalog::{App, Hypr};

pub const FILE: &str = "soroi.lua";
const REQUIRE: &str = "require(\"soroi\")";
const COMMENT: &str = "-- Soroi Desktop: autostart, binds and window rules from soroi-setup";

pub fn dir() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("hypr"))
}

/// What the user's own Hyprland files already do. Setup never adds a second bind for a key.
#[derive(Default)]
pub struct Existing {
    binds: Vec<String>,
    text: String,
}

/// Reads every Lua file in `dir` except the one setup writes.
pub fn existing(dir: &Path) -> Existing {
    let mut ex = Existing::default();
    let Ok(entries) = std::fs::read_dir(dir) else { return ex };
    let mut files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    files.sort();
    for f in files {
        let is_lua = f.extension().is_some_and(|e| e == "lua");
        if !is_lua || f.file_name().is_some_and(|n| n == FILE) {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(&f) {
            ex.binds.extend(keys::bound(&text));
            ex.text.push_str(&text);
            ex.text.push('\n');
        }
    }
    ex
}

impl Existing {
    fn has_bind(&self, keys: &str) -> bool {
        let k = keys::normalize(keys);
        self.binds.contains(&k)
    }

    fn has_rule(&self, name: &str) -> bool {
        self.text.contains(&format!("name = \"{name}\""))
    }

    /// True when a line that is not a comment starts `proc` with exec_cmd.
    fn starts(&self, proc: &str) -> bool {
        self.text.lines().any(|l| {
            let l = l.trim();
            !l.starts_with("--")
                && (l.contains(&format!("exec_cmd(\"{proc}")) || l.contains(&format!("exec_cmd('{proc}")))
        })
    }
}

pub struct Plan {
    pub keep: Vec<(&'static App, Hypr)>,
    pub skip: Vec<(&'static App, Hypr, &'static str)>,
}

pub fn plan(apps: &[&'static App], ex: &Existing) -> Plan {
    let mut p = Plan { keep: Vec::new(), skip: Vec::new() };
    for &app in apps {
        for &item in app.hypr {
            let why = match item {
                Hypr::Start { proc, .. } if ex.starts(proc) => Some("your config starts it already"),
                Hypr::Bind { keys, .. } if ex.has_bind(keys) => Some("the key is bound already"),
                Hypr::Rule { name, .. } if ex.has_rule(name) => Some("a rule with this name exists"),
                _ => None,
            };
            match why {
                Some(w) => p.skip.push((app, item, w)),
                None => p.keep.push((app, item)),
            }
        }
    }
    p
}

pub fn describe(item: Hypr) -> String {
    match item {
        Hypr::Start { cmd, .. } => format!("start {cmd}"),
        Hypr::Bind { keys, cmd } => format!("{keys} runs {cmd}"),
        Hypr::Rule { name, .. } => format!("window rule {name}"),
    }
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
         -- `soroi-setup --remove-hypr` deletes it and its require line.\n",
    );
    let starts: Vec<&str> = plan
        .keep
        .iter()
        .filter_map(|(_, i)| match i {
            Hypr::Start { cmd, .. } => Some(*cmd),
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
        match item {
            Hypr::Bind { keys, cmd } => binds.push_str(&format!(
                "hl.bind({}, hl.dsp.exec_cmd({})) -- {}\n",
                lua_str(keys),
                lua_str(cmd),
                app.label
            )),
            Hypr::Rule { name, body } => {
                rules.push_str(&format!("\nhl.window_rule({{\n  name = {},\n  {body}\n}})\n", lua_str(name)))
            }
            Hypr::Start { .. } => {}
        }
    }
    if !binds.is_empty() {
        out.push('\n');
        out.push_str(&binds);
    }
    out.push_str(&rules);
    out
}

/// hyprland.lua with the require line at the end. None when it has one already.
pub fn with_require(lua: &str) -> Option<String> {
    if lua.lines().any(|l| l.trim() == REQUIRE) {
        return None;
    }
    let mut out = lua.trim_end().to_string();
    out.push_str(&format!("\n\n{COMMENT}\n{REQUIRE}\n"));
    Some(out)
}

/// hyprland.lua without the require line and its comment. None when it has no require line.
pub fn without_require(lua: &str) -> Option<String> {
    if !lua.lines().any(|l| l.trim() == REQUIRE) {
        return None;
    }
    let kept: Vec<&str> = lua.lines().filter(|l| l.trim() != REQUIRE && l.trim() != COMMENT).collect();
    Some(kept.join("\n").trim_end().to_string() + "\n")
}

/// Writes through a symlink to the real file, by a temp file and a rename, so a crash leaves the old file.
fn replace(path: &Path, text: &str) -> Result<(), String> {
    let real = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let tmp = real.with_extension("lua.soroi-setup.tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &real).map_err(|e| format!("cannot replace {}: {e}", real.display()))
}

/// Writes soroi.lua and the require line. Returns what it did, one line each.
pub fn write(dir: &Path, plan: &Plan) -> Result<Vec<String>, String> {
    let main = dir.join("hyprland.lua");
    if !main.exists() {
        return Err(if dir.join("hyprland.conf").exists() {
            "Hyprland reads hyprland.conf here. soroi-setup writes Lua config (Hyprland 0.55 or newer).".into()
        } else {
            format!(
                "{} does not exist. Start Hyprland once, so it writes its config, then run setup again.",
                main.display()
            )
        });
    }
    let mut done = Vec::new();
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let file = dir.join(FILE);
    replace(&file, &render(plan))?;
    done.push(format!("wrote {}", file.display()));
    let lua = std::fs::read_to_string(&main).map_err(|e| format!("cannot read {}: {e}", main.display()))?;
    if let Some(next) = with_require(&lua) {
        let backup = dir.join("hyprland.lua.before-soroi-setup");
        if !backup.exists() {
            std::fs::write(&backup, &lua).map_err(|e| format!("cannot write {}: {e}", backup.display()))?;
            done.push(format!("saved the old config as {}", backup.display()));
        }
        replace(&main, &next)?;
        done.push(format!("added {REQUIRE} to {}", main.display()));
    }
    Ok(done)
}

pub fn remove(dir: &Path) -> Result<Vec<String>, String> {
    let mut done = Vec::new();
    let main = dir.join("hyprland.lua");
    if let Ok(lua) = std::fs::read_to_string(&main)
        && let Some(next) = without_require(&lua)
    {
        replace(&main, &next)?;
        done.push(format!("removed {REQUIRE} from {}", main.display()));
    }
    let file = dir.join(FILE);
    if file.exists() {
        std::fs::remove_file(&file).map_err(|e| format!("cannot delete {}: {e}", file.display()))?;
        done.push(format!("deleted {}", file.display()));
    }
    Ok(done)
}

fn running(proc: &str) -> bool {
    std::process::Command::new("pidof")
        .arg(proc)
        .stdout(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Starts the autostart commands that do not run yet, so the user need not log in again.
/// Each gets its own process group, so it outlives setup.
pub fn start_now(plan: &Plan) -> Vec<String> {
    use std::os::unix::process::CommandExt;
    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_none() {
        return Vec::new();
    }
    let mut done = Vec::new();
    for (_, item) in &plan.keep {
        let Hypr::Start { cmd, proc } = *item else { continue };
        if running(proc) {
            continue;
        }
        let r = std::process::Command::new("sh")
            .args(["-c", cmd])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .process_group(0)
            .spawn();
        done.push(match r {
            Ok(_) => format!("started {cmd}"),
            Err(e) => format!("cannot start {cmd}: {e}"),
        });
        // backdrop needs the awww daemon socket.
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog;

    fn apps(names: &[&str]) -> Vec<&'static App> {
        names.iter().map(|n| catalog::find(n).unwrap()).collect()
    }

    #[test]
    fn skips_what_the_config_has() {
        let ex = Existing {
            binds: keys::bound("local mainMod = \"SUPER\"\nhl.bind(mainMod .. \" + \" .. \"space\", x)\n"),
            text: "hl.on(\"hyprland.start\", function()\n  hl.exec_cmd(\"awww-daemon\")\nend)\nname = \"dayglass-popover\"\n"
                .into(),
        };
        let p = plan(&apps(&["beacon", "backdrop", "dayglass", "viewfinder"]), &ex);
        let skipped: Vec<String> = p.skip.iter().map(|(_, i, _)| describe(*i)).collect();
        assert_eq!(skipped, ["SUPER + space runs beacon", "start awww-daemon", "window rule dayglass-popover"]);
        let lua = render(&p);
        assert!(lua.contains("hl.exec_cmd(\"backdrop --daemon\")"));
        assert!(!lua.contains("awww-daemon\")"));
        assert!(lua.contains("hl.bind(\"Print\", hl.dsp.exec_cmd(\"viewfinder\")) -- Viewfinder"));
        assert!(lua.contains("name = \"beacon\""));
    }

    #[test]
    fn adds_and_removes_the_require_line_once() {
        let lua = "a()\nb()\n";
        let with = with_require(lua).unwrap();
        assert!(with.ends_with(&format!("{COMMENT}\n{REQUIRE}\n")));
        assert_eq!(with_require(&with), None);
        assert_eq!(without_require(&with).unwrap(), lua);
        assert_eq!(without_require(lua), None);
    }

    #[test]
    fn writes_through_a_symlink() {
        let dir = std::env::temp_dir().join(format!("soroi-setup-test-{}", std::process::id()));
        let real = dir.join("dotfiles");
        let hypr = dir.join("hypr");
        std::fs::create_dir_all(&real).unwrap();
        std::fs::create_dir_all(&hypr).unwrap();
        std::fs::write(real.join("hyprland.lua"), "x()\n").unwrap();
        std::os::unix::fs::symlink(real.join("hyprland.lua"), hypr.join("hyprland.lua")).unwrap();
        let p = plan(&apps(&["viewfinder"]), &existing(&hypr));
        write(&hypr, &p).unwrap();
        assert!(hypr.join("hyprland.lua").is_symlink());
        assert!(std::fs::read_to_string(real.join("hyprland.lua")).unwrap().contains(REQUIRE));
        assert!(hypr.join(FILE).exists());
        remove(&hypr).unwrap();
        assert_eq!(std::fs::read_to_string(real.join("hyprland.lua")).unwrap(), "x()\n");
        assert!(!hypr.join(FILE).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
