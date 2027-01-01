//! Connecting this computer to Soroi: the browser sign-in, then one of three cases. The server has
//! no Secrets account for the person (this vault goes up), has this vault already, or has another
//! account (sign in to it; the items here move into it).

use std::sync::mpsc::{self, Receiver};

use eframe::egui;
use soroi_secrets_crypto::{Code, CodeKind};

use crate::api::ServerAccount;
use crate::app::{App, Done, Gate};
use crate::cloud::{self, Connection, Found};
use crate::signin;
use crate::vault::{NewAccount, Session};

type Looked = Result<(Connection, Found), String>;

#[derive(Default)]
pub enum Link {
    #[default]
    Idle,
    Browser {
        pending: signin::Pending,
        rx: Receiver<signin::Event>,
    },
    Looking(Receiver<Looked>),
    /// No Secrets account on Soroi yet. This vault, or a new one, goes up.
    Upload {
        conn: Connection,
        user_id: String,
        password: String,
    },
    /// The person has a Secrets account on Soroi already.
    Join {
        conn: Connection,
        account: Box<ServerAccount>,
        password: String,
        secret: String,
    },
}

pub fn server() -> String {
    std::env::var("SOROI_SECRETS_SERVER").unwrap_or_else(|_| crate::api::DEFAULT_SERVER.to_string())
}

impl App {
    pub fn connect(&mut self, ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        match signin::start(&server(), self.palette(ctx).theme(), ctx.clone(), tx) {
            Ok(pending) => self.link = Link::Browser { pending, rx },
            Err(e) => self.toast(false, e),
        }
    }

    pub fn poll_link(&mut self, ctx: &egui::Context) {
        if signin::sign_out_failed(&mut self.signing_out) {
            self.toast(false, signin::NOT_SIGNED_OUT);
        }
        match &self.link {
            Link::Browser { rx, .. } => match rx.try_recv() {
                Ok(signin::Event::Done(conn)) => self.look_up(ctx, conn),
                Ok(signin::Event::Failed(e)) => {
                    self.link = Link::Idle;
                    self.toast(false, e);
                }
                Err(_) => {}
            },
            Link::Looking(rx) => {
                if let Ok(r) = rx.try_recv() {
                    self.link = Link::Idle;
                    match r {
                        Ok((conn, found)) => self.found(conn, found),
                        Err(e) => self.toast(false, e),
                    }
                }
            }
            _ => {}
        }
    }

