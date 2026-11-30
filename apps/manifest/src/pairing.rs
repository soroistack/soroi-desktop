//! Adds Bluetooth devices. One `bluetoothctl` process holds discovery, answers BlueZ as the pairing agent,
//! and pairs, trusts and connects the device the user picks. `busctl` lists the devices nearby.

use std::io::{Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use eframe::egui;
use serde_json::Value;

use crate::hw::peripherals::run;

/// A device that is in range and not paired yet.
#[derive(Clone, Debug, PartialEq)]
pub struct Nearby {
    pub address: String,
    pub name: String,
    /// BlueZ icon name, like "audio-headset".
    pub icon: String,
    pub rssi: Option<i16>,
    /// False when BlueZ knows only the address. Most of these are phones and beacons nearby.
    pub named: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Prompt {
    /// Both sides show this number. The user checks that they match.
    Confirm(String),
    /// The user types this number on the device, then presses Enter there.
    Show(String),
    /// The device shows a PIN or passkey that the user types here.
    EnterPin,
    EnterPasskey,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Starting,
    NoAdapter,
    Off,
    Searching,
    Pairing { address: String, name: String },
    Connecting { address: String, name: String },
    Done { address: String, name: String, connected: bool },
    Failed { name: String, error: String },
}

#[derive(Clone, Debug)]
pub struct State {
    pub phase: Phase,
    pub prompt: Option<Prompt>,
    /// In the order they were first seen, so rows do not jump while the signal changes.
    pub nearby: Vec<Nearby>,
    /// A problem with the session itself, like a missing bluetoothctl.
    pub error: Option<String>,
}

impl State {
    /// The device that pairs or connects now.
    pub fn busy_address(&self) -> Option<&str> {
        match &self.phase {
            Phase::Pairing { address, .. } | Phase::Connecting { address, .. } => Some(address),
            _ => None,
        }
    }
}

struct Shared {
    state: Mutex<State>,
    stdin: Mutex<Option<ChildStdin>>,
    stop: AtomicBool,
    answered: AtomicBool,
    ctx: egui::Context,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn update(&self, f: impl FnOnce(&mut State)) {
        f(&mut self.lock());
        self.ctx.request_repaint();
    }

    fn send(&self, line: &str) {
        if let Some(w) = self.stdin.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            let _ = writeln!(w, "{line}");
            let _ = w.flush();
        }
    }
}

pub struct Session {
    shared: Arc<Shared>,
    child: Option<Child>,
    /// The adapter's Pairable value before the session turned it on. Drop puts it back.
    restore_pairable: Arc<Mutex<Option<bool>>>,
    demo: bool,
}

impl Session {
    pub fn start(ctx: egui::Context, demo: bool) -> Session {
        let state = State { phase: Phase::Starting, prompt: None, nearby: Vec::new(), error: None };
        let shared = Arc::new(Shared {
            state: Mutex::new(state),
            stdin: Mutex::new(None),
            stop: AtomicBool::new(false),
            answered: AtomicBool::new(false),
            ctx,
        });
        let restore_pairable = Arc::new(Mutex::new(None));
        let mut s = Session { shared: shared.clone(), child: None, restore_pairable: restore_pairable.clone(), demo };
        if demo {
            std::thread::spawn(move || demo_search(&shared));
            return s;
        }
        let child = Command::new("bluetoothctl")
            .env("LC_ALL", "C")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        let mut child = match child {
            Ok(c) => c,
            Err(_) => {
                shared.update(|st| st.error = Some("bluetoothctl is missing. It comes with BlueZ (bluez-utils on Arch).".into()));
                return s;
            }
        };
        *shared.stdin.lock().unwrap_or_else(|e| e.into_inner()) = child.stdin.take();
        if let Some(out) = child.stdout.take() {
            let sh = shared.clone();
            std::thread::spawn(move || read_output(out, &sh));
        }
        s.child = Some(child);
        std::thread::spawn(move || poll(&shared, &restore_pairable));
        s
    }

    pub fn state(&self) -> State {
        self.shared.lock().clone()
    }

    pub fn pair(&self, address: &str, name: &str) {
        if self.shared.lock().busy_address().is_some() {
            return;
        }
        self.shared.update(|st| {
            st.phase = Phase::Pairing { address: address.into(), name: name.into() };
            st.prompt = None;
        });
        if self.demo {
            let (sh, a, n) = (self.shared.clone(), address.to_string(), name.to_string());
            std::thread::spawn(move || demo_pair(&sh, &a, &n));
        } else {
            self.shared.send(&format!("pair {address}"));
        }
    }

    /// Answers the open prompt: "yes", "no", a PIN or a passkey.
    pub fn answer(&self, text: &str) {
        self.shared.update(|st| st.prompt = None);
        if text == "no" {
            self.cancel();
            return;
        }
        self.shared.answered.store(true, Ordering::SeqCst);
        if !self.demo {
            self.shared.send(text);
        }
    }

    /// Stops the pairing that runs now. The device stays in the list.
    pub fn cancel(&self) {
        let busy = self.shared.lock().busy_address().map(str::to_string);
        let Some(address) = busy else { return };
        if self.shared.lock().prompt.take().is_some() && !self.demo {
            // The agent waits for an answer. "no" rejects the request.
            self.shared.send("no");
        }
        if !self.demo {
            self.shared.send(&format!("cancel-pairing {address}"));
        }
        self.shared.update(|st| {
            st.phase = Phase::Searching;
            st.prompt = None;
        });
    }

    pub fn power_on(&self) {
        self.shared.send("power on");
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        if self.child.is_none() {
            return;
        }
        self.cancel();
        if *self.restore_pairable.lock().unwrap_or_else(|e| e.into_inner()) == Some(false) {
            self.shared.send("pairable off");
        }
        self.shared.send("scan off");
        self.shared.send("quit");
        let Some(child) = &mut self.child else { return };
        // BlueZ stops the discovery of a client that leaves. The wait lets "pairable off" go through first.
        let end = Instant::now() + Duration::from_millis(1500);
        while Instant::now() < end {
            if matches!(child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// Every second: reads the adapter and the devices nearby. Starts discovery when the adapter is on.
fn poll(sh: &Shared, restore_pairable: &Mutex<Option<bool>>) {
    let mut scanning = false;
    while !sh.stop.load(Ordering::SeqCst) {
        let args = ["--json=short", "call", "org.bluez", "/", "org.freedesktop.DBus.ObjectManager", "GetManagedObjects"];
        let text = run("busctl", &args, Duration::from_millis(1500)).unwrap_or_default();
        let adapter = parse_adapter(&text);
        let found = parse_nearby(&text);
        if let Some(a) = adapter.filter(|a| a.powered)
            && !scanning
        {
            let mut restore = restore_pairable.lock().unwrap_or_else(|e| e.into_inner());
            if restore.is_none() {
                *restore = Some(a.pairable);
            }
            // With Pairable off, BlueZ pairs Low Energy devices without saving the keys.
            if !a.pairable {
                sh.send("pairable on");
            }
            sh.send("scan on");
            scanning = true;
        }
        if !adapter.is_some_and(|a| a.powered) {
            scanning = false;
        }
        sh.update(|st| {
            merge(&mut st.nearby, found);
            let idle = matches!(st.phase, Phase::Starting | Phase::NoAdapter | Phase::Off | Phase::Searching);
            if idle {
                st.phase = match adapter {
                    None => Phase::NoAdapter,
                    Some(a) if !a.powered => Phase::Off,
                    Some(_) => Phase::Searching,
                };
            }
        });
        for _ in 0..10 {
            if sh.stop.load(Ordering::SeqCst) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// Keeps known devices in place, updates their values, adds new ones at the end and drops the gone ones.
fn merge(list: &mut Vec<Nearby>, found: Vec<Nearby>) {
    list.retain(|d| found.iter().any(|f| f.address == d.address));
    for f in found {
        match list.iter_mut().find(|d| d.address == f.address) {
            Some(d) => *d = f,
            None => list.push(f),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Adapter {
    pub powered: bool,
    pub pairable: bool,
}

pub fn parse_adapter(text: &str) -> Option<Adapter> {
    let v: Value = serde_json::from_str(text).ok()?;
    let objects = v["data"][0].as_object()?;
    let a = objects.values().map(|i| &i["org.bluez.Adapter1"]).find(|a| a.is_object())?;
    let b = |k: &str| a[k]["data"].as_bool().unwrap_or(false);
    Some(Adapter { powered: b("Powered"), pairable: b("Pairable") })
}

/// Unpaired devices that the current discovery sees. BlueZ sets RSSI only for those.
pub fn parse_nearby(text: &str) -> Vec<Nearby> {
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let Some(objects) = v["data"][0].as_object() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for ifaces in objects.values() {
        let d = &ifaces["org.bluez.Device1"];
        let flag = |k: &str| d[k]["data"].as_bool() == Some(true);
        if !d.is_object() || flag("Paired") || flag("Blocked") {
            continue;
        }
        let Some(rssi) = d["RSSI"]["data"].as_i64() else { continue };
        let s = |k: &str| d[k]["data"].as_str().unwrap_or_default().to_string();
        let name = s("Name");
        out.push(Nearby {
            address: s("Address"),
            named: !name.is_empty(),
            name: if name.is_empty() { s("Alias") } else { name },
            icon: s("Icon"),
            rssi: Some(rssi as i16),
        });
    }
    out.sort_by(|a, b| a.address.cmp(&b.address));
    out
}

fn read_output(mut out: impl Read, sh: &Shared) {
    let mut buf = [0u8; 4096];
    let mut pending = String::new();
    while let Ok(n) = out.read(&mut buf) {
        if n == 0 {
            break;
        }
        pending.push_str(&strip_ansi(&String::from_utf8_lossy(&buf[..n])));
        while let Some(i) = pending.find(['\n', '\r']) {
            let line: String = pending.drain(..=i).collect();
            handle(sh, &line);
        }
        // Agent questions wait for input without a line end.
        if is_question(&pending) {
            handle(sh, &pending);
            pending.clear();
        }
    }
    if !sh.stop.load(Ordering::SeqCst) {
        sh.update(|st| st.error = Some("bluetoothctl stopped. Close this window and open it again.".into()));
    }
}

fn is_question(raw: &str) -> bool {
    let line = clean(raw);
    line.ends_with(':') && (parse_prompt(&line).is_some() || line.contains("(yes/no)"))
}

/// Acts on one line of bluetoothctl output.
fn handle(sh: &Shared, raw: &str) {
    let line = clean(raw);
    if line.is_empty() {
        return;
    }
    let (busy, name) = {
        let st = sh.lock();
        let name = match &st.phase {
            Phase::Pairing { name, .. } | Phase::Connecting { name, .. } => name.clone(),
            _ => String::new(),
        };
        (st.busy_address().map(str::to_string), name)
    };
    let pairing = matches!(sh.lock().phase, Phase::Pairing { .. });
    let question = line.ends_with(':');
    if let Some(prompt) = parse_prompt(&line) {
        if busy.is_some() {
            sh.answered.store(false, Ordering::SeqCst);
            sh.update(|st| st.prompt = Some(prompt));
        } else if question {
            sh.send("no");
        }
        return;
    }
    // The user started this pairing, so the agent allows it and the services it asks for.
    if line.contains("(yes/no)") {
        sh.send(if busy.is_some() { "yes" } else { "no" });
        return;
    }
    if line.contains("Request canceled") {
        sh.update(|st| st.prompt = None);
    }
    let Some(address) = busy else { return };
    if pairing && (line.contains("Pairing successful") || line.contains("AlreadyExists")) {
        sh.send(&format!("trust {address}"));
        sh.send(&format!("connect {address}"));
        sh.update(|st| {
            st.phase = Phase::Connecting { address: address.clone(), name: name.clone() };
            st.prompt = None;
        });
    } else if pairing && (line.starts_with("Failed to pair") || line.ends_with("not available")) {
        let error = pair_error(&line);
        sh.update(|st| {
            st.phase = Phase::Failed { name, error };
            st.prompt = None;
        });
    } else if !pairing && (line.contains("Connection successful") || line.starts_with("Failed to connect")) {
        let connected = line.contains("successful");
        sh.update(|st| st.phase = Phase::Done { address, name, connected });
    }
}

/// Drops the "[agent]" and "[bluetoothctl]>" style prefixes. The prompt shows the connected device's name.
fn clean(raw: &str) -> String {
    let mut s = raw.trim();
    loop {
        let t = s.trim_start();
        let Some(rest) = t.strip_prefix('[') else { break };
        let Some(end) = rest.find(']') else { break };
        let after = &rest[end + 1..];
        let after = after.strip_prefix('>').unwrap_or(after);
        if after.len() == t.len() {
            break;
        }
        s = after;
    }
    s.trim().to_string()
}

fn parse_prompt(line: &str) -> Option<Prompt> {
    let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
    if let Some(rest) = line.strip_prefix("Confirm passkey ") {
        return rest.contains("(yes/no)").then(|| Prompt::Confirm(digits(rest.split('(').next().unwrap_or_default())));
    }
    if line.starts_with("Enter PIN code") {
        return Some(Prompt::EnterPin);
    }
    if line.starts_with("Enter passkey") {
        return Some(Prompt::EnterPasskey);
    }
    if let Some(rest) = line.strip_prefix("Passkey: ").or_else(|| line.strip_prefix("PIN code: ")) {
        let code = rest.split_whitespace().next().unwrap_or_default().to_string();
        return (!code.is_empty()).then_some(Prompt::Show(code));
    }
    None
}

/// Turns a BlueZ error name into words.
fn pair_error(line: &str) -> String {
    let e = line.rsplit(['.', ' ']).next().unwrap_or_default();
    match e {
        "AuthenticationFailed" | "AuthenticationRejected" | "AuthenticationCanceled" => {
            "The device turned the pairing down. Check the code and try again.".into()
        }
        "ConnectionAttemptFailed" | "AuthenticationTimeout" | "Timeout" | "available" => {
            "The device did not answer. Put it in pairing mode, hold it close and try again.".into()
        }
        "InProgress" => "Another pairing runs. Wait a moment and try again.".into(),
        _ => line.strip_prefix("Failed to pair: ").unwrap_or(line).to_string(),
    }
}

fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\x1b' {
            out.push(c);
            continue;
        }
        if it.peek() == Some(&'[') {
            it.next();
            for c in it.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        }
    }
    out
}

fn demo_search(sh: &Shared) {
    let all = [
        ("F4:7D:EF:21:9C:04", "Keychron K3", "input-keyboard", -52),
        ("88:C9:E8:3A:11:7B", "WH-1000XM5", "audio-headset", -61),
        ("D0:03:4B:58:2E:90", "MX Master 3S", "input-mouse", -70),
        ("5C:E9:1E:77:A0:12", "JBL Flip 6", "audio-card", -83),
        ("6E:41:0A:93:5B:2C", "6E-41-0A-93-5B-2C", "", -88),
        ("71:B2:CC:04:9E:61", "71-B2-CC-04-9E-61", "", -91),
    ];
    for (i, (address, name, icon, rssi)) in all.iter().enumerate() {
        if sh.stop.load(Ordering::SeqCst) {
            return;
        }
        sh.update(|st| {
            if st.phase == Phase::Starting {
                st.phase = Phase::Searching;
            }
            st.nearby.push(Nearby {
                address: address.to_string(),
                name: name.to_string(),
                icon: icon.to_string(),
                rssi: Some(*rssi),
                named: !icon.is_empty(),
            });
        });
        std::thread::sleep(Duration::from_millis(if i < 3 { 60 } else { 400 }));
    }
}

fn demo_pair(sh: &Shared, address: &str, name: &str) {
    let still = || matches!(&sh.lock().phase, Phase::Pairing { address: a, .. } if a == address);
    std::thread::sleep(Duration::from_millis(800));
    if !still() {
        return;
    }
    sh.answered.store(false, Ordering::SeqCst);
    sh.update(|st| st.prompt = Some(Prompt::Confirm("204581".into())));
    while !sh.answered.load(Ordering::SeqCst) {
        if !still() || sh.stop.load(Ordering::SeqCst) {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let (a, n) = (address.to_string(), name.to_string());
    sh.update(|st| st.phase = Phase::Connecting { address: a.clone(), name: n.clone() });
    std::thread::sleep(Duration::from_millis(900));
    sh.update(|st| st.phase = Phase::Done { address: a, name: n, connected: true });
}

#[cfg(test)]
mod tests {
    use super::*;

    const OBJECTS: &str = r#"{"type":"a{oa{sa{sv}}}","data":[{
        "/org/bluez/hci0":{"org.bluez.Adapter1":{"Powered":{"type":"b","data":true},"Pairable":{"type":"b","data":false}}},
        "/org/bluez/hci0/dev_38":{"org.bluez.Device1":{"Address":{"type":"s","data":"38:8F"},"Name":{"type":"s","data":"Buds"},"Alias":{"type":"s","data":"Buds"},"Paired":{"type":"b","data":true},"RSSI":{"type":"n","data":-50}}},
        "/org/bluez/hci0/dev_F4":{"org.bluez.Device1":{"Address":{"type":"s","data":"F4:7D"},"Name":{"type":"s","data":"Keychron K3"},"Alias":{"type":"s","data":"Keychron K3"},"Icon":{"type":"s","data":"input-keyboard"},"Paired":{"type":"b","data":false},"RSSI":{"type":"n","data":-58}}},
        "/org/bluez/hci0/dev_6E":{"org.bluez.Device1":{"Address":{"type":"s","data":"6E:41"},"Alias":{"type":"s","data":"6E-41"},"Paired":{"type":"b","data":false},"RSSI":{"type":"n","data":-90}}},
        "/org/bluez/hci0/dev_AA":{"org.bluez.Device1":{"Address":{"type":"s","data":"AA:01"},"Name":{"type":"s","data":"Old TV"},"Paired":{"type":"b","data":false}}}
    }]}"#;

    #[test]
    fn reads_the_adapter() {
        assert_eq!(parse_adapter(OBJECTS), Some(Adapter { powered: true, pairable: false }));
        assert_eq!(parse_adapter(r#"{"data":[{}]}"#), None);
    }

    #[test]
    fn lists_unpaired_devices_in_range() {
        let n = parse_nearby(OBJECTS);
        let names: Vec<(&str, bool)> = n.iter().map(|d| (d.name.as_str(), d.named)).collect();
        assert_eq!(names, vec![("6E-41", false), ("Keychron K3", true)]);
        assert_eq!(n[1].rssi, Some(-58));
    }

    #[test]
    fn merge_keeps_the_order() {
        let d = |a: &str, r| Nearby { address: a.into(), name: a.into(), icon: String::new(), rssi: Some(r), named: true };
        let mut list = vec![d("B", -50), d("A", -60)];
        merge(&mut list, vec![d("A", -40), d("C", -70)]);
        let got: Vec<(&str, Option<i16>)> = list.iter().map(|x| (x.address.as_str(), x.rssi)).collect();
        assert_eq!(got, vec![("A", Some(-40)), ("C", Some(-70))]);
    }

    #[test]
    fn reads_agent_questions() {
        let line = clean(&strip_ansi("\x1b[0;94m[agent]\x1b[0m Confirm passkey 042113 (yes/no): "));
        assert_eq!(parse_prompt(&line), Some(Prompt::Confirm("042113".into())));
        assert_eq!(parse_prompt(&clean("[agent] Enter PIN code: ")), Some(Prompt::EnterPin));
        assert_eq!(parse_prompt(&clean("[agent] Enter passkey (number in 0-999999): ")), Some(Prompt::EnterPasskey));
        assert_eq!(parse_prompt(&clean("[agent] Passkey: 482916")), Some(Prompt::Show("482916".into())));
        assert_eq!(parse_prompt(&clean("[Keychron K3]> [agent] PIN code: 0000")), Some(Prompt::Show("0000".into())));
        assert_eq!(parse_prompt(&clean("[bluetoothctl]> Pairing successful")), None);
    }

    #[test]
    fn cleans_prompt_prefixes() {
        assert_eq!(clean("[bluetoothctl]> Pairing successful\r"), "Pairing successful");
        assert_eq!(clean("[WH-1000XM5]> Connection successful"), "Connection successful");
        assert_eq!(clean("[CHG] Device F4:7D RSSI: -60"), "Device F4:7D RSSI: -60");
    }

    #[test]
    fn explains_pair_errors() {
        assert!(pair_error("Failed to pair: org.bluez.Error.AuthenticationFailed").starts_with("The device turned"));
        assert!(pair_error("Failed to pair: org.bluez.Error.ConnectionAttemptFailed").starts_with("The device did not answer"));
        assert!(pair_error("Device F4:7D not available").starts_with("The device did not answer"));
        assert_eq!(pair_error("Failed to pair: org.bluez.Error.Odd"), "org.bluez.Error.Odd");
    }
}
