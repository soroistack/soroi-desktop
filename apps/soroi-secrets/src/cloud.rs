//! The Soroi connection: the API token from the browser sign-in, and the sync loop. Network calls
//! run on worker threads; their results come back to the app's thread, which does the crypto.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::api::{Api, ApiError, PulledVault, PushItem, Pushed, Remote, Rotate, ServerAccount};
use crate::store::Member;
use crate::sync::{Report, Upkeep};
use crate::vault::Session;

const EVERY: Duration = Duration::from_secs(60);
const AFTER_EDIT: Duration = Duration::from_secs(2);
const RETRY: Duration = Duration::from_secs(60);

/// The API token and this device's id. Readable only by the user.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Connection {
    pub server: String,
    pub token: String,
    pub workspace: String,
    pub email: String,
    pub device_id: String,
    /// The X25519 key of this device, for adding a phone by QR later.
    pub device_private: String,
}

fn path() -> PathBuf {
    crate::settings::config_dir().join("connection")
}

impl Connection {
    pub fn load() -> Option<Connection> {
        Connection::parse(&std::fs::read_to_string(path()).ok()?)
    }

    pub fn parse(text: &str) -> Option<Connection> {
        let mut c = Connection::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let v = v.trim().to_string();
            match k.trim() {
                "server" => c.server = v,
                "token" => c.token = v,
                "workspace" => c.workspace = v,
                "email" => c.email = v,
                "device_id" => c.device_id = v,
                "device_private" => c.device_private = v,
                _ => {}
            }
        }
        (!c.token.is_empty() && !c.server.is_empty()).then_some(c)
    }

    pub fn save(&self) -> Result<(), String> {
        let clean = |s: &str| s.replace(['\n', '\r'], " ");
        let text = format!(
            "server={}\ntoken={}\nworkspace={}\nemail={}\ndevice_id={}\ndevice_private={}\n",
            clean(&self.server),
            clean(&self.token),
            clean(&self.workspace),
            clean(&self.email),
            clean(&self.device_id),
            clean(&self.device_private),
        );
        crate::store::write_private(&path(), text.as_bytes())
    }

    /// Forgets the token here. `signin::sign_out` ends it on the server. The device stays in the list on the web until
    /// it is removed there.
    pub fn forget() {
        let _ = std::fs::remove_file(path());
    }

    pub fn api(&self) -> Api {
        Api::new(&self.server, &self.token)
    }

    /// Gives this computer a device id and key, and registers it with the token.
    pub fn register(&mut self) -> Result<(), ApiError> {
        if self.device_id.is_empty() {
            self.device_id = crate::model::new_id();
        }
        let private = match soroi_secrets_crypto::unb64(&self.device_private)
            .ok()
            .and_then(|b| <[u8; 32]>::try_from(b.as_slice()).ok())
        {
            Some(p) => p,
            None => {
                let k = soroi_secrets_crypto::random_key()
                    .map_err(|e| ApiError::Server(e.to_string()))?;
                self.device_private = soroi_secrets_crypto::b64(&k[..]);
                *k
            }
        };
        let public = soroi_secrets_crypto::b64(&soroi_secrets_crypto::x25519_public(&private));
        let name = std::fs::read_to_string("/etc/hostname")
            .ok()
            .map(|h| h.trim().to_string())
            .filter(|h| !h.is_empty())
            .unwrap_or_else(|| "Secrets desktop".into());
        self.api().register_device(&self.device_id, &name, &public)
    }
}

/// What the server knows about this person, after a sign-in.
pub enum Found {
    /// No account on the server yet. This computer's account goes up.
    NoAccount { user_id: String },
    /// The account this computer already has.
    Same,
    /// Another account: sign in to it with its master password and secret key.
    Other(ServerAccount),
}

pub fn look_up(api: &Api, local_account: Option<&str>) -> Result<(String, Found), ApiError> {
    let user_id = api.me()?;
    let found = match api.account_get()? {
        None => Found::NoAccount {
            user_id: user_id.clone(),
        },
        Some(a) if Some(a.account_id.as_str()) == local_account => Found::Same,
        Some(a) => Found::Other(a),
    };
    Ok((user_id, found))
}

