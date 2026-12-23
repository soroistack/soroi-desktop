//! Keep awake: a systemd user unit that holds an idle inhibitor, which hypridle honours.
//! The unit outlives the Standby window. The lid and manual suspend work as before.

use std::process::{Command, Stdio};

const UNIT: &str = "standby-keep-awake.service";

pub fn is_on() -> bool {
    Command::new("systemctl").args(["--user", "is-active", "--quiet", UNIT]).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

pub fn set(on: bool) -> Result<(), String> {
    let mut cmd = if on {
        let mut c = Command::new("systemd-run");
        c.args(["--user", "--quiet", "--collect", "--unit", UNIT, "--description", "Standby keeps the screen awake"]);
        c.args(["systemd-inhibit", "--what=idle", "--who=Standby", "--why=Keep awake", "sleep", "infinity"]);
        c
    } else {
        let mut c = Command::new("systemctl");
        c.args(["--user", "stop", UNIT]);
        c
    };
    let out = cmd.output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
}