    /// Asks the server who this is and whether a Secrets account exists.
    pub fn look_up(&mut self, ctx: &egui::Context, mut conn: Connection) {
        let local = self.session.as_ref().map(|s| s.account.account_id.clone());
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let r = conn
                .register()
                .and_then(|_| cloud::look_up(&conn.api(), local.as_deref()));
            let _ = tx.send(r.map(|(_, found)| (conn, found)).map_err(|e| e.to_string()));
            ctx.request_repaint();
        });
        self.link = Link::Looking(rx);
    }

    fn found(&mut self, conn: Connection, found: Found) {
        let joined_other = self.session.as_ref().is_some_and(|s| !s.account.local);
        match found {
            Found::Same => {
                if let Some(s) = self.session.as_mut()
                    && s.account.local
                {
                    s.account.local = false;
                    let _ = s.store.save_account(&s.account);
                }
                self.linked(conn);
            }
            Found::NoAccount { user_id } => {
                self.link = Link::Upload {
                    conn,
                    user_id,
                    password: String::new(),
                }
            }
            Found::Other(_) if joined_other => self.toast(
                false,
                format!("{} has another Secrets account than this computer. Sign in to that Soroi user instead.", conn.email),
            ),
            Found::Other(account) => {
                self.link = Link::Join {
                    conn,
                    account: Box::new(account),
                    password: String::new(),
                    secret: String::new(),
                }
            }
        }
    }

    fn linked(&mut self, conn: Connection) {
        if let Err(e) = conn.save() {
            self.toast(false, e);
        }
        self.toast(true, format!("Connected as {}", conn.email));
        self.cloud.stop();
        self.cloud.conn = Some(conn);
        self.cloud.soon();
        self.link = Link::Idle;
    }

    /// Uploads the open vault. Gives it the Soroi user id first, which makes a new recovery code.
    pub fn upload(&mut self, ctx: &egui::Context) {
        let Link::Upload {
            conn,
            user_id,
            password,
        } = std::mem::take(&mut self.link)
        else {
            return;
        };
        let Some(mut s) = self.session.take() else {
            return;
        };
        self.link_retry = Some(Link::Upload {
            conn: conn.clone(),
            user_id: user_id.clone(),
            password: String::new(),
        });
        self.gate = Gate::Busy("Uploading your vault…".into());
        self.spawn(ctx, move || {
            let code = match s.move_to_user(&user_id, &password) {
                Ok(c) => c,
                Err(e) => {
                    return Done::Linked {
                        session: s,
                        conn: None,
                        kit: None,
                        error: Some(e),
                    };
                }
            };
            let kit = code.and_then(|c| kit_for(&s, c));
            match s.upload(&conn.api()) {
                Ok(()) => Done::Linked {
                    session: s,
                    conn: Some(conn),
                    kit,
                    error: None,
                },
                Err(e) => Done::Linked {
                    session: s,
                    conn: None,
                    kit,
                    error: Some(e),
                },
            }
        });
    }

    /// A new vault for a Soroi user without a Secrets account. It goes up right away.
    pub fn create_and_upload(&mut self, ctx: &egui::Context, password: String) {
        let Link::Upload { conn, user_id, .. } = std::mem::take(&mut self.link) else {
            return;
        };
        let store = self.store.clone();
        self.spawn(ctx, move || {
            let (mut s, kit) = match Session::create(store, &password, Some(&user_id)) {
                Ok(r) => r,
                Err(e) => return Done::Failed(e),
            };
            match s.upload(&conn.api()) {
                Ok(()) => Done::Linked {
                    session: s,
                    conn: Some(conn),
                    kit: Some(kit),
                    error: None,
                },
                Err(e) => Done::Linked {
                    session: s,
                    conn: None,
                    kit: Some(kit),
                    error: Some(e),
                },
            }
        });
    }

    /// Signs in to the Secrets account on Soroi. Items of a local-only vault here move into it.
    pub fn join(&mut self, ctx: &egui::Context) {
        let Link::Join {
            conn,
            account,
            password,
            secret,
        } = std::mem::take(&mut self.link)
        else {
            return;
        };
        let previous = match self
            .session
            .as_ref()
            .filter(|s| s.account.local)
            .map(Session::previous)
            .transpose()
        {
            Ok(p) => p,
            Err(e) => {
                return self.toast(
                    false,
                    format!("No backup of this vault, so nothing changed: {e}"),
                );
            }
        };
        let store = self.store.clone();
        let api = conn.api();
        let back = Link::Join {
            conn: conn.clone(),
            account: account.clone(),
            password: String::new(),
            secret: secret.clone(),
        };
        self.link_retry = Some(back);
        self.spawn(ctx, move || {
            match Session::join(store, &api, *account, &password, &secret, previous) {
                Ok(s) => Done::Linked {
                    session: s,
                    conn: Some(conn),
                    kit: None,
                    error: None,
                },
                Err(e) => Done::Failed(e),
            }
        });
    }

    pub fn finish_link(
        &mut self,
        session: Session,
        conn: Option<Connection>,
        kit: Option<NewAccount>,
        error: Option<String>,
    ) {
        let retry = self.link_retry.take();
        self.session = Some(session);
        self.gate = match kit {
            Some(kit) => Gate::Kit {
                kit: Some(kit),
                saved: None,
                confirmed: false,
            },
            None => self.locked_gate(),
        };
        if let Some(c) = conn {
            self.linked(c);
        }
        if let Some(e) = error {
            self.link = retry.unwrap_or_default();
            self.toast(false, format!("Not uploaded: {e}"));
        }
    }

    /// Ends the sign-in here and on the server.
    pub fn disconnect(&mut self, ctx: &egui::Context) {
        Connection::forget();
        self.cloud.stop();
        self.signing_out = self
            .cloud
            .conn
            .take()
            .map(|c| signin::sign_out(c, ctx.clone()));
        self.link = Link::Idle;
    }
}

fn kit_for(s: &Session, recovery_code: Code) -> Option<NewAccount> {
    let secret_key = Code::parse(CodeKind::SecretKey, &s.secret_key_text()).ok()?;
    Some(NewAccount {
        secret_key,
        recovery_code,
    })
}
