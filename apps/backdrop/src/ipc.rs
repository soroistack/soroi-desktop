//! The socket between `backdrop --daemon`, which draws the wallpaper, and the window or `--apply`.
//! One request per connection, one line each way:
//!
//! - `show <effect> <path>` shows the image. The answer is `ok` or `err <message>`.
//! - `query` answers one `<output> <path>` line per screen, then an empty line.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::backend::Effect;

pub fn socket_path() -> PathBuf {
    dirs::runtime_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("backdrop.sock")
}

fn request(line: &str) -> std::io::Result<Vec<String>> {
    let mut s = UnixStream::connect(socket_path())?;
    s.set_read_timeout(Some(Duration::from_secs(5)))?;
    s.write_all(format!("{line}\n").as_bytes())?;
    let mut lines = Vec::new();
    for l in BufReader::new(s).lines() {
        let l = l?;
        if l.is_empty() {
            break;
        }
        lines.push(l);
    }
    Ok(lines)
}

pub fn running() -> bool {
    UnixStream::connect(socket_path()).is_ok()
}

pub fn show(path: &Path, effect: Effect) -> Result<(), String> {
    let lines = request(&format!("show {} {}", effect.key(), path.display()))
        .map_err(|e| format!("cannot reach backdrop --daemon: {e}"))?;
    match lines.first().map(String::as_str) {
        Some("ok") => Ok(()),
        Some(l) => Err(l.strip_prefix("err ").unwrap_or(l).to_string()),
        None => Err("backdrop --daemon gave no answer".into()),
    }
}

/// The image on each screen.
pub fn query() -> Vec<(String, PathBuf)> {
    request("query")
        .unwrap_or_default()
        .iter()
        .filter_map(|l| l.split_once(' '))
        .map(|(o, p)| (o.to_string(), PathBuf::from(p)))
        .collect()
}

pub enum Request {
    Show(Effect, PathBuf),
    Query,
}

pub fn parse(line: &str) -> Option<Request> {
    let line = line.trim_end_matches(['\r', '\n']);
    if line == "query" {
        return Some(Request::Query);
    }
    let rest = line.strip_prefix("show ")?;
    let (effect, path) = rest.split_once(' ')?;
    Some(Request::Show(
        Effect::from_key(effect)?,
        PathBuf::from(path),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_parse() {
        assert!(matches!(parse("query\n"), Some(Request::Query)));
        match parse("show grow /w/a b.jpg\n") {
            Some(Request::Show(Effect::Grow, p)) => assert_eq!(p, PathBuf::from("/w/a b.jpg")),
            _ => panic!("show did not parse"),
        }
        assert!(parse("show sparkle /w/a.jpg").is_none());
        assert!(parse("dance").is_none());
    }
}
