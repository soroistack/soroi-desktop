//! `soroi-secrets run [--vault <name>] [--env-file <path>] -- <command...>`: starts a command with
//! the `secret://` values from `.env` filled in, after approval in the app window. Its output goes
//! through the masker, so a printed secret shows as `***`.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::process::{Command, Stdio};

use serde_json::Value;
use zeroize::Zeroizing;

use crate::ipc::{self, Ask};
use crate::mask::Masker;
use crate::refs;

pub const USAGE: &str =
    "usage: soroi-secrets run [--vault <name>] [--env-file <path>]... -- <command> [args...]

Reads .env in this folder and every --env-file. Values like secret://<vault>/<item>/<field>
are filled from Secrets after you approve the command in the Secrets window. --vault names the
vault for references without one (secret:///<item>/<field>). Output that contains a secret, also
as base64, base64url, URL-encoded or hex, shows as ***.";

struct Options {
    vault: Option<String>,
    env_files: Vec<String>,
    command: Vec<String>,
}

fn parse(args: &[String]) -> Result<Options, String> {
    let mut o = Options {
        vault: None,
        env_files: vec![],
        command: vec![],
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--" => {
                o.command = it.cloned().collect();
                break;
            }
            "--vault" => o.vault = Some(it.next().ok_or("--vault needs a name")?.clone()),
            "--env-file" => o
                .env_files
                .push(it.next().ok_or("--env-file needs a path")?.clone()),
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if o.command.is_empty() {
        return Err("no command after --".into());
    }
    Ok(o)
}

/// `secret:///item/field` with `--vault` set becomes `secret://<vault>/item/field`.
fn with_vault(value: &str, vault: Option<&str>) -> String {
    match (value.strip_prefix("secret:///"), vault) {
        (Some(rest), Some(v)) => format!("secret://{v}/{rest}"),
        _ => value.to_string(),
    }
}

pub fn main(args: &[String]) -> i32 {
    match run(args) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("soroi-secrets run: {e}");
            if e.starts_with("unknown argument") || e.starts_with("no command") {
                eprintln!("\n{USAGE}");
            }
            2
        }
    }
}

fn run(args: &[String]) -> Result<i32, String> {
    let o = parse(args)?;
    let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
    let mut vars: BTreeMap<String, Zeroizing<String>> = BTreeMap::new();
    let mut files = vec![cwd.join(".env")];
    files.extend(o.env_files.iter().map(std::path::PathBuf::from));
    for (i, f) in files.iter().enumerate() {
        match std::fs::read_to_string(f) {
            Ok(text) => vars.extend(refs::parse_dotenv(&text)),
            Err(e) if i == 0 && e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{}: {e}", f.display())),
        }
    }
    // References in the environment count too, so `KEY=secret://… soroi-secrets run -- x` works.
    for (k, v) in std::env::vars() {
        if v.starts_with("secret://") {
            vars.insert(k, Zeroizing::new(v));
        }
    }
    for v in vars.values_mut() {
        *v = Zeroizing::new(with_vault(v, o.vault.as_deref()));
    }
    let mut wanted: Vec<String> = vars
        .values()
        .filter(|v| refs::parse(v).is_some())
        .map(|v| v.to_string())
        .collect();
    wanted.sort();
    wanted.dedup();

    let mut env: Vec<(String, Zeroizing<String>)> = vec![];
    let mut secrets: Vec<Zeroizing<String>> = vec![];
    if !wanted.is_empty() {
        let ask = Ask::Run {
            cwd: cwd.to_string_lossy().into_owned(),
            command: o.command.clone(),
            refs: wanted.clone(),
        };
        let answer = ipc::ask_starting(&ask)?;
        if answer.get("ok") != Some(&Value::Bool(true)) {
            return Err(answer
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("refused")
                .to_string());
        }
        let resolved = answer
            .get("values")
            .and_then(Value::as_object)
            .ok_or("the app sent no values")?;
        for (key, value) in &vars {
            let Some(found) = resolved.get(value.as_str()).and_then(Value::as_array) else {
                continue;
            };
            for pair in found {
                let v = Zeroizing::new(
                    pair.get("value")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                );
                let name = pair
                    .get("name")
                    .and_then(Value::as_str)
                    .map(String::from)
                    .unwrap_or_else(|| key.clone());
                secrets.push(v.clone());
                env.push((name, v));
            }
        }
    }
    let mut cmd = Command::new(&o.command[0]);
    cmd.args(&o.command[1..]);
    for (k, v) in &vars {
        if refs::parse(v).is_none() && std::env::var_os(k).is_none() {
            cmd.env(k, v.as_str());
        }
    }
    for (k, v) in &env {
        cmd.env(k, v.as_str());
    }
    if secrets.is_empty() {
        let status = cmd.status().map_err(|e| format!("{}: {e}", o.command[0]))?;
        return Ok(status.code().unwrap_or(1));
    }
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("{}: {e}", o.command[0]))?;
    let values: Vec<&str> = secrets.iter().map(|s| s.as_str()).collect();
    let (out, err) = (child.stdout.take(), child.stderr.take());
    std::thread::scope(|scope| {
        if let Some(out) = out {
            let m = Masker::new(&values);
            scope.spawn(move || pump(out, std::io::stdout(), m));
        }
        if let Some(err) = err {
            let m = Masker::new(&values);
            scope.spawn(move || pump(err, std::io::stderr(), m));
        }
    });
    let status = child.wait().map_err(|e| e.to_string())?;
    Ok(status.code().unwrap_or(1))
}

fn pump(mut from: impl Read, mut to: impl Write, mut m: Masker) {
    let mut buf = [0u8; 8192];
    loop {
        match from.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                let _ = to.write_all(&m.push(&buf[..n]));
                let _ = to.flush();
            }
        }
    }
    let _ = to.write_all(&m.finish());
    let _ = to.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_and_vault_default() {
        let o = parse(&[
            "--vault".into(),
            "Work".into(),
            "--".into(),
            "npm".into(),
            "start".into(),
        ])
        .unwrap();
        assert_eq!(o.command, vec!["npm", "start"]);
        assert_eq!(
            with_vault("secret:///db/password", o.vault.as_deref()),
            "secret://Work/db/password"
        );
        assert_eq!(with_vault("secret://P/db", Some("Work")), "secret://P/db");
        assert!(parse(&["npm".into()]).is_err());
    }
}
