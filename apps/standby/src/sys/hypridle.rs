//! Reads and writes hypridle.conf. Standby owns the dim, lock, screen-off and suspend listeners.
//! It keeps the general block, other blocks, unknown listeners and each listener's commands as they are.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::model::{Idle, Source, Step};

const HEADER: &str = "# Written by Standby.";
/// `systemd-ac-power` exits 0 on mains power, so `||` runs the command on battery only.
const ON_BATTERY: &str = "systemd-ac-power ||";
const PLUGGED: &str = "systemd-ac-power &&";
const RESTORE: &str = "brightnessctl -r";
const RESTORE_ONCE: &str = "brightnessctl -r; rm -f $XDG_RUNTIME_DIR/brightnessctl/backlight/*";

const DEFAULT_GENERAL: &str = "general {
    lock_cmd = pidof hyprlock || hyprlock
    before_sleep_cmd = loginctl lock-session
    after_sleep_cmd = hyprctl dispatch dpms on
}";

/// A step's commands, without the power guard.
#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    pub cmd: String,
    pub resume: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct File {
    pub exists: bool,
    /// Lines kept as they are, in order: the general block, comments, other blocks.
    pub head: Vec<String>,
    /// Listeners Standby does not know, kept as they are.
    pub other: Vec<String>,
    pub kept: [Option<Kept>; 4],
    pub idle: Idle,
}

/// STANDBY_HYPR_DIR points tests at a copy and turns the hypridle restart off.
pub fn path() -> PathBuf {
    let dir = std::env::var_os("STANDBY_HYPR_DIR").map(PathBuf::from).unwrap_or_else(|| dirs::config_dir().unwrap_or_default().join("hypr"));
    dir.join("hypridle.conf")
}

pub fn read() -> File {
    match fs::read_to_string(path()) {
        Ok(text) => File { exists: true, ..parse(&text) },
        Err(_) => File::default(),
    }
}

fn step_of(cmd: &str) -> Option<Step> {
    let c = cmd.to_lowercase();
    if c.contains("lock-session") || c.contains("hyprlock") || c.contains("swaylock") || c.split_whitespace().any(|w| w == "latch") {
        Some(Step::Lock)
    } else if c.contains("brightnessctl") && c.contains(" set") && !names_device(&c) {
        Some(Step::Dim)
    } else if c.contains("dpms off") || c.contains("dpms\", \"off") {
        Some(Step::ScreenOff)
    } else if c.contains("systemctl suspend") || c.contains("systemctl hibernate") || c.contains("suspend-then-hibernate") || c.contains("loginctl suspend") {
        Some(Step::Suspend)
    } else {
        None
    }
}

/// `brightnessctl -d kbd_backlight` and the like dim a keyboard light, not the screen.
fn names_device(c: &str) -> bool {
    c.split_whitespace().any(|w| w == "--device" || w.starts_with("--device=") || (w.starts_with('-') && !w.starts_with("--") && w.contains('d')))
}

fn unguard(cmd: &str) -> (&[Source], &str) {
    if let Some(rest) = cmd.strip_prefix(ON_BATTERY) {
        (&[Source::Battery], rest.trim())
    } else if let Some(rest) = cmd.strip_prefix(PLUGGED) {
        (&[Source::Plugged], rest.trim())
    } else {
        (&Source::ALL, cmd)
    }
}

/// Cuts a `# comment` that follows a value.
fn value(v: &str) -> &str {
    let b = v.as_bytes();
    let cut = (1..b.len()).find(|&i| b[i] == b'#' && b[i - 1].is_ascii_whitespace()).unwrap_or(b.len());
    v[..cut].trim()
}

