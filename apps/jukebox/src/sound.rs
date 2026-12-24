//! Sound on this computer. It runs Soloist, Spotify's own player without a window, while Jukebox is open.
//! Spotify does not let others hand out Soloist, so every computer gets it from Spotify.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use eframe::egui;
use serde_json::Value;

const DOWNLOAD: &str = "https://soloist-builds.spotifycdn.com";
/// Where the person makes the key for Soloist.
pub const KEY_PAGE: &str = "https://developer.spotify.com/dashboard/soloist";
/// Spotify's builds stop working after 90 days.
const MAX_AGE: Duration = Duration::from_secs(30 * 24 * 3600);
/// Soloist's exit code for a build that is too old.
const EXPIRED: i32 = 10;

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Off,
    Downloading,
    Starting,
    /// It runs, and waits until the person picks it in a Spotify app.
    Pairing,
    Ready,
    Failed(String),
}

pub struct Sound {
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Drop for Sound {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

impl Sound {
    pub fn still(state: State) -> Sound {
        Sound { state: Arc::new(Mutex::new(state)), stop: Default::default(), worker: None }
    }

    /// Starts Soloist in the background, and downloads it first when it is missing or old. `key` replaces the saved key.
    pub fn start(ctx: egui::Context, key: Option<String>) -> Sound {
        let (state, stop) = (Arc::new(Mutex::new(State::Starting)), Arc::new(AtomicBool::new(false)));
        let status = Status { state: state.clone(), ctx };
        let done = stop.clone();
        let worker = std::thread::spawn(move || {
            if let Err(e) = run(&status, &done, key) {
                status.set(State::Failed(e));
            }
        });
        Sound { state, stop, worker: Some(worker) }
    }

    /// Goes through the states for the demo, without a download.
    pub fn pretend(ctx: egui::Context) -> Sound {
        let sound = Sound::still(State::Downloading);
        let status = Status { state: sound.state.clone(), ctx };
        std::thread::spawn(move || {
            for (wait, state) in [(1, State::Pairing), (5, State::Ready)] {
                std::thread::sleep(Duration::from_secs(wait));
                status.set(state);
            }
        });
        sound
    }

    pub fn state(&self) -> State {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

#[derive(Clone)]
struct Status {
    state: Arc<Mutex<State>>,
    ctx: egui::Context,
}

impl Status {
    fn set(&self, s: State) {
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = s;
        self.ctx.request_repaint();
    }
}

/// The name this computer has among the Spotify devices.
pub fn device_name() -> &'static str {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| {
        let host = Command::new("uname").arg("-n").output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
        let host = host.unwrap_or_default();
        match host.trim().split('.').next() {
            Some(h) if !h.is_empty() => format!("Jukebox on {h}"),
            _ => "Jukebox".into(),
        }
    })
}

/// The end of the archive's name for this computer.
fn archive() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Some("x86_64"),
        ("linux", "aarch64") => Some("arm64"),
        ("linux", "arm") => Some("arm32"),
        ("macos", "aarch64") => Some("osx_arm64"),
        _ => None,
    }
}

/// Holds the program in `soloist`, and its key and sign-in in `data`.
fn home() -> Result<PathBuf, String> {
    let dir = dirs::data_local_dir().ok_or("No data folder")?.join("jukebox").join("soloist");
    fs::create_dir_all(dir.join("data")).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
    }
    Ok(dir)
}

fn download(home: &Path) -> Result<(), String> {
    let name = archive().ok_or("Spotify has no player for this kind of computer")?;
    let new = home.join("new");
    let _ = fs::remove_dir_all(&new);
    fs::create_dir_all(&new).map_err(|e| e.to_string())?;
    let file = new.join("soloist.tar.gz");
    let config = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(600))).build();
    let mut resp = ureq::Agent::new_with_config(config)
        .get(format!("{DOWNLOAD}/soloist_release_{name}.tar.gz"))
        .call()
        .map_err(|e| format!("Cannot download the player: {e}"))?;
    let mut out = fs::File::create(&file).map_err(|e| e.to_string())?;
    std::io::copy(&mut resp.body_mut().as_reader(), &mut out)
        .map_err(|e| format!("Cannot download the player: {e}"))?;
    // -m gives the file today's date, which tells its age later.
    let tar = Command::new("tar").arg("-xmzf").arg(&file).arg("-C").arg(&new).status();
    if !tar.is_ok_and(|s| s.success()) {
        return Err("Cannot unpack the player".into());
    }
    fs::rename(new.join("soloist"), home.join("soloist")).map_err(|e| e.to_string())?;
    let _ = fs::remove_dir_all(&new);
    Ok(())
}

fn is_old(program: &Path) -> bool {
    let age = fs::metadata(program).and_then(|m| m.modified()).ok().and_then(|m| m.elapsed().ok());
    age.is_none_or(|a| a > MAX_AGE)
}

