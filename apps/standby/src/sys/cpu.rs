use std::fs;

pub const RULE: &str = "/etc/udev/rules.d/90-standby.rules";
pub const LIMIT_FILE: &str = "/sys/class/powercap/intel-rapl-mmio:0/constraint_0_power_limit_uw";
pub const WATTS: [u32; 3] = [28, 35, 45];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    pub now: u32,
    pub firmware: u32,
    pub chosen: Option<u32>,
}

pub fn read() -> Option<State> {
    let now = fs::read_to_string(LIMIT_FILE).ok()?.trim().parse::<u32>().ok()? / 1_000_000;
    let (firmware, chosen) = match parse(&fs::read_to_string(RULE).unwrap_or_default()) {
        Some((firmware, watts)) => (firmware, Some(watts)),
        None => (now, None),
    };
    Some(State { now, firmware, chosen })
}

pub fn render(firmware: u32, watts: u32) -> String {
    format!(
        "# Written by Standby. Firmware limit: {firmware} W\n\
         ACTION==\"add\", SUBSYSTEM==\"powercap\", KERNEL==\"intel-rapl-mmio:0\", ATTR{{constraint_0_power_limit_uw}}=\"{watts}000000\"\n"
    )
}

fn parse(rule: &str) -> Option<(u32, u32)> {
    let firmware = rule.split_once("Firmware limit: ")?.1.split_once(" W")?.0.parse().ok()?;
    let watts = rule.split_once("power_limit_uw}=\"")?.1.split_once("000000\"")?.0.parse().ok()?;
    Some((firmware, watts))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_keeps_the_firmware_limit() {
        assert_eq!(parse(&render(20, 35)), Some((20, 35)));
        assert_eq!(parse(""), None);
    }
}
