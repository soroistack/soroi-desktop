use std::process::Command;

/// Runs a tool with fixed arguments, never through a shell. A missing tool gets an install hint.
pub fn run(cmd: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(cmd).args(args).output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound { missing(cmd) } else { format!("cannot run {cmd}: {e}") }
    })?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() { format!("{cmd} failed") } else { err });
    }
    Ok(stdout)
}

pub fn run_owned(cmd: &str, args: &[String]) -> Result<String, String> {
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    run(cmd, &refs)
}

pub fn has(cmd: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(cmd).is_file()))
}

fn missing(cmd: &str) -> String {
    let package = match cmd {
        "kscreen-doctor" => "kscreen",
        "xrandr" => "x11-xserver-utils (xrandr on Arch and Fedora)",
        "busctl" => "systemd",
        other => other,
    };
    format!("{cmd} is not installed. Install the {package} package.")
}