/// Hands the key over on stdin, so that it never shows in a process list.
fn save_key(home: &Path, key: &str) -> Result<(), String> {
    let mut cmd = Command::new(home.join("soloist"));
    cmd.arg("setup-api-key").arg("--data-dir").arg(home.join("data"));
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Cannot start the player: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = writeln!(stdin, "{key}");
    }
    match child.wait() {
        Ok(s) if s.success() => Ok(()),
        _ => Err("The player did not take the key".into()),
    }
}

fn terminate(pid: u32) {
    let _ = Command::new("kill").arg(pid.to_string()).stderr(Stdio::null()).status();
}

/// Stops a Soloist that a crashed Jukebox left behind. It would play on, and block the new one.
fn stop_leftover(home: &Path) {
    let Ok(pid) = fs::read_to_string(home.join("data/soloist.pid")) else { return };
    let Ok(pid) = pid.trim().parse::<u32>() else { return };
    let ps = Command::new("ps").args(["-o", "args=", "-p", &pid.to_string()]).output();
    let program = home.join("soloist");
    if ps.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains(&*program.to_string_lossy())) {
        terminate(pid);
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn run(status: &Status, stop: &AtomicBool, key: Option<String>) -> Result<(), String> {
    let home = home()?;
    let program = home.join("soloist");
    stop_leftover(&home);
    if is_old(&program) {
        status.set(State::Downloading);
        let got = download(&home);
        // The build from last month still works, so a failed update can wait for the next start.
        if !program.exists() {
            got?;
        }
    }
    if let Some(k) = key {
        save_key(&home, &k)?;
    }
    let mut updated = false;
    while !stop.load(Ordering::Relaxed) {
        status.set(State::Starting);
        let log = home.join("data/jukebox.log");
        let out = fs::File::create(&log).map_err(|e| e.to_string())?;
        let cache = dirs::cache_dir().ok_or("No cache folder")?.join("jukebox");
        let mut child = Command::new(&program)
            .args(["--device-name", device_name(), "--integrator-name", "jukebox", "--ws", "127.0.0.1:0"])
            .arg("--data-dir")
            .arg(home.join("data"))
            // In MB. Without it the cache has no limit.
            .args(["--cache-size", "1000", "--cache-dir"])
            .arg(cache)
            .stdin(Stdio::null())
            .stdout(out.try_clone().map_err(|e| e.to_string())?)
            .stderr(out)
            .spawn()
            .map_err(|e| format!("Cannot start the player: {e}"))?;
        let Some(end) = watch(status, stop, &home, &mut child) else { return Ok(()) };
        if end.code() == Some(EXPIRED) && !updated {
            updated = true;
            status.set(State::Downloading);
            download(&home)?;
            continue;
        }
        let text = fs::read_to_string(&log).unwrap_or_default();
        let why = text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("it gave no reason");
        return Err(format!("The player stopped: {}", why.trim()));
    }
    Ok(())
}

/// Follows Soloist until it ends. None when Jukebox stopped it.
fn watch(status: &Status, stop: &AtomicBool, home: &Path, child: &mut Child) -> Option<ExitStatus> {
    let mut trace: Option<Child> = None;
    let mut next = Instant::now();
    let end = loop {
        if stop.load(Ordering::Relaxed) {
            terminate(child.id());
            let deadline = Instant::now() + Duration::from_secs(2);
            while matches!(child.try_wait(), Ok(None)) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(50));
            }
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        if let Ok(Some(end)) = child.try_wait() {
            break Some(end);
        }
        // The trace cannot connect until Soloist is up, so it starts again until it stays.
        let ended = trace.as_mut().is_none_or(|t| !matches!(t.try_wait(), Ok(None)));
        if ended && Instant::now() >= next {
            next = Instant::now() + Duration::from_secs(1);
            trace = follow(status, home);
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    if let Some(mut t) = trace {
        let _ = t.kill();
        let _ = t.wait();
    }
    end
}

/// Starts `soloist ctl trace`, which prints one event per line, and reads the sign-in from it.
fn follow(status: &Status, home: &Path) -> Option<Child> {
    let mut cmd = Command::new(home.join("soloist"));
    cmd.args(["ctl", "trace", "--data-dir"]).arg(home.join("data"));
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let out = child.stdout.take()?;
    let status = status.clone();
    std::thread::spawn(move || {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if let Some(on) = signed_in(&line) {
                status.set(if on { State::Ready } else { State::Pairing });
            }
        }
    });
    Some(child)
}

/// Whether Soloist has a sign-in, from a trace line like `1747654321000 {"type":"auth_state","logged_in":true}`.
fn signed_in(line: &str) -> Option<bool> {
    let v: Value = serde_json::from_str(line.split_once(' ')?.1).ok()?;
    (v["type"] == "auth_state").then(|| v["logged_in"] == true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_sign_in_from_the_trace() {
        let line = r#"1747654321000 {"type":"auth_state","logged_in":true,"is_active":false,"device_name":"Jukebox"}"#;
        assert_eq!(signed_in(line), Some(true));
        assert_eq!(signed_in(&line.replace("true", "false")), Some(false));
        assert_eq!(signed_in(r#"1 {"type":"volume_changed","volume":42}"#), None);
    }
}
