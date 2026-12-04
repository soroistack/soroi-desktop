//! The built-in SSH client, for systems without OpenSSH: `gangway connect <host>`.
//! It reads the same ~/.ssh/config and ~/.ssh/known_hosts that ssh reads.

mod auth;
pub mod plan;
pub mod tty;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use russh::ChannelMsg;
use russh::client::{self, Handle};
use russh::keys::{self, HashAlg, PublicKey, PublicKeyOrCertificate};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite};

use crate::config::Config;
use plan::{Plan, Strict, Target, Tty};
use tty::Ask;

pub trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}

/// Checks the server's host key against known_hosts.
pub struct Client {
    host: String,
    port: u16,
    known_hosts: PathBuf,
    strict: Strict,
    ask: Arc<dyn Ask>,
}

impl client::Handler for Client {
    type Error = russh::Error;

    async fn check_server_key(&mut self, key: &PublicKeyOrCertificate) -> Result<bool, Self::Error> {
        let key = match key {
            PublicKeyOrCertificate::PublicKey { key, .. } => key.clone(),
            PublicKeyOrCertificate::Certificate(c) => PublicKey::new(c.public_key().clone(), ""),
        };
        Ok(trust(&self.host, self.port, &key, &self.known_hosts, self.strict, self.ask.as_ref()))
    }

    async fn auth_banner(&mut self, banner: &str, _: &mut client::Session) -> Result<(), Self::Error> {
        self.ask.say(banner.trim_end());
        Ok(())
    }
}

/// The known_hosts name: the host, or `[host]:port` off port 22.
fn shown(host: &str, port: u16) -> String {
    if port == 22 { host.to_string() } else { format!("[{host}]:{port}") }
}

pub fn trust(host: &str, port: u16, key: &PublicKey, file: &std::path::Path, strict: Strict, ask: &dyn Ask) -> bool {
    let print = key.fingerprint(HashAlg::Sha256);
    let kind = key.algorithm().to_string();
    match keys::check_known_hosts_path(host, port, key, file) {
        Ok(true) => true,
        Err(keys::Error::KeyChanged { line }) => {
            ask.say(&format!(
                "WARNING: the host key of {} changed. Someone may be listening in, or the server was reinstalled.\n\
                 The new {kind} key is {print}.\n\
                 If you trust the change, remove line {line} of {} and connect again.",
                shown(host, port),
                crate::format::tilde(file),
            ));
            false
        }
        _ => {
            let ok = match strict {
                Strict::Yes => {
                    ask.say(&format!(
                        "No {kind} host key is known for {}, and StrictHostKeyChecking is on.",
                        shown(host, port)
                    ));
                    false
                }
                Strict::No | Strict::AcceptNew => true,
                Strict::Ask => ask.confirm(&format!(
                    "The authenticity of host '{}' can't be established.\n{kind} key fingerprint is {print}.\n\
                     Are you sure you want to continue connecting?",
                    shown(host, port)
                )),
            };
            if ok {
                if let Some(dir) = file.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                match keys::known_hosts::learn_known_hosts_path(host, port, key, file) {
                    Ok(()) => ask.say(&format!("Added {} to the list of known hosts.", shown(host, port))),
                    Err(e) => ask.say(&format!("Cannot save the host key: {e}")),
                }
            }
            ok
        }
    }
}

fn config(plan: &Plan) -> Arc<client::Config> {
    Arc::new(client::Config {
        keepalive_interval: plan.keepalive.map(Duration::from_secs),
        keepalive_max: plan.keepalive_max,
        nodelay: true,
        ..Default::default()
    })
}