/// A listener Standby can own: its step, sources, seconds and commands.
fn listener(block: &[String]) -> Option<(Step, &'static [Source], u32, Kept)> {
    let (mut timeout, mut cmd, mut resume) = (None, None, None);
    for l in &block[1..block.len().saturating_sub(1)] {
        let l = l.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let (k, v) = l.split_once('=')?;
        let v = value(v).to_string();
        match k.trim() {
            "timeout" => timeout = v.parse::<u32>().ok().filter(|&s| s > 0),
            "on-timeout" => cmd = Some(v),
            "on-resume" => resume = Some(v).filter(|s| !s.is_empty()),
            // ignore_inhibit and other keys: leave the listener to the user.
            _ => return None,
        }
    }
    let cmd = cmd?;
    let (sources, bare) = unguard(&cmd);
    let sources: &'static [Source] = if sources.len() == 1 { if sources[0] == Source::Battery { &[Source::Battery] } else { &[Source::Plugged] } } else { &Source::ALL };
    Some((step_of(bare)?, sources, timeout?, Kept { cmd: bare.to_string(), resume }))
}

pub fn parse(text: &str) -> File {
    let mut f = File::default();
    let mut seen = [[false; 2]; 4];
    let mut pending: Vec<String> = Vec::new();
    let mut lines = text.lines().map(str::to_string).peekable();
    while let Some(line) = lines.next() {
        let t = line.trim();
        if t.starts_with(HEADER) {
            continue;
        }
        if t.is_empty() || t.starts_with('#') {
            pending.push(line);
            continue;
        }
        let mut block = vec![line.clone()];
        if t.contains('{') && !t.contains('}') {
            for l in lines.by_ref() {
                let done = l.trim_start().starts_with('}');
                block.push(l);
                if done {
                    break;
                }
            }
        }
        if t.starts_with("listener") {
            let owned = listener(&block).filter(|(step, srcs, _, _)| srcs.iter().all(|&s| !seen[*step as usize][s as usize]));
            if let Some((step, srcs, secs, kept)) = owned {
                for &s in srcs {
                    seen[step as usize][s as usize] = true;
                    f.idle.set(step, s, secs);
                }
                f.kept[step as usize].get_or_insert(kept);
                // The comments above a listener describe it. Standby writes its own.
                pending.clear();
                continue;
            }
            f.other.append(&mut pending);
            f.other.extend(block);
            continue;
        }
        f.head.append(&mut pending);
        f.head.extend(block);
    }
    f.head.append(&mut pending);
    while f.head.last().is_some_and(|l| l.trim().is_empty()) {
        f.head.pop();
    }
    // Standby's header line has a blank line after it. Without this, each write adds one more.
    for part in [&mut f.head, &mut f.other] {
        let lead = part.iter().take_while(|l| l.trim().is_empty()).count();
        part.drain(..lead);
    }
    f
}

fn default_kept(step: Step) -> Kept {
    let (cmd, resume) = match step {
        Step::Dim => ("brightnessctl -s set 10%", Some(RESTORE_ONCE)),
        Step::Lock => ("loginctl lock-session", None),
        Step::ScreenOff => ("hyprctl dispatch dpms off", Some("hyprctl dispatch dpms on")),
        Step::Suspend => ("systemctl suspend", None),
    };
    Kept { cmd: cmd.into(), resume: resume.map(Into::into) }
}

fn write_listener(out: &mut String, title: &str, secs: u32, cmd: &str, resume: Option<&str>) {
    out.push_str(&format!("\n# {title}\nlistener {{\n    timeout = {secs}\n    on-timeout = {cmd}\n"));
    if let Some(r) = resume {
        out.push_str(&format!("    on-resume = {r}\n"));
    }
    out.push_str("}\n");
}

