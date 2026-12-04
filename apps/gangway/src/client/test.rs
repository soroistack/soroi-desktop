//! Connects the client to an in-process russh server: host keys, key login, password login.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use russh::keys::ssh_key::LineEnding;
use russh::keys::ssh_key::private::{Ed25519Keypair, KeypairData};
use russh::keys::{PrivateKey, PublicKey};
use russh::server::{self, Auth, Msg, Session, VerifiedPublicKey};
use russh::{Channel, ChannelId, ChannelMsg, MethodKind, MethodSet};

use super::plan::{Plan, Strict, Tty};
use super::tty::Ask;
use crate::config::Config;

fn key(seed: u8) -> PrivateKey {
    PrivateKey::new(KeypairData::Ed25519(Ed25519Keypair::from_seed(&[seed; 32])), "test").unwrap()
}

#[derive(Clone)]
struct Server {
    client: PublicKey,
    password: &'static str,
}

impl server::Handler for Server {
    type Error = russh::Error;

    async fn auth_publickey(&mut self, _: &str, key: VerifiedPublicKey<'_>) -> Result<Auth, Self::Error> {
        Ok(if key.public_key.key_data() == self.client.key_data() { Auth::Accept } else { Auth::reject() })
    }

    async fn auth_password(&mut self, _: &str, password: &str) -> Result<Auth, Self::Error> {
        Ok(if password == self.password { Auth::Accept } else { Auth::reject() })
    }

    async fn channel_open_session(
        &mut self,
        _: Channel<Msg>,
        reply: server::ChannelOpenHandle,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        reply.accept().await;
        Ok(())
    }

    async fn exec_request(&mut self, ch: ChannelId, data: &[u8], s: &mut Session) -> Result<(), Self::Error> {
        s.channel_success(ch)?;
        s.data(ch, format!("ran {}", String::from_utf8_lossy(data)).into_bytes())?;
        s.exit_status_request(ch, 7)?;
        s.eof(ch)?;
        s.close(ch)?;
        Ok(())
    }
}

/// Starts a server for one connection. Returns its port.
async fn serve(host: PrivateKey, methods: &[MethodKind], handler: Server) -> u16 {
    let config = Arc::new(server::Config {
        keys: vec![host],
        methods: MethodSet::from(methods),
        auth_rejection_time: std::time::Duration::ZERO,
        ..Default::default()
    });
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        let (sock, _) = l.accept().await.unwrap();
        if let Ok(s) = server::run_stream(config, sock, handler).await {
            let _ = s.await;
        }
    });
    port
}

#[derive(Default)]
struct Script {
    confirm: bool,
    secret: Option<String>,
    said: Mutex<Vec<String>>,
}

impl Ask for Script {
    fn confirm(&self, _: &str) -> bool {
        self.confirm
    }
    fn secret(&self, _: &str) -> Option<String> {
        self.secret.clone()
    }
    fn text(&self, _: &str) -> Option<String> {
        None
    }
    fn say(&self, line: &str) {
        self.said.lock().unwrap().push(line.to_string());
    }
}

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("gangway-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn plan(port: u16, dir: &std::path::Path, identity: PathBuf, strict: Strict) -> Plan {
    Plan {
        alias: "test".into(),
        hostname: "127.0.0.1".into(),
        port,
        user: "tester".into(),
        identities: vec![identity],
        identities_only: true,
        jumps: Vec::new(),
        proxy_command: None,
        keepalive: None,
        keepalive_max: 3,
        connect_timeout: 5,
        strict,
        known_hosts: dir.join("known_hosts"),
        remote_command: Some("hello".into()),
        tty: Tty::No,
        skipped: Vec::new(),
    }
}

async fn run(conn: &super::Connection) -> (String, u32) {
    let mut ch = conn.handle.channel_open_session().await.unwrap();
    ch.exec(true, "hello").await.unwrap();
    let (mut out, mut code) = (String::new(), 0);
    while let Some(m) = ch.wait().await {
        match m {
            ChannelMsg::Data { data } => out.push_str(&String::from_utf8_lossy(&data)),
            ChannelMsg::ExitStatus { exit_status } => code = exit_status,
            ChannelMsg::Close => break,
            _ => {}
        }
    }
    (out, code)
}

#[tokio::test]
async fn key_login_learns_the_host_key_and_refuses_a_changed_one() {
    let d = dir("key");
    let client = key(1);
    let file = d.join("id_ed25519");
    std::fs::write(&file, client.to_openssh(LineEnding::LF).unwrap().as_bytes()).unwrap();
    let handler = Server { client: client.public_key().clone(), password: "" };

    let port = serve(key(2), &[MethodKind::PublicKey], handler.clone()).await;
    let p = plan(port, &d, file.clone(), Strict::AcceptNew);
    let ask: Arc<dyn Ask> = Arc::new(Script::default());
    let conn = super::open(&Config::default(), &p, ask).await.unwrap();
    assert_eq!(run(&conn).await, ("ran hello".to_string(), 7));
    let known = std::fs::read_to_string(d.join("known_hosts")).unwrap();
    assert!(known.contains(&format!("[127.0.0.1]:{port}")), "{known}");

    // Same name and port, other host key: the known_hosts line no longer fits.
    let port2 = serve(key(3), &[MethodKind::PublicKey], handler).await;
    std::fs::write(d.join("known_hosts"), known.replace(&port.to_string(), &port2.to_string())).unwrap();
    let script = Arc::new(Script { confirm: true, ..Default::default() });
    let ask: Arc<dyn Ask> = script.clone();
    let err = super::open(&Config::default(), &plan(port2, &d, file, Strict::Ask), ask).await.err().unwrap();
    assert!(err.contains("not trusted"), "{err}");
    assert!(script.said.lock().unwrap()[0].contains("changed"));
    std::fs::remove_dir_all(d).unwrap();
}

#[tokio::test]
async fn password_login_after_asking_about_the_host() {
    let d = dir("pw");
    let port =
        serve(key(4), &[MethodKind::Password], Server { client: key(9).public_key().clone(), password: "pw" }).await;
    let p = plan(port, &d, d.join("missing"), Strict::Ask);

    let refuse: Arc<dyn Ask> = Arc::new(Script { confirm: false, ..Default::default() });
    assert!(super::open(&Config::default(), &p, refuse).await.is_err());

    let port =
        serve(key(4), &[MethodKind::Password], Server { client: key(9).public_key().clone(), password: "pw" }).await;
    let p = plan(port, &d, d.join("missing"), Strict::Ask);
    let ask: Arc<dyn Ask> = Arc::new(Script { confirm: true, secret: Some("pw".into()), ..Default::default() });
    let conn = super::open(&Config::default(), &p, ask).await.unwrap();
    assert_eq!(run(&conn).await.1, 7);
    std::fs::remove_dir_all(d).unwrap();
}