async fn handshake(stream: Box<dyn Io>, plan: &Plan, ask: &Arc<dyn Ask>) -> Result<Handle<Client>, String> {
    let handler = Client {
        host: plan.hostname.clone(),
        port: plan.port,
        known_hosts: plan.known_hosts.clone(),
        strict: plan.strict,
        ask: ask.clone(),
    };
    let wait = Duration::from_secs(plan.connect_timeout.max(1) + 20);
    let mut h = tokio::time::timeout(wait, client::connect_stream(config(plan), stream, handler))
        .await
        .map_err(|_| format!("{}: the server did not finish the handshake", plan.hostname))?
        .map_err(|e| match e {
            russh::Error::UnknownKey => format!("{}: host key not trusted", plan.hostname),
            e => format!("{}: {e}", plan.hostname),
        })?;
    auth::login(&mut h, plan, ask.as_ref()).await?;
    Ok(h)
}

async fn tcp(plan: &Plan) -> Result<Box<dyn Io>, String> {
    let wait = Duration::from_secs(plan.connect_timeout.max(1));
    let s = tokio::time::timeout(wait, tokio::net::TcpStream::connect((plan.hostname.as_str(), plan.port)))
        .await
        .map_err(|_| format!("{} port {}: no answer", plan.hostname, plan.port))?
        .map_err(|e| format!("{} port {}: {e}", plan.hostname, plan.port))?;
    let _ = s.set_nodelay(true);
    Ok(Box::new(s))
}

/// ProxyCommand: the command's stdin and stdout carry the connection.
fn proxy(cmd: &str) -> Result<Box<dyn Io>, String> {
    let mut child = tokio::process::Command::new("sh")
        .args(["-c", cmd])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("ProxyCommand: {e}"))?;
    let (Some(out), Some(inp)) = (child.stdout.take(), child.stdin.take()) else {
        return Err("ProxyCommand: no pipes".into());
    };
    tokio::spawn(async move { child.wait().await });
    Ok(Box::new(tokio::io::join(out, inp)))
}

/// A logged-in connection. The jump hosts it goes through stay open as long as it does.
pub struct Connection {
    pub handle: Handle<Client>,
    _jumps: Vec<Handle<Client>>,
}

pub async fn open(cfg: &Config, plan: &Plan, ask: Arc<dyn Ask>) -> Result<Connection, String> {
    let mut hops: Vec<Plan> = plan.jumps.iter().map(|j| Plan::new(cfg, j)).collect();
    hops.push(plan.clone());
    let first = &hops[0];
    let stream = match &first.proxy_command {
        Some(cmd) => proxy(cmd)?,
        None => tcp(first).await?,
    };
    let mut handle = handshake(stream, first, &ask).await?;
    let mut jumps = Vec::new();
    for next in &hops[1..] {
        let ch = handle
            .channel_open_direct_tcpip(next.hostname.clone(), next.port as u32, "127.0.0.1", 0)
            .await
            .map_err(|e| format!("{} through {}: {e}", next.hostname, jumps_name(&hops, next)))?;
        let stream: Box<dyn Io> = Box::new(ch.into_stream());
        jumps.push(handle);
        handle = handshake(stream, next, &ask).await?;
    }
    Ok(Connection { handle, _jumps: jumps })
}

fn jumps_name(hops: &[Plan], next: &Plan) -> String {
    let i = hops.iter().position(|h| h == next).unwrap_or(1);
    hops[i.saturating_sub(1)].hostname.clone()
}

