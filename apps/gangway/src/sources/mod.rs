//! Hosts that Gangway finds besides the SSH config.

pub mod lan;
pub mod tailscale;

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// True when `bin` is a program on PATH.
pub fn on_path(bin: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(bin).is_file()))
}

/// The program's output, or None when it fails or runs longer than `limit`.
pub fn run(bin: &str, args: &[&str], limit: Duration) -> Option<String> {
    let mut child =
        Command::new(bin).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = out.read_to_string(&mut s);
        s
    });
    let end = Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(st)) => {
                let text = reader.join().ok()?;
                return st.success().then_some(text);
            }
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}
