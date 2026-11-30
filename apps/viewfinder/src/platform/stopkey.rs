//! A key that stops the recording, bound in Hyprland only while one runs.

use std::process::Command;

use serde_json::Value;

use super::hypr;

const DESCRIPTION: &str = "Viewfinder: stop recording";
const SUPER: u64 = 64;
const SHIFT: u64 = 1;
/// The bind, its modifier mask, and how the user reads it.
const KEYS: [(&str, u64, &str); 2] = [
    ("SUPER + Escape", SUPER, "Super Esc"),
    ("SUPER + SHIFT + Escape", SUPER | SHIFT, "Super Shift Esc"),
];

pub struct StopKey {
    bind: &'static str,
    mask: u64,
    pub label: &'static str,
}

impl StopKey {
    /// Binds the first key that the user has not bound. None without one, or without a Lua config.
    pub fn bind(argv: &[String]) -> Option<StopKey> {
        if !hypr::running() {
            return None;
        }
        let binds = binds()?;
        let &(bind, mask, label) = KEYS.iter().find(|(_, m, _)| !taken(&binds, *m))?;
        let key = StopKey { bind, mask, label };
        // A crashed run can leave its bind behind.
        key.unbind_ours(&binds);
        let cmd = argv
            .iter()
            .map(|a| hypr::sh_quote(a))
            .collect::<Vec<_>>()
            .join(" ");
        if cmd.contains("]==]") {
            return None;
        }
        eval(&format!(
            "hl.bind([[{bind}]], hl.dsp.exec_cmd([==[{cmd}]==]), {{ description = [[{DESCRIPTION}]] }})"
        ))
        .then_some(key)
    }

    fn unbind_ours(&self, binds: &Value) {
        if list(binds, self.mask).any(ours) {
            eval(&format!("hl.unbind([[{}]])", self.bind));
        }
    }
}

impl Drop for StopKey {
    fn drop(&mut self) {
        // unbind removes every bind of the key, so it must not run when a config reload added the user's own.
        if let Some(b) = binds().filter(|b| !taken(b, self.mask)) {
            self.unbind_ours(&b);
        }
    }
}

fn binds() -> Option<Value> {
    let out = Command::new("hyprctl")
        .args(["binds", "-j"])
        .output()
        .ok()?;
    serde_json::from_slice(&out.stdout).ok()
}

fn list(binds: &Value, mask: u64) -> impl Iterator<Item = &Value> {
    binds.as_array().into_iter().flatten().filter(move |b| {
        b["modmask"].as_u64() == Some(mask)
            && b["key"]
                .as_str()
                .is_some_and(|k| k.eq_ignore_ascii_case("escape"))
    })
}

fn ours(bind: &Value) -> bool {
    bind["description"].as_str() == Some(DESCRIPTION)
}

fn taken(binds: &Value, mask: u64) -> bool {
    list(binds, mask).any(|b| !ours(b))
}

fn eval(code: &str) -> bool {
    Command::new("hyprctl")
        .args(["eval", code])
        .output()
        .is_ok_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == "ok")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn user_binds_are_taken_and_ours_are_not() {
        let b = json!([
            { "modmask": 64, "key": "Escape", "description": "" },
            { "modmask": 65, "key": "escape", "description": DESCRIPTION },
            { "modmask": 64, "key": "T", "description": "" },
        ]);
        assert!(taken(&b, SUPER));
        assert!(!taken(&b, SUPER | SHIFT));
        assert!(list(&b, SUPER | SHIFT).any(ours));
    }
}
