//! systemd-logind lid actions. Reads go over D-Bus with busctl; Standby writes one drop-in as root.

use std::process::Command;

use crate::model::Lid;

pub const DROP_IN: &str = "/etc/systemd/logind.conf.d/90-standby.conf";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub lid: Option<Lid>,
    pub can_hibernate: bool,
}

fn busctl(args: &[&str]) -> Option<String> {
    let out = Command::new("busctl").args(["--system"]).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// busctl prints one `s "value"` line per property.
fn strings(out: &str) -> Vec<String> {
    out.lines().filter_map(|l| l.strip_prefix("s ")).map(|v| v.trim().trim_matches('"').to_string()).collect()
}

pub fn read() -> State {
    let props = ["HandleLidSwitch", "HandleLidSwitchExternalPower", "HandleLidSwitchDocked"];
    let mut args = vec!["get-property", "org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager"];
    args.extend(props);
    let lid = busctl(&args).map(|o| strings(&o)).filter(|v| v.len() == 3).map(|v| {
        let battery = if v[0].is_empty() { "suspend".to_string() } else { v[0].clone() };
        // An empty value means "same as HandleLidSwitch".
        let plugged = if v[1].is_empty() { battery.clone() } else { v[1].clone() };
        let docked = if v[2].is_empty() { "ignore".to_string() } else { v[2].clone() };
        Lid { battery, plugged, docked }
    });
    let can = busctl(&["call", "org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager", "CanHibernate"]);
    State { lid, can_hibernate: can.is_some_and(|o| strings(&o).first().is_some_and(|v| v == "yes" || v == "challenge")) }
}

pub fn render(lid: &Lid) -> String {
    format!(
        "# Written by Standby. Standby rewrites this file on Apply.\n[Login]\nHandleLidSwitch={}\nHandleLidSwitchExternalPower={}\nHandleLidSwitchDocked={}\n",
        lid.battery, lid.plugged, lid.docked
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busctl_output_parses() {
        assert_eq!(strings("s \"suspend\"\ns \"\"\ns \"ignore\"\n"), vec!["suspend", "", "ignore"]);
    }
}
