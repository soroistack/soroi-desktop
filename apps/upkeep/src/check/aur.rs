//! Asks the AUR web API for newer versions of the foreign packages.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::process::Command;

use serde_json::Value;

use super::{AurInfo, Pkg};
use crate::version::vercmp;

const RPC: &str = "https://aur.archlinux.org/rpc/v5/info";
/// The AUR allows about 200 names per request. Fewer keeps the request small.
const CHUNK: usize = 100;

pub struct Found {
    pub updates: Vec<Pkg>,
    /// Foreign packages the AUR does not have: local builds, or packages deleted from the AUR.
    pub missing: Vec<String>,
}

pub fn check(installed: &HashMap<&str, &str>) -> Result<Found, String> {
    let mut names: Vec<&str> = installed.keys().copied().collect();
    names.sort_unstable();
    let mut seen = HashMap::new();
    for chunk in names.chunks(CHUNK) {
        for v in query(chunk)? {
            if let Some(n) = v["Name"].as_str() {
                seen.insert(n.to_string(), v);
            }
        }
    }
    let mut updates = Vec::new();
    let mut missing = Vec::new();
    for name in names {
        let Some(v) = seen.get(name) else {
            // makepkg adds -debug packages next to the real one. The AUR never lists them.
            let debug_of = name.strip_suffix("-debug").is_some_and(|b| installed.contains_key(b));
            if !debug_of {
                missing.push(name.to_string());
            }
            continue;
        };
        let local = installed[name];
        let Some(remote) = v["Version"].as_str() else { continue };
        if vercmp(remote, local) != Ordering::Greater {
            continue;
        }
        let mut p = Pkg::new(name, "aur", Some(local), remote);
        p.desc = v["Description"].as_str().unwrap_or_default().to_string();
        p.aur = Some(info(v));
        updates.push(p);
    }
    Ok(Found { updates, missing })
}

pub fn info(v: &Value) -> AurInfo {
    AurInfo {
        base: v["PackageBase"].as_str().unwrap_or_default().to_string(),
        maintainer: v["Maintainer"].as_str().map(str::to_string),
        out_of_date: v["OutOfDate"].as_i64(),
        last_modified: v["LastModified"].as_i64().unwrap_or(0),
        votes: v["NumVotes"].as_u64().unwrap_or(0) as u32,
        popularity: v["Popularity"].as_f64().unwrap_or(0.0) as f32,
    }
}

pub fn query(names: &[&str]) -> Result<Vec<Value>, String> {
    let mut c = Command::new("curl");
    c.args(["-sS", "--fail", "--max-time", "30", RPC]);
    for n in names {
        c.arg("--data-urlencode").arg(format!("arg[]={n}"));
    }
    let out = c.output().map_err(|e| format!("cannot run curl: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().trim_start_matches("curl: ").to_string());
    }
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("bad AUR reply: {e}"))?;
    if let Some(e) = v["error"].as_str() {
        return Err(e.to_string());
    }
    Ok(v["results"].as_array().cloned().unwrap_or_default())
}