enum Step {
    /// The account's ML-KEM key, for an account from before it.
    Kem(Result<bool, ApiError>),
    /// The new keyset after a password change or a new recovery kit.
    Keyset(Result<(), ApiError>),
    /// Vaults made here and created on the server now.
    Published(Result<Vec<String>, ApiError>),
    Pulled(Result<Vec<PulledVault>, ApiError>),
    Upkept(Result<Vec<(String, Vec<Member>)>, ApiError>),
    Rotated(Result<(), ApiError>),
    Pushed(Result<Vec<(String, Pushed)>, ApiError>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Idle,
    Syncing,
    Offline(String),
    /// The token stopped working. Sync waits for a new sign-in.
    SignedOut(String),
}

pub struct Cloud {
    pub conn: Option<Connection>,
    pub status: Status,
    pub last_sync: Option<chrono::DateTime<chrono::Local>>,
    pub notes: Vec<String>,
    step: Option<Receiver<Step>>,
    next_at: Instant,
    last_try: Option<Instant>,
    rounds: u32,
    report: Report,
    /// Items still waiting after the last sync (rejected ones). A new edit changes the count.
    left: usize,
}

impl Cloud {
    pub fn new(conn: Option<Connection>) -> Cloud {
        Cloud {
            conn,
            status: Status::Idle,
            last_sync: None,
            notes: vec![],
            step: None,
            next_at: Instant::now(),
            last_try: None,
            rounds: 0,
            report: Report::default(),
            left: 0,
        }
    }

    pub fn busy(&self) -> bool {
        self.step.is_some()
    }

    /// Syncs at the next tick.
    pub fn soon(&mut self) {
        self.next_at = Instant::now();
        if matches!(self.status, Status::SignedOut(_)) {
            self.status = Status::Idle;
        }
    }