impl File {
    pub fn render(&self, idle: &Idle) -> String {
        let mut out = format!("{HEADER} It keeps the general block, on-resume commands and listeners it does not know.\n\n");
        if self.head.iter().all(|l| l.trim().is_empty() || l.trim_start().starts_with('#')) {
            out.push_str(DEFAULT_GENERAL);
            out.push('\n');
        } else {
            for l in &self.head {
                out.push_str(l);
                out.push('\n');
            }
        }
        for step in Step::ALL {
            let k = self.kept[step as usize].clone().unwrap_or_else(|| default_kept(step));
            let (p, b) = (idle.get(step, Source::Plugged), idle.get(step, Source::Battery));
            let resume = k.resume.as_deref().map(|r| if step == Step::Dim && r == RESTORE { RESTORE_ONCE } else { r });
            if p == b && p > 0 {
                write_listener(&mut out, step.label(), p, &k.cmd, resume);
                continue;
            }
            if b > 0 {
                write_listener(&mut out, &format!("{}, on battery", step.label()), b, &format!("{ON_BATTERY} {}", k.cmd), resume);
            }
            if p > 0 {
                write_listener(&mut out, &format!("{}, plugged in", step.label()), p, &format!("{PLUGGED} {}", k.cmd), resume);
            }
        }
        if !self.other.is_empty() {
            out.push('\n');
            for l in &self.other {
                out.push_str(l);
                out.push('\n');
            }
        }
        out
    }
}

/// Writes the timers. The first write keeps a copy of the user's file next to it.
pub fn write(idle: &Idle) -> Result<(), String> {
    let p = path();
    let file = read();
    if let Some(dir) = p.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let backup = p.with_extension("conf.before-standby");
    if file.exists && !backup.exists() {
        fs::copy(&p, &backup).map_err(|e| format!("cannot back up {}: {e}", p.display()))?;
    }
    let tmp = p.with_extension("conf.standby-tmp");
    fs::write(&tmp, file.render(idle)).map_err(|e| e.to_string())?;
    fs::rename(&tmp, &p).map_err(|e| e.to_string())
}

