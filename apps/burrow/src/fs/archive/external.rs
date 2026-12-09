//! Formats Burrow cannot read itself: rar, disk images and packages. bsdtar reads them, 7z and unrar take over when
//! it is missing.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use super::Fail;
use crate::fs::ops::Progress;

fn which(bin: &str) -> bool {
    let Some(paths) = std::env::var_os("PATH") else { return false };
    std::env::split_paths(&paths).any(|d| d.join(bin).is_file())
}

fn seven_zip() -> Option<&'static str> {
    ["7z", "7zz", "7za"].into_iter().find(|b| which(b))
}

/// Unpacks `a` into the empty folder `into`. Stop kills the tool.
pub(super) fn extract(a: &Path, into: &Path, p: &Progress) -> Result<(), Fail> {
    let rar = a.extension().is_some_and(|e| e.eq_ignore_ascii_case("rar"));
    let mut c;
    if which("bsdtar") {
        c = Command::new("bsdtar");
        c.arg("-xf").arg(a).arg("-C").arg(into);
    } else if rar && which("unrar") {
        c = Command::new("unrar");
        c.args(["x", "-y", "-idq"]).arg(a).arg(into);
    } else if let Some(bin) = seven_zip() {
        c = Command::new(bin);
        let mut out = OsString::from("-o");
        out.push(into);
        c.args(["x", "-y", "-bd"]).arg(out).arg(a);
    } else {
        return Err(Fail::Msg("Install bsdtar to open this archive (package libarchive-tools on Debian and Ubuntu)".into()));
    }
    let prog = c.get_program().to_string_lossy().into_owned();
    let mut child = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| Fail::Msg(format!("{prog}: {e}")))?;
    // Reads stderr on its own thread, so a chatty tool never blocks on a full pipe.
    let mut stderr = child.stderr.take();
    let err_reader = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(e) = &mut stderr {
            let _ = e.read_to_string(&mut s);
        }
        s
    });
    let status = loop {
        if p.stopped() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Fail::Stopped);
        }
        if let Some(s) = child.try_wait()? {
            break s;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    if status.success() {
        return Ok(());
    }
    let err = err_reader.join().unwrap_or_default();
    let line = err.lines().map(str::trim).rfind(|l| !l.is_empty()).map(str::to_string);
    Err(Fail::Msg(line.unwrap_or_else(|| format!("{prog} failed ({status})"))))
}

/// The first `max` paths in the archive, from bsdtar.
pub(super) fn names(a: &Path, max: usize) -> Option<Vec<String>> {
    if !which("bsdtar") {
        return None;
    }
    let mut child = Command::new("bsdtar").arg("-tf").arg(a).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let reader = BufReader::new(child.stdout.take()?);
    let lines: Vec<String> = reader.lines().map_while(Result::ok).take(max).map(|l| l.trim_start_matches("./").to_string()).collect();
    let _ = child.kill();
    let _ = child.wait();
    Some(lines)
}
