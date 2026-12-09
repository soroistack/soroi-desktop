//! The sync engine. It runs in the tray process (or once, with `--sync-once`). Each pass lists the
//! folders, hashes new and changed files, asks the server which hashes it has, and uploads the rest,
//! newest first. It never deletes or changes anything, here or in the library.

use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::account::Account;
use crate::api::{Api, ApiError, UploadFile};
use crate::index::{Entry, Index, State};
use crate::scan::{self, MAX_BYTES, SETTLE};
use crate::settings::Settings;
use crate::status::{Phase, Status};

/// After a lost connection the next pass starts this soon.
const OFFLINE_RETRY: Duration = Duration::from_secs(60);
/// Files still being copied are tried again this soon.
const SETTLE_RETRY: Duration = Duration::from_secs(20);
const INDEX_SAVE: Duration = Duration::from_secs(60);
const PUBLISH: Duration = Duration::from_millis(500);
const KEEP_REFUSED: usize = 20;
const KEEP_RECENT: usize = 5;

#[derive(Default)]
pub struct Control {
    pub paused: AtomicBool,
    pub quit: AtomicBool,
    pub sync_now: AtomicBool,
}

impl Control {
    fn stopped(&self) -> bool {
        self.paused.load(Ordering::Relaxed) || self.quit.load(Ordering::Relaxed)
    }
}

pub type Shared = Arc<Mutex<Status>>;
type OnChange = Arc<dyn Fn() + Send + Sync>;

/// The window asks the tray for a pass now by making this file.
fn sync_now_path() -> Option<PathBuf> {
    Some(crate::status::path()?.with_file_name("sync-now"))
}

pub fn request_sync_now() {
    if let Some(p) = sync_now_path() {
        let _ = std::fs::write(p, b"");
    }
}

/// Flips pause in the settings file, which the engine and the window both read.
pub fn set_paused(paused: bool) {
    let mut s = Settings::load();
    s.paused = paused;
    s.save();
}