/// Runs the remote shell or RemoteCommand with this terminal. Returns the remote exit code.
pub async fn session(conn: &Connection, plan: &Plan) -> Result<u32, String> {
    let err = |e: russh::Error| e.to_string();
    let ch = conn.handle.channel_open_session().await.map_err(err)?;
    let local_tty = tty::is_tty(0);
    let want_tty = match plan.tty {
        Tty::Yes => true,
        Tty::No => false,
        Tty::Auto => local_tty && plan.remote_command.is_none(),
    };
    if want_tty {
        let term = std::env::var("TERM").unwrap_or_else(|_| "xterm-256color".into());
        let (cols, rows) = tty::size();
        ch.request_pty(false, &term, cols, rows, 0, 0, &[]).await.map_err(err)?;
    }
    match &plan.remote_command {
        Some(c) => ch.exec(true, c.as_bytes()).await.map_err(err)?,
        None => ch.request_shell(true).await.map_err(err)?,
    }
    let raw = if want_tty && local_tty { tty::Raw::enter() } else { None };
    let (mut read, write) = ch.split();
    let mut stdin = tokio::io::stdin();
    let mut buf = vec![0u8; 8192];
    let mut stdin_open = true;
    let mut escape = tty::Escape::default();
    let mut winch = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::window_change()).ok();
    let mut code = 0;
    loop {
        tokio::select! {
            n = stdin.read(&mut buf), if stdin_open => match n {
                Ok(0) | Err(_) => {
                    stdin_open = false;
                    let _ = write.eof().await;
                }
                Ok(n) => {
                    let (bytes, quit) = if raw.is_some() { escape.feed(&buf[..n]) } else { (buf[..n].to_vec(), false) };
                    if !bytes.is_empty() {
                        write.data(&bytes[..]).await.map_err(err)?;
                    }
                    if quit {
                        drop(raw);
                        eprintln!("\r\nConnection to {} closed.", plan.hostname);
                        return Ok(255);
                    }
                }
            },
            m = read.wait() => match m {
                Some(ChannelMsg::Data { data }) => out(&mut std::io::stdout(), &data),
                Some(ChannelMsg::ExtendedData { data, .. }) => out(&mut std::io::stderr(), &data),
                Some(ChannelMsg::ExitStatus { exit_status }) => code = exit_status,
                Some(ChannelMsg::Close) | None => break,
                _ => {}
            },
            _ = async { if let Some(w) = winch.as_mut() { w.recv().await } else { std::future::pending().await } } => {
                let (cols, rows) = tty::size();
                let _ = write.window_change(cols, rows, 0, 0).await;
            }
        }
    }
    drop(raw);
    Ok(code)
}

fn out(w: &mut dyn std::io::Write, data: &[u8]) {
    let _ = w.write_all(data);
    let _ = w.flush();
}

const USAGE: &str = "usage: gangway connect [--hold] [-p port] [-l user] [user@]host

Connects with the built-in SSH client. It reads ~/.ssh/config and ~/.ssh/known_hosts.
--hold waits for Enter after an error, so a terminal window opened for it stays to show it.
Type ~. at the start of a line to drop the connection.";

/// `gangway connect ...`. Returns the exit code.
pub fn main(args: &[String]) -> i32 {
    let mut hold = false;
    let mut user = None;
    let mut port = None;
    let mut host = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--hold" => hold = true,
            "-h" | "--help" => {
                println!("{USAGE}");
                return 0;
            }
            "-p" => port = it.next().and_then(|p| p.parse().ok()),
            "-l" => user = it.next().cloned(),
            s if !s.starts_with('-') && host.is_none() => host = Some(s.to_string()),
            s => {
                eprintln!("gangway: unknown argument {s}\n\n{USAGE}");
                return 2;
            }
        }
    }
    let Some(host) = host else {
        eprintln!("{USAGE}");
        return 2;
    };
    let (user, host) = match host.rsplit_once('@') {
        Some((u, h)) => (user.or(Some(u.to_string())), h.to_string()),
        None => (user, host),
    };
    let cfg = Config::load();
    let plan = Plan::new(&cfg, &Target { host, user, port });
    for k in &plan.skipped {
        eprintln!("gangway: the built-in client skips {k}. Install OpenSSH for it.");
    }
    let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("gangway: {e}");
            return 1;
        }
    };
    let ask: Arc<dyn Ask> = Arc::new(tty::Terminal);
    let result = rt.block_on(async {
        let conn = open(&cfg, &plan, ask).await?;
        session(&conn, &plan).await
    });
    // The stdin reader may still wait for a key. Do not wait for it.
    rt.shutdown_background();
    match result {
        Ok(code) => code as i32,
        Err(e) => {
            eprintln!("gangway: {e}");
            if hold {
                let _ = tty::Terminal.text("\nPress Enter to close.");
            }
            255
        }
    }
}

#[cfg(test)]
mod test;