    fn run(&mut self, ctx: &egui::Context, f: impl FnOnce(Api) -> Step + Send + 'static) {
        let Some(c) = &self.conn else { return };
        let api = c.api();
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(f(api));
            ctx.request_repaint();
        });
        self.step = Some(rx);
    }

    /// Starts a sync round: the ML-KEM key goes up first when the server has none.
    fn start(&mut self, ctx: &egui::Context, s: &Session) {
        self.status = Status::Syncing;
        self.last_try = Some(Instant::now());
        match s.kem_due() {
            Some((public, sig)) => {
                self.run(ctx, move |api| Step::Kem(api.add_kem(&public, &sig)));
            }
            None => self.send(ctx, s),
        }
    }

    /// The keyset and new vaults go up, then the pull.
    fn send(&mut self, ctx: &egui::Context, s: &Session) {
        if let Some((keyset, recovery)) = s.keyset_due() {
            return self.run(ctx, move |api| {
                Step::Keyset(api.account_update_keyset(&keyset, Some(&recovery)))
            });
        }
        match s.unpublished() {
            Ok(vaults) if !vaults.is_empty() => self.run(ctx, move |api| {
                let mut done = vec![];
                for v in &vaults {
                    if let Err(e) = api.vault_create(v) {
                        return Step::Published(Err(e));
                    }
                    done.push(v.id.clone());
                }
                Step::Published(Ok(done))
            }),
            Ok(_) => self.pull(ctx, s),
            Err(e) => self.fail(ApiError::Server(e)),
        }
    }

    /// Drops a running step, for a lock or another account.
    pub fn stop(&mut self) {
        self.step = None;
        self.status = Status::Idle;
        self.next_at = Instant::now();
        self.last_try = None;
    }

    fn pull(&mut self, ctx: &egui::Context, s: &Session) {
        let cursors: BTreeMap<String, u64> = s.cursors();
        self.status = Status::Syncing;
        self.last_try = Some(Instant::now());
        self.run(ctx, move |api| Step::Pulled(api.pull(&cursors)));
    }

    fn push(&mut self, ctx: &egui::Context, s: &mut Session) -> bool {
        let batch: Vec<PushItem> = s.plan_push(None).into_iter().take(500).collect();
        if batch.is_empty() {
            return false;
        }
        self.run(ctx, move |api| Step::Pushed(api.push(&batch, None)));
        true
    }

    fn fail(&mut self, e: ApiError) {
        self.step = None;
        self.status = match e {
            ApiError::Unauthorized(m) => Status::SignedOut(m),
            ApiError::Network(m) | ApiError::Server(m) => Status::Offline(m),
        };
        self.next_at = Instant::now() + RETRY;
    }

    fn finish(&mut self, s: &Session) {
        self.left = s.unsynced_count();
        self.step = None;
        self.status = Status::Idle;
        self.last_sync = Some(chrono::Local::now());
        self.next_at = Instant::now() + EVERY;
        self.notes = std::mem::take(&mut self.report.notes);
    }

    /// Call on every frame while unlocked.
    pub fn tick(&mut self, ctx: &egui::Context, s: &mut Session) {
        if self.conn.is_none() || s.account.local {
            return;
        }
        if let Some(rx) = &self.step {
            let Ok(step) = rx.try_recv() else { return };
            self.step = None;
            self.handle(ctx, s, step);
            return;
        }
        if matches!(self.status, Status::SignedOut(_)) {
            return;
        }
        let edited = s.unsynced_count() != self.left
            && self.last_try.is_none_or(|t| t.elapsed() > AFTER_EDIT);
        if Instant::now() >= self.next_at || edited {
            self.rounds = 0;
            self.report = Report::default();
            self.start(ctx, s);
        } else {
            ctx.request_repaint_after(
                self.next_at
                    .saturating_duration_since(Instant::now())
                    .min(AFTER_EDIT),
            );
        }
    }

    fn handle(&mut self, ctx: &egui::Context, s: &mut Session, step: Step) {
        match step {
            Step::Kem(answer) => match s.kem_answer(answer) {
                Ok(()) => self.send(ctx, s),
                Err(e) => self.fail(e),
            },
            Step::Keyset(Ok(())) => match s.keyset_sent() {
                Ok(()) => self.send(ctx, s),
                Err(e) => self.fail(ApiError::Server(e)),
            },
            Step::Published(Ok(ids)) => match s.published(&ids) {
                Ok(()) => self.pull(ctx, s),
                Err(e) => self.fail(ApiError::Server(e)),
            },
            Step::Keyset(Err(e))
            | Step::Published(Err(e))
            | Step::Pulled(Err(e))
            | Step::Rotated(Err(e))
            | Step::Pushed(Err(e))
            | Step::Upkept(Err(e)) => self.fail(e),
            Step::Pulled(Ok(vaults)) => {
                if let Err(e) = s.apply_pull(vaults, &mut self.report) {
                    return self.fail(ApiError::Server(e));
                }
                let jobs = s.plan_upkeep(&mut self.report);
                if jobs.is_empty() {
                    if !self.push(ctx, s) {
                        self.finish(s);
                    }
                    return;
                }
                self.run(ctx, move |api| {
                    let mut rotations = vec![];
                    for job in jobs {
                        let r = match job {
                            Upkeep::Grant {
                                vault_id,
                                key_version,
                                grants,
                            } => api.grant_keys(&vault_id, key_version, &grants).map(|_| ()),
                            Upkeep::Upgrade(u) => api.upgrade_key(&u),
                            Upkeep::Rotate {
                                vault_id,
                                member_ids,
                            } => api
                                .people_keys(&member_ids)
                                .map(|m| rotations.push((vault_id, m))),
                        };
                        if let Err(e) = r {
                            return Step::Upkept(Err(e));
                        }
                    }
                    Step::Upkept(Ok(rotations))
                });
            }
            Step::Upkept(Ok(rotations)) => {
                let plans: Vec<Rotate> = rotations
                    .into_iter()
                    .filter_map(|(vault_id, members)| {
                        match s.plan_rotate(&vault_id, &members, &mut self.report) {
                            Ok(p) => Some(p),
                            Err(e) => {
                                self.report.notes.push(e);
                                None
                            }
                        }
                    })
                    .collect();
                if plans.is_empty() {
                    if !self.push(ctx, s) {
                        self.finish(s);
                    }
                    return;
                }
                self.run(ctx, move |api| {
                    for p in &plans {
                        if let Err(e) = api.rotate(p) {
                            return Step::Rotated(Err(e));
                        }
                    }
                    Step::Rotated(Ok(()))
                });
            }
            Step::Rotated(Ok(())) => self.again(ctx, s),
            Step::Pushed(Ok(results)) => {
                let progress = results
                    .iter()
                    .any(|(_, p)| matches!(p, Pushed::Accepted(_)));
                let conflicts = match s.apply_push(&results, &mut self.report) {
                    Ok(c) => c,
                    Err(e) => return self.fail(ApiError::Server(e)),
                };
                if conflicts > 0 {
                    self.again(ctx, s);
                } else if !(progress && self.push(ctx, s)) {
                    self.finish(s);
                }
            }
        }
    }

    /// Pulls again after a key change or a conflict, a few times at most.
    fn again(&mut self, ctx: &egui::Context, s: &Session) {
        self.rounds += 1;
        if self.rounds > 3 {
            self.finish(s);
        } else {
            self.pull(ctx, s);
        }
    }
}

/// Runs against a real server: `SOROI_SECRETS_LIVE=<dir> cargo test live -- --ignored`.
/// `<dir>` holds `conn-a` and `conn-b`, two connection files of the same test user.
#[cfg(test)]
mod live {
    use super::*;
    use crate::model::Kind;
    use crate::sync::Previous;
    use crate::vault::tests::{login, temp_store};
    use soroi_secrets_crypto::Code;