/// Starts the engine on its own thread. `on_change` runs after each status change.
pub fn spawn(on_change: impl Fn() + Send + Sync + 'static) -> (Shared, Arc<Control>) {
    let previous = Status::load().unwrap_or_default();
    let status = Status {
        last_synced: previous.last_synced,
        recent: previous.recent,
        refused: previous.refused,
        pid: std::process::id(),
        ..Status::default()
    };
    let shared: Shared = Arc::new(Mutex::new(status));
    let control = Arc::new(Control::default());
    control.paused.store(Settings::load().paused, Ordering::Relaxed);
    // Watches pause and "sync now" every second, so pause stops an upload half way.
    let watch = control.clone();
    std::thread::spawn(move || {
        while !watch.quit.load(Ordering::Relaxed) {
            watch.paused.store(Settings::load().paused, Ordering::Relaxed);
            if let Some(p) = sync_now_path()
                && std::fs::remove_file(p).is_ok()
            {
                watch.sync_now.store(true, Ordering::Relaxed);
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
    let mut engine = Engine::new(shared.clone(), control.clone(), Arc::new(on_change), true);
    std::thread::spawn(move || engine.run());
    (shared, control)
}

/// `--sync-once`: one pass in the foreground. Prints each new headline.
pub fn once() -> Result<Status, String> {
    let account = Account::load().ok_or("Not connected. Connect to Soroi in the app's Settings first.")?;
    let settings = Settings::load();
    if settings.folders.is_empty() {
        return Err("No folders to back up. Add one in the app.".into());
    }
    let shared: Shared = Arc::new(Mutex::new(Status { pid: std::process::id(), ..Status::default() }));
    let last = Arc::new(Mutex::new(String::new()));
    let printer = shared.clone();
    let on_change = move || {
        let Ok(s) = printer.lock() else { return };
        let line = s.headline();
        if let Ok(mut last) = last.lock()
            && *last != line
        {
            println!("{line}");
            *last = line;
        }
    };
    let mut engine = Engine::new(shared.clone(), Arc::new(Control::default()), Arc::new(on_change), false);
    engine.pass(&settings, &account);
    let status = shared.lock().map_err(|e| e.to_string())?.clone();
    Ok(status)
}

enum End {
    Done { again_soon: bool },
    Stopped,
    Offline,
    SignedOut,
}

struct Engine {
    shared: Shared,
    control: Arc<Control>,
    on_change: OnChange,
    /// The tray writes the status file. `--sync-once` leaves the tray's file alone.
    write_file: bool,
    index: Option<Index>,
    zone: String,
    last_publish: Instant,
    last_index_save: Instant,
}

fn file_name(p: &Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}

fn now_ms() -> i64 {
    scan::millis(std::time::SystemTime::now())
}

/// SHA-256 of a file, read in 1 MiB pieces. None when `stop` asks to stop half way.
fn hash_file(path: &Path, stop: &dyn Fn() -> bool) -> std::io::Result<Option<String>> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        if stop() {
            return Ok(None);
        }
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(Some(h.finalize().iter().map(|b| format!("{b:02x}")).collect()))
}

impl Engine {
    fn new(shared: Shared, control: Arc<Control>, on_change: OnChange, write_file: bool) -> Engine {
        Engine {
            shared,
            control,
            on_change,
            write_file,
            index: None,
            zone: crate::api::local_zone(),
            last_publish: Instant::now(),
            last_index_save: Instant::now(),
        }
    }

    fn update(&mut self, force: bool, f: impl FnOnce(&mut Status)) {
        let snapshot = match self.shared.lock() {
            Ok(mut s) => {
                let before = s.phase;
                f(&mut s);
                (force || s.phase != before || self.last_publish.elapsed() >= PUBLISH).then(|| s.clone())
            }
            Err(_) => None,
        };
        if let Some(s) = snapshot {
            self.last_publish = Instant::now();
            if self.write_file {
                s.save();
            }
            (self.on_change)();
        }
    }

    fn save_index(&mut self, force: bool) {
        if !force && self.last_index_save.elapsed() < INDEX_SAVE {
            return;
        }
        self.last_index_save = Instant::now();
        if let Some(i) = &self.index
            && let Err(e) = i.save()
        {
            eprintln!("soroi-photos: cannot save the index: {e}");
        }
    }

    fn run(&mut self) {
        let mut next_pass = Instant::now();
        let mut last_key = String::new();
        let mut signed_out_token: Option<String> = None;
        while !self.control.quit.load(Ordering::Relaxed) {
            let settings = Settings::load();
            let account = Account::load();
            let idle = match &account {
                None => Some(Phase::NotConnected),
                Some(a) if signed_out_token.as_deref() == Some(a.token.as_str()) => Some(Phase::SignedOut),
                Some(_) if settings.folders.is_empty() => Some(Phase::NoFolders),
                Some(_) if self.control.paused.load(Ordering::Relaxed) => Some(Phase::Paused),
                Some(_) => None,
            };
            if let Some(phase) = idle {
                self.update(false, |s| {
                    s.phase = phase;
                    s.current = None;
                });
            } else if let Some(account) = account {
                let key = format!("{}|{}|{:?}", account.server, account.token, settings.folders);
                let now = Instant::now();
                if key != last_key || now >= next_pass || self.control.sync_now.swap(false, Ordering::Relaxed) {
                    last_key = key;
                    let every = Duration::from_secs(u64::from(settings.scan_minutes) * 60);
                    next_pass = Instant::now()
                        + match self.pass(&settings, &account) {
                            End::Done { again_soon: true } => SETTLE_RETRY,
                            End::Done { again_soon: false } => every,
                            End::Offline => OFFLINE_RETRY,
                            // Resume starts a new pass at once.
                            End::Stopped => Duration::ZERO,
                            End::SignedOut => {
                                signed_out_token = Some(account.token.clone());
                                every
                            }
                        };
                }
            }
            for _ in 0..8 {
                if self.control.quit.load(Ordering::Relaxed) || self.control.sync_now.load(Ordering::Relaxed) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        }
        self.save_index(true);
    }

    fn pass(&mut self, settings: &Settings, account: &Account) -> End {
        let key = format!("{}|{}", account.server, account.email);
        if self.index.as_ref().is_none_or(|i| i.account != key) {
            self.index = Some(Index::load(&key));
        }
        self.update(true, |s| {
            s.phase = Phase::Scanning;
            s.current = None;
            s.problem = None;
            s.uploaded = 0;
            s.waiting = 0;
        });
        let control = self.control.clone();
        let stop = move || control.stopped();
        let (found, problems) = scan::walk(&settings.folders, &stop);
        if stop() {
            return End::Stopped;
        }
        let problem = problems.first().cloned();
        let mut index = self.index.take().unwrap_or_default();
        let unread = found.iter().filter(|f| index.fresh(&f.path, f.size, f.modified).is_none()).count();
        let found_count = found.len();
        self.update(true, |s| {
            s.found = found_count;
            s.waiting = unread;
            s.problem = problem;
        });

        let now = now_ms();
        let mut seen = HashSet::new();
        let mut on_server = 0;
        let mut settling = false;
        let mut todo: Vec<(scan::Found, String)> = Vec::new();
        let mut end = None;
        for f in found {
            seen.insert(f.path.clone());
            if now - f.modified < SETTLE.as_millis() as i64 {
                settling = true;
                continue;
            }
            if let Some(e) = index.fresh(&f.path, f.size, f.modified) {
                match &e.state {
                    State::Sent => on_server += 1,
                    State::Waiting => todo.push((f.clone(), e.sha256.clone())),
                    State::Refused(_) => {}
                }
                continue;
            }
            let name = file_name(&f.path);
            if f.size > MAX_BYTES {
                let why = "bigger than 8 GB".to_string();
                self.update(false, |s| s.refused_push(&f.path, &why));
                index.files.insert(f.path.clone(), Entry { size: f.size, modified: f.modified, sha256: String::new(), state: State::Refused(why) });
                continue;
            }
            self.update(false, |s| s.current = Some(name));
            match hash_file(&f.path, &stop) {
                Ok(Some(sha)) => {
                    index.files.insert(
                        f.path.clone(),
                        Entry { size: f.size, modified: f.modified, sha256: sha.clone(), state: State::Waiting },
                    );
                    todo.push((f, sha));
                }
                Ok(None) => {
                    end = Some(End::Stopped);
                    break;
                }
                // Unreadable now, maybe still being written. The next pass tries again.
                Err(_) => settling = true,
            }
            self.update(false, |s| s.waiting = s.waiting.saturating_sub(1));
            if self.last_index_save.elapsed() >= INDEX_SAVE {
                self.index = Some(index);
                self.save_index(false);
                index = self.index.take().unwrap_or_default();
            }
        }
        self.index = Some(index);
        if let Some(end) = end {
            self.save_index(true);
            return end;
        }

        let api = Api::new(&account.server, &account.token);
        let hashes: Vec<String> = todo.iter().map(|(_, h)| h.clone()).collect::<HashSet<_>>().into_iter().collect();
        let mut sent_hashes = HashSet::new();
        match api.known(&hashes) {
            Ok(known) => sent_hashes = known,
            Err(e) => {
                if let Some(end) = self.stop_for(&e) {
                    return end;
                }
            }
        }
        let index = self.index.as_mut().expect("index loaded above");
        for (f, sha) in &todo {
            if sent_hashes.contains(sha)
                && let Some(e) = index.files.get_mut(&f.path)
            {
                e.state = State::Sent;
                on_server += 1;
            }
        }
        todo.retain(|(_, sha)| !sent_hashes.contains(sha));
        let left = todo.len();
        self.update(true, |s| {
            s.phase = if left == 0 { Phase::Scanning } else { Phase::Uploading };
            s.on_server = on_server;
            s.waiting = left;
            s.current = None;
        });

        let mut failed = 0;
        for (f, sha) in todo {
            if self.control.stopped() {
                self.save_index(true);
                return End::Stopped;
            }
            // The same file in two folders goes up once.
            if sent_hashes.contains(&sha) {
                self.mark(&f.path, State::Sent);
                self.update(false, |s| {
                    s.on_server += 1;
                    s.waiting = s.waiting.saturating_sub(1);
                });
                continue;
            }
            let name = file_name(&f.path);
            let size = f.size;
            self.update(true, |s| {
                s.current = Some(name);
                s.current_size = size;
                s.current_sent = 0;
            });
            let Some(mime) = scan::media_type(&f.path) else { continue };
            let file = UploadFile { path: f.path.clone(), mime, modified: f.modified, zone: self.zone.clone() };
            let result = self.upload_with_progress(&api, &file);
            match result {
                Ok(_) => {
                    sent_hashes.insert(sha);
                    self.mark(&f.path, State::Sent);
                    let path = f.path.display().to_string();
                    self.update(true, |s| {
                        s.on_server += 1;
                        s.uploaded += 1;
                        s.waiting = s.waiting.saturating_sub(1);
                        s.recent.insert(0, path);
                        s.recent.truncate(KEEP_RECENT);
                    });
                }
                Err(ApiError::Refused(why)) => {
                    self.mark(&f.path, State::Refused(why.clone()));
                    self.update(true, |s| {
                        s.refused_push(&f.path, &why);
                        s.waiting = s.waiting.saturating_sub(1);
                    });
                }
                Err(ApiError::Server(e)) => {
                    failed += 1;
                    self.update(true, |s| {
                        s.problem = Some(format!("{}: {e}", file_name(&f.path)));
                        s.waiting = s.waiting.saturating_sub(1);
                    });
                }
                Err(e) => {
                    self.save_index(true);
                    return self.stop_for(&e).unwrap_or(End::Stopped);
                }
            }
            self.save_index(false);
        }

        if problems.is_empty()
            && let Some(i) = self.index.as_mut()
        {
            i.keep_only(&seen);
        }
        self.save_index(true);
        let complete = failed == 0 && !settling;
        self.update(true, |s| {
            s.phase = Phase::UpToDate;
            s.current = None;
            s.waiting = 0;
            if complete {
                s.last_synced = Some(now_ms());
            }
        });
        End::Done { again_soon: settling }
    }

    /// Network and token errors end the pass. Other errors let it go on.
    fn stop_for(&mut self, e: &ApiError) -> Option<End> {
        let (phase, end) = match e {
            ApiError::Unauthorized => (Phase::SignedOut, End::SignedOut),
            ApiError::Network(_) => (Phase::Offline, End::Offline),
            ApiError::Stopped => return Some(End::Stopped),
            ApiError::Server(_) | ApiError::Refused(_) => {
                let text = e.to_string();
                self.update(true, |s| s.problem = Some(text));
                return None;
            }
        };
        let text = e.to_string();
        self.update(true, |s| {
            s.phase = phase;
            s.current = None;
            s.problem = Some(text);
        });
        Some(end)
    }

    fn mark(&mut self, path: &Path, state: State) {
        if let Some(e) = self.index.as_mut().and_then(|i| i.files.get_mut(path)) {
            e.state = state;
        }
    }

    /// Uploads on a helper thread and publishes the sent bytes twice a second.
    fn upload_with_progress(&mut self, api: &Api, file: &UploadFile) -> crate::api::Result<crate::api::Uploaded> {
        let sent = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        std::thread::scope(|scope| {
            let worker = scope.spawn(|| api.upload(file, sent.clone(), stop.clone()));
            while !worker.is_finished() {
                std::thread::sleep(Duration::from_millis(200));
                if self.control.stopped() {
                    stop.store(true, Ordering::Relaxed);
                }
                let n = sent.load(Ordering::Relaxed);
                self.update(false, |s| s.current_sent = n);
            }
            worker.join().unwrap_or(Err(ApiError::Stopped))
        })
    }
}

impl Status {
    fn refused_push(&mut self, path: &Path, why: &str) {
        let p = path.display().to_string();
        self.refused.retain(|(f, _)| *f != p);
        self.refused.insert(0, (p, why.to_string()));
        self.refused.truncate(KEEP_REFUSED);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_files_and_stops_when_asked() {
        let p = std::env::temp_dir().join(format!("soroi-photos-hash-{}", std::process::id()));
        std::fs::write(&p, b"abc").unwrap();
        assert_eq!(
            hash_file(&p, &|| false).unwrap().as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
        assert_eq!(hash_file(&p, &|| true).unwrap(), None);
        std::fs::remove_file(&p).unwrap();
    }
}
