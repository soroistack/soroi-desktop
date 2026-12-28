//! Finds the app binaries and runs them.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Claude Desktop on macOS starts servers with a short PATH, without Homebrew.
const MORE_DIRS: [&str; 3] = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"];

pub fn find(bin: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .chain(MORE_DIRS.iter().map(PathBuf::from))
        .chain(dirs::home_dir().map(|h| h.join(".local/bin")))
        .map(|d| d.join(bin))
        .find(|p| p.is_file())
}

/// The version that `<bin> --version` prints last, like `burrow 0.11.0`.
pub fn version(bin: &str) -> Option<(u32, u32, u32)> {
    let out = Command::new(find(bin)?).arg("--version").stdin(Stdio::null()).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut n = text.split_whitespace().last()?.split('.').map(|p| p.parse::<u32>().ok());
    Some((n.next()??, n.next()??, n.next()??))
}

/// Runs the app and waits. Returns stdout, or stderr when it fails.
pub fn run(bin: &str, args: &[&str], dir: Option<&Path>) -> Result<String, String> {
    let (code, stdout, stderr) = output(bin, args, dir)?;
    if code == 0 {
        return Ok(stdout);
    }
    Err(if stderr.is_empty() { format!("{bin} failed: {stdout}") } else { format!("{bin}: {stderr}") })
}

/// Runs the app and waits. Returns the exit code, stdout and stderr.
pub fn output(bin: &str, args: &[&str], dir: Option<&Path>) -> Result<(i32, String, String), String> {
    let path = find(bin).ok_or_else(|| format!("{bin} is not installed"))?;
    let mut cmd = Command::new(path);
    cmd.args(args).stdin(Stdio::null());
    if let Some(dir) = dir {
        cmd.current_dir(dir);
    }
    let out = cmd.output().map_err(|e| format!("{bin}: {e}"))?;
    let text = |b: &[u8]| String::from_utf8_lossy(b).trim_end().to_string();
    Ok((out.status.code().unwrap_or(-1), text(&out.stdout), text(&out.stderr).trim().to_string()))
}

/// Runs the app with `input` on stdin and waits. Returns stdout.
pub fn run_with_input(bin: &str, args: &[&str], input: &str, dir: Option<&Path>) -> Result<String, String> {
    let path = find(bin).ok_or_else(|| format!("{bin} is not installed"))?;
    let mut cmd = Command::new(path);
    cmd.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(dir) = dir {
        cmd.current_dir(dir);
    }
    let mut child = cmd.spawn().map_err(|e| format!("{bin}: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        std::io::Write::write_all(&mut stdin, input.as_bytes()).map_err(|e| format!("{bin}: {e}"))?;
    }
    let out = child.wait_with_output().map_err(|e| format!("{bin}: {e}"))?;
    let text = |b: &[u8]| String::from_utf8_lossy(b).trim().to_string();
    if out.status.success() { Ok(text(&out.stdout)) } else { Err(format!("{bin}: {}", text(&out.stderr))) }
}

/// Opens the app's window and does not wait for it.
pub fn open(bin: &str, args: &[&str]) -> Result<(), String> {
    let path = find(bin).ok_or_else(|| format!("{bin} is not installed"))?;
    let mut child = Command::new(path)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("{bin}: {e}"))?;
    // Reaps the window's process when it closes, so it leaves no zombie.
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// `~/x` and `x` both mean a path in the home folder. Claude often writes them so.
pub fn path(text: &str) -> PathBuf {
    let home = dirs::home_dir().unwrap_or_default();
    match text.strip_prefix("~") {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None if Path::new(text).is_relative() => home.join(text),
        None => text.into(),
    }
}

/// Keeps the first `max` lines and says how many it left out.
pub fn first_lines(text: &str, max: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() <= max {
        return text.to_string();
    }
    format!("{}\n… {} more lines. Use more words to narrow it down.", lines[..max].join("\n"), lines.len() - max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_start_in_home() {
        let home = dirs::home_dir().unwrap();
        assert_eq!(path("~/Downloads"), home.join("Downloads"));
        assert_eq!(path("Downloads/a.pdf"), home.join("Downloads/a.pdf"));
        assert_eq!(path("/tmp/a"), PathBuf::from("/tmp/a"));
    }

    #[test]
    fn long_output_is_cut() {
        let text = (1..=5).map(|n| n.to_string()).collect::<Vec<_>>().join("\n");
        assert_eq!(first_lines(&text, 5), text);
        assert!(first_lines(&text, 2).starts_with("1\n2\n… 3 more lines"));
    }
}