fn quiet(cmd: &mut Command) -> bool {
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// hypridle reads its config only at start. Returns a note for the user.
pub fn restart() -> Result<&'static str, String> {
    if std::env::var_os("STANDBY_HYPR_DIR").is_some() {
        return Ok("Test folder, hypridle left alone");
    }
    if quiet(Command::new("systemctl").args(["--user", "is-active", "--quiet", "hypridle.service"])) {
        return if quiet(Command::new("systemctl").args(["--user", "restart", "hypridle.service"])) { Ok("hypridle restarted") } else { Err("systemctl could not restart hypridle".into()) };
    }
    if !quiet(Command::new("pgrep").args(["-x", "-u", &uid(), "hypridle"])) {
        return Ok("hypridle is not running, so nothing uses the timers yet");
    }
    quiet(Command::new("pkill").args(["-x", "-u", &uid(), "hypridle"]));
    for _ in 0..20 {
        if !quiet(Command::new("pgrep").args(["-x", "-u", &uid(), "hypridle"])) {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    // setsid -f detaches it, so it keeps running after Standby quits.
    if quiet(Command::new("setsid").args(["-f", "hypridle"])) { Ok("hypridle restarted") } else { Err("could not start hypridle again".into()) }
}

fn uid() -> String {
    // SAFETY: getuid has no preconditions and cannot fail.
    unsafe { libc::getuid() }.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const USER: &str = "general {
    lock_cmd = pidof hyprlock || hyprlock
    before_sleep_cmd = loginctl lock-session    # lock before suspend.
}

# Lock (on battery)
listener {
    timeout = 60                                            # 1min
    on-timeout = systemd-ac-power || loginctl lock-session # lock screen
    on-resume = /home/u/set-wallpaper.sh
}

# Lock (plugged)
listener {
    timeout = 300
    on-timeout = systemd-ac-power && loginctl lock-session
    on-resume = /home/u/set-wallpaper.sh
}

listener {
    timeout = 300
    on-timeout = systemd-ac-power || brightnessctl -s set 5
    on-resume = brightnessctl -r
}

# Keyboard light
listener {
    timeout = 20
    on-timeout = brightnessctl -sd rgb:kbd_backlight set 0
    on-resume = brightnessctl -rd rgb:kbd_backlight
}

listener {
    timeout = 1800
    on-timeout = systemctl suspend
}
";

    #[test]
    fn reads_guarded_and_plain_listeners() {
        let f = parse(USER);
        assert_eq!(f.idle.get(Step::Lock, Source::Battery), 60);
        assert_eq!(f.idle.get(Step::Lock, Source::Plugged), 300);
        assert_eq!(f.idle.get(Step::Dim, Source::Battery), 300);
        assert_eq!(f.idle.get(Step::Dim, Source::Plugged), 0);
        assert_eq!(f.idle.get(Step::Suspend, Source::Plugged), 1800);
        assert_eq!(f.idle.get(Step::Suspend, Source::Battery), 1800);
        assert_eq!(f.kept[Step::Lock as usize].as_ref().unwrap().resume.as_deref(), Some("/home/u/set-wallpaper.sh"));
        assert_eq!(f.kept[Step::Dim as usize].as_ref().unwrap().cmd, "brightnessctl -s set 5");
        assert!(f.other.iter().any(|l| l.contains("kbd_backlight")));
        assert!(f.other.iter().any(|l| l.contains("# Keyboard light")));
    }

    #[test]
    fn keyboard_light_is_never_the_screen_dim() {
        let f = parse("listener {\n    timeout = 20\n    on-timeout = brightnessctl -sd rgb:kbd_backlight set 0\n}\n");
        assert_eq!(f.idle, Idle::default());
        assert_eq!(f.other.len(), 4);
    }

    #[test]
    fn writes_back_and_reads_the_same() {
        let f = parse(USER);
        let mut idle = f.idle;
        idle.set(Step::ScreenOff, Source::Battery, 600);
        idle.set(Step::Suspend, Source::Plugged, 0);
        let text = f.render(&idle);
        assert!(text.contains("before_sleep_cmd = loginctl lock-session    # lock before suspend."));
        assert!(text.contains("on-timeout = systemd-ac-power || hyprctl dispatch dpms off"));
        assert!(text.contains("on-timeout = systemd-ac-power || systemctl suspend"));
        assert!(!text.contains("# Lock (plugged)"));
        assert!(text.contains(&format!("on-timeout = systemd-ac-power || brightnessctl -s set 5\n    on-resume = {RESTORE_ONCE}\n")));
        assert!(text.contains("on-resume = brightnessctl -rd rgb:kbd_backlight\n"));
        let again = parse(&text);
        assert_eq!(again.idle, idle);
        assert_eq!(again.head, f.head);
        assert_eq!(again.other, f.other);
        assert_eq!(parse(&again.render(&idle)).render(&idle), text);
    }

    #[test]
    fn write_keeps_one_backup_and_leaves_hypridle_alone() {
        let dir = std::env::temp_dir().join(format!("standby-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("hypridle.conf"), USER).unwrap();
        // SAFETY: no other test reads STANDBY_HYPR_DIR or calls path().
        unsafe { std::env::set_var("STANDBY_HYPR_DIR", &dir) };
        let mut idle = parse(USER).idle;
        idle.set(Step::Dim, Source::Plugged, 600);
        write(&idle).unwrap();
        idle.set(Step::Dim, Source::Plugged, 900);
        write(&idle).unwrap();
        assert_eq!(fs::read_to_string(dir.join("hypridle.conf.before-standby")).unwrap(), USER);
        assert_eq!(read().idle, idle);
        assert_eq!(restart(), Ok("Test folder, hypridle left alone"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_file_gets_a_general_block() {
        let mut idle = Idle::default();
        idle.set(Step::Lock, Source::Battery, 120);
        let text = File::default().render(&idle);
        assert!(text.contains("general {"));
        assert!(text.contains("timeout = 120\n    on-timeout = systemd-ac-power || loginctl lock-session"));
    }
}
