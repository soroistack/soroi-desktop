//! Default sink volume. wpctl reads it; `pactl subscribe` says when to read again.

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::time::Duration;

use super::Tx;
use crate::model::{Update, Volume};

const SINK: &str = "@DEFAULT_AUDIO_SINK@";

/// Parses `Volume: 0.19 [MUTED]`.
fn parse(out: &str) -> Option<Volume> {
    let rest = out.trim().strip_prefix("Volume:")?.trim();
    let num = rest.split_whitespace().next()?.parse::<f64>().ok()?;
    Some(Volume { percent: (num * 100.0).round() as u32, muted: rest.contains("[MUTED]") })
}

fn read() -> Option<Volume> {
    let out = Command::new("wpctl").args(["get-volume", SINK]).output().ok()?;
    parse(&String::from_utf8_lossy(&out.stdout))
}

pub fn run(tx: Tx) {
    let mut last = None;
    let mut send = |v: Option<Volume>| {
        if v != last {
            last = v;
            return tx.send(Update::Volume(v)).is_ok();
        }
        true
    };
    loop {
        if !send(read()) {
            return;
        }
        let child = Command::new("pactl").arg("subscribe").stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
        let Ok(mut child) = child else {
            std::thread::sleep(Duration::from_secs(2));
            continue;
        };
        let reader = BufReader::new(child.stdout.take().expect("piped"));
        for line in reader.lines() {
            let Ok(line) = line else { break };
            // "Event 'change' on sink #56" and "on server" when the default sink changes.
            let relevant = (line.contains("sink") && !line.contains("sink-input")) || line.contains("server");
            if relevant && !send(read()) {
                let _ = child.kill();
                return;
            }
        }
        let _ = child.kill();
        let _ = child.wait();
        std::thread::sleep(Duration::from_secs(1));
    }
}

pub fn toggle_mute() {
    super::spawn_quiet("wpctl", &["set-mute", SINK, "toggle"]);
}

/// Steps the volume by `step` percent, up to 100.
pub fn change(step: i32) {
    let arg = format!("{}%{}", step.abs(), if step > 0 { "+" } else { "-" });
    super::spawn_quiet("wpctl", &["set-volume", "-l", "1.0", SINK, &arg]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_wpctl() {
        assert_eq!(parse("Volume: 0.19 [MUTED]\n"), Some(Volume { percent: 19, muted: true }));
        assert_eq!(parse("Volume: 1.00"), Some(Volume { percent: 100, muted: false }));
        assert_eq!(parse("nope"), None);
    }
}