    const PASSWORD: &str = "live test master password";

    fn conn(dir: &str, name: &str) -> Connection {
        let mut c =
            Connection::parse(&std::fs::read_to_string(format!("{dir}/{name}")).unwrap()).unwrap();
        c.register().unwrap();
        c
    }

    #[test]
    #[ignore]
    fn live_sync_between_two_devices() {
        let Ok(dir) = std::env::var("SOROI_SECRETS_LIVE") else {
            return;
        };
        let (ca, cb) = (conn(&dir, "conn-a"), conn(&dir, "conn-b"));
        let (api_a, api_b) = (ca.api(), cb.api());
        let kit_path = format!("{dir}/kit");

        // Device A: the account goes up on the first run; later runs sign in to it.
        let local = Session::create(temp_store("live-local"), PASSWORD, None)
            .unwrap()
            .0;
        let mut a = match look_up(&api_a, Some(&local.account.account_id)).unwrap() {
            (user_id, Found::NoAccount { .. }) => {
                let (mut s, kit) =
                    Session::create(temp_store("live-a"), PASSWORD, Some(&user_id)).unwrap();
                s.upload(&api_a).unwrap();
                std::fs::write(&kit_path, kit.secret_key.text().as_bytes()).unwrap();
                s
            }
            (_, Found::Other(acc)) => {
                let sk = std::fs::read_to_string(&kit_path).unwrap();
                let mut local = local;
                local
                    .add(
                        None,
                        login("Local router", "http://192.168.1.1", "admin", "pw"),
                    )
                    .unwrap();
                let prev: Previous = local.previous().unwrap();
                Session::join(temp_store("live-a"), &api_a, acc, PASSWORD, &sk, Some(prev)).unwrap()
            }
            (_, Found::Same) => unreachable!(),
        };
        let stamp = chrono::Utc::now().timestamp_millis().to_string();
        let name = format!("Live {stamp}");
        let id = a
            .add(None, login(&name, "https://example.test", "me", "pw-1"))
            .unwrap();
        let r = a.sync(&api_a).unwrap();
        assert_eq!(a.unsynced_count(), 0, "{r:?}");

        // Device B signs in with the secret key and sees the item.
        let sk = std::fs::read_to_string(&kit_path).unwrap();
        let acc = api_b.account_get().unwrap().unwrap();
        let mut b = Session::join(temp_store("live-b"), &api_b, acc, PASSWORD, &sk, None).unwrap();
        assert_eq!(
            b.entry(&id).map(|e| e.data.name.clone()),
            Some(name.clone())
        );

        // Both change different fields of the same item. Both changes stay.
        let mut da = a.entry(&id).unwrap().data.clone();
        da.username = "me-from-a".into();
        a.update(&id, da).unwrap();
        let mut db = b.entry(&id).unwrap().data.clone();
        db.notes = "from b".into();
        b.update(&id, db).unwrap();
        a.sync(&api_a).unwrap();
        let rb = b.sync(&api_b).unwrap();
        a.sync(&api_a).unwrap();
        for s in [&a, &b] {
            let e = s.entry(&id).unwrap();
            assert_eq!(
                (e.data.username.as_str(), e.data.notes.as_str()),
                ("me-from-a", "from b"),
                "{rb:?}"
            );
            assert_eq!(s.unsynced_count(), 0);
        }
        assert_eq!(
            a.entry(&id).unwrap().row.version,
            b.entry(&id).unwrap().row.version
        );

        // Trash on B reaches A; history on the server has every version.
        b.set_trashed(&id, true).unwrap();
        b.sync(&api_b).unwrap();
        a.sync(&api_a).unwrap();
        assert!(a.entry(&id).unwrap().row.deleted_at.is_some());
        let h = api_a.history(&id).unwrap();
        assert!(h.len() >= 4, "{} versions", h.len());
        assert!(a.history(&id).iter().all(|(_, d)| d.is_ok()));

        // A password change goes up as a new keyset; B still opens with the old one until it signs in again.
        assert!(a.keyset_due().is_none());
        a.change_password(PASSWORD, PASSWORD).unwrap();
        let (k, r) = a.keyset_due().unwrap();
        api_a.account_update_keyset(&k, Some(&r)).unwrap();
        a.keyset_sent().unwrap();
        let _ = Code::parse;
        let _ = Kind::Login;
        println!("live ok: item {id}, {} versions on the server", h.len());
    }
}
