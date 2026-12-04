//! Logs in the way ssh does: agent keys, key files, keyboard-interactive, then a password.

use std::sync::Arc;

use russh::MethodKind;
use russh::client::{Handle, KeyboardInteractiveAuthResponse};
use russh::keys::agent::client::AgentClient;
use russh::keys::{self, PrivateKeyWithHashAlg};

use super::Client;
use super::plan::Plan;
use super::tty::Ask;
use crate::format::tilde;

const TRIES: usize = 3;

pub async fn login(h: &mut Handle<Client>, plan: &Plan, ask: &dyn Ask) -> Result<(), String> {
    let user = plan.user.as_str();
    let err = |e: russh::Error| e.to_string();
    // "none" tells which methods the server takes.
    let methods = match h.authenticate_none(user).await.map_err(err)? {
        russh::client::AuthResult::Success => return Ok(()),
        russh::client::AuthResult::Failure { remaining_methods, .. } => remaining_methods,
    };
    let offers = |m: MethodKind| methods.is_empty() || methods.contains(&m);

    if offers(MethodKind::PublicKey) {
        if !plan.identities_only && agent(h, user).await {
            return Ok(());
        }
        for file in plan.key_files() {
            let Some(key) = load_key(&file, ask) else { continue };
            let hash = if key.algorithm().is_rsa() {
                h.best_supported_rsa_hash().await.ok().flatten().flatten()
            } else {
                None
            };
            let r =
                h.authenticate_publickey(user, PrivateKeyWithHashAlg::new(Arc::new(key), hash)).await.map_err(err)?;
            if r.success() {
                return Ok(());
            }
        }
    }

    if offers(MethodKind::KeyboardInteractive) {
        for _ in 0..TRIES {
            let mut r = h.authenticate_keyboard_interactive_start(user, None).await.map_err(err)?;
            loop {
                match r {
                    KeyboardInteractiveAuthResponse::Success => return Ok(()),
                    KeyboardInteractiveAuthResponse::Failure { .. } => break,
                    KeyboardInteractiveAuthResponse::InfoRequest { instructions, prompts, .. } => {
                        if !instructions.trim().is_empty() {
                            ask.say(instructions.trim());
                        }
                        let mut answers = Vec::new();
                        for p in prompts {
                            let a = if p.echo { ask.text(&p.prompt) } else { ask.secret(&p.prompt) };
                            let Some(a) = a else { return Err("Login cancelled".into()) };
                            answers.push(a);
                        }
                        r = h.authenticate_keyboard_interactive_respond(answers).await.map_err(err)?;
                    }
                }
            }
            ask.say("Permission denied, please try again.");
        }
    } else if offers(MethodKind::Password) {
        for _ in 0..TRIES {
            let Some(pw) = ask.secret(&format!("{user}@{}'s password: ", plan.hostname)) else { break };
            if h.authenticate_password(user, pw).await.map_err(err)?.success() {
                return Ok(());
            }
            ask.say("Permission denied, please try again.");
        }
    }
    Err(format!("Permission denied for {user}@{}", plan.hostname))
}

/// Tries each key the ssh agent holds.
async fn agent(h: &mut Handle<Client>, user: &str) -> bool {
    if std::env::var_os("SSH_AUTH_SOCK").is_none() {
        return false;
    }
    let Ok(mut agent) = AgentClient::connect_env().await else { return false };
    let ids = agent.request_identities().await.unwrap_or_default();
    for id in ids {
        let key = id.public_key().into_owned();
        let hash =
            if key.algorithm().is_rsa() { h.best_supported_rsa_hash().await.ok().flatten().flatten() } else { None };
        if let Ok(r) = h.authenticate_publickey_with(user, key, hash, &mut agent).await
            && r.success()
        {
            return true;
        }
    }
    false
}

/// Reads a private key and asks for its passphrase when it has one.
fn load_key(file: &std::path::Path, ask: &dyn Ask) -> Option<keys::PrivateKey> {
    match keys::load_secret_key(file, None) {
        Ok(k) => Some(k),
        Err(keys::Error::KeyIsEncrypted) => {
            for _ in 0..TRIES {
                let pass = ask.secret(&format!("Enter passphrase for key '{}': ", tilde(file)))?;
                if pass.is_empty() {
                    return None;
                }
                if let Ok(k) = keys::load_secret_key(file, Some(&pass)) {
                    return Some(k);
                }
                ask.say("Wrong passphrase.");
            }
            None
        }
        Err(e) => {
            ask.say(&format!("Skipping {}: {e}", tilde(file)));
            None
        }
    }
}
