//! macOS: one `system_profiler -json` run lists the hardware. The processor comes from sysctl.
//! The parsers build everywhere, so their tests also run on Linux.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use serde_json::Value;

use super::build::bt_kind;
use super::model::*;
use crate::format;

/// The data types Manifest reads. Newer macOS lists USB as SPUSBHostDataType, older as SPUSBDataType.
pub const TYPES: [&str; 9] = [
    "SPDisplaysDataType",
    "SPStorageDataType",
    "SPNetworkDataType",
    "SPBluetoothDataType",
    "SPAudioDataType",
    "SPCameraDataType",
    "SPUSBDataType",
    "SPUSBHostDataType",
    "SPPowerDataType",
];

fn s(v: &Value, k: &str) -> String {
    match &v[k] {
        Value::String(x) => x.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn arr<'a>(v: &'a Value, k: &str) -> impl Iterator<Item = &'a Value> {
    v[k].as_array().into_iter().flatten()
}

/// system_profiler writes enum values as keys, like `spdisplays_yes` or `attrib_on`.
fn yes(x: &str) -> bool {
    matches!(x, "yes" | "Yes" | "TRUE" | "spdisplays_yes" | "spaudio_yes" | "attrib_on" | "attrib_Yes")
}

/// `sppci_vendor_Apple` becomes `Apple`, `spdisplays_internal` becomes `internal`.
fn tail(x: &str) -> String {
    x.rsplit_once('_').map_or(x, |(_, t)| t).to_string()
}

fn dev(key: String, category: Category, kind: Kind, title: String) -> Device {
    Device {
        key,
        category,
        kind,
        title,
        vendor: String::new(),
        bus: String::new(),
        driver: None,
        status: Status::Ok,
        summary: String::new(),
        value: String::new(),
        ids: String::new(),
        parent: None,
        sections: Vec::new(),
        radio: None,
        primary: None,
        search: String::new(),
    }
}

/// Rows for the values that are set.
fn rows(pairs: &[(&str, String)]) -> Vec<Row> {
    pairs.iter().filter(|(_, v)| !v.is_empty()).map(|(l, v)| Row::text(*l, v.clone())).collect()
}

/// Turns the whole `system_profiler -json` output into devices. The processor is not in it.
pub fn devices(json: &Value, wifi_on: Option<bool>) -> Vec<Device> {
    let mut out = Vec::new();
    for g in arr(json, "SPDisplaysDataType") {
        graphics(g, &mut out);
    }
    for v in arr(json, "SPStorageDataType") {
        out.push(volume(v));
    }
    for n in arr(json, "SPNetworkDataType") {
        out.extend(network(n, wifi_on));
    }
    for b in arr(json, "SPBluetoothDataType") {
        bluetooth(b, &mut out);
    }
    for a in arr(json, "SPAudioDataType") {
        for i in arr(a, "_items") {
            out.push(audio(i));
        }
    }
    for c in arr(json, "SPCameraDataType") {
        let mut d = dev(format!("mac:camera:{}", s(c, "_name")), Category::Camera, Kind::Camera, s(c, "_name"));
        d.sections.push(Section::new("Camera", rows(&[("Model ID", s(c, "spcamera_model-id")), ("Unique ID", s(c, "spcamera_unique-id"))])));
        out.push(d);
    }
    for k in ["SPUSBHostDataType", "SPUSBDataType"] {
        for bus in arr(json, k) {
            usb(bus, None, &mut out);
        }
    }
    power(json["SPPowerDataType"].as_array().map(Vec::as_slice).unwrap_or_default(), &mut out);
    // SPUSBDataType and SPUSBHostDataType can both answer on some versions.
    let mut seen = std::collections::HashSet::new();
    out.retain(|d| seen.insert(d.key.clone()));
    out
}

fn graphics(g: &Value, out: &mut Vec<Device>) {
    let name = s(g, "sppci_model");
    let name = if name.is_empty() { s(g, "_name") } else { name };
    let key = format!("mac:gpu:{name}");
    let mut d = dev(key.clone(), Category::Display, Kind::Gpu, name);
    d.vendor = tail(&s(g, "spdisplays_vendor"));
    d.bus = match tail(&s(g, "sppci_bus")).as_str() {
        "builtin" => "Built-in".into(),
        "pcie" => "PCIe".into(),
        b => b.to_string(),
    };
    let cores = s(g, "sppci_cores");
    if !cores.is_empty() {
        d.summary = format!("{cores} cores");
    }
    let mut r = rows(&[("Cores", cores), ("Memory", s(g, "spdisplays_vram")), ("Metal", tail(&s(g, "spdisplays_mtlgpufamilysupport")))]);
    if !s(g, "spdisplays_device-id").is_empty() {
        d.ids = format!("{}:{}", s(g, "spdisplays_vendor-id"), s(g, "spdisplays_device-id"));
        r.push(Row::copy("IDs", d.ids.clone()));
    }
    d.sections.push(Section::new("Graphics", r));
    out.push(d);
    for m in arr(g, "spdisplays_ndrvs") {
        let title = s(m, "_name");
        let mut d = dev(format!("mac:monitor:{title}:{}", s(m, "_spdisplays_display-serial-number")), Category::Monitor, Kind::Monitor, title);
        let res = s(m, "_spdisplays_resolution");
        let res = if res.is_empty() { s(m, "spdisplays_resolution") } else { res };
        let internal = tail(&s(m, "spdisplays_connection_type")) == "internal";
        d.bus = if internal { "Built-in".into() } else { "External".into() };
        d.value = res.split(" @ ").next().unwrap_or_default().replace(' ', "");
        d.summary = if yes(&s(m, "spdisplays_main")) { "main display".into() } else { String::new() };
        d.parent = Some(key.clone());
        d.sections.push(Section::new(
            "Monitor",
            rows(&[
                ("Resolution", res),
                ("Pixels", s(m, "_spdisplays_pixels")),
                ("Type", tail(&s(m, "spdisplays_display_type"))),
                ("Connection", tail(&s(m, "spdisplays_connection_type"))),
            ]),
        ));
        out.push(d);
    }
}

fn volume(v: &Value) -> Device {
    let phys = &v["physical_drive"];
    let internal = yes(&s(phys, "is_internal_disk"));
    let bsd = s(v, "bsd_name");
    let mut d = dev(format!("mac:volume:{bsd}"), Category::Storage, if internal { Kind::Disk } else { Kind::UsbDrive }, s(v, "_name"));
    d.vendor = s(phys, "device_name");
    d.bus = s(phys, "protocol");
    d.summary = s(v, "file_system");
    let size = v["size_in_bytes"].as_u64().unwrap_or(0);
    let free = v["free_space_in_bytes"].as_u64().unwrap_or(0);
    d.value = format::disk(size);
    let mount = s(v, "mount_point");
    let mut r = rows(&[("Drive", s(phys, "device_name")), ("Medium", s(phys, "medium_type").to_uppercase()), ("File system", s(v, "file_system"))]);
    if size > 0 {
        let used = size.saturating_sub(free);
        let frac = used as f32 / size as f32;
        let tone = if frac > 0.9 { Tone::Warn } else { Tone::Accent };
        r.push(Row::meter("Used", format!("{} of {}", format::disk(used), format::disk(size)), frac, tone));
    }
    if !mount.is_empty() {
        r.push(Row::copy("Mounted at", mount.clone()).with_act("Open", Action::Open(mount)));
    }
    r.push(Row::copy("Device", format!("/dev/{bsd}")));
    d.sections.push(Section::new("Volume", r));
    if !internal {
        d.primary = Some(("Eject".into(), Action::Eject { disk: bsd, title: d.title.clone() }));
    }
    d
}

fn network(n: &Value, wifi_on: Option<bool>) -> Option<Device> {
    let iface = s(n, "interface");
    let kind = match s(n, "type").as_str() {
        "AirPort" => Kind::Wifi,
        "Ethernet" => Kind::Ethernet,
        _ => return None,
    };
    let mut d = dev(format!("mac:net:{iface}"), Category::Network, kind, s(n, "_name"));
    d.bus = iface.clone();
    d.driver = Some(s(n, "hardware")).filter(|h| !h.is_empty());
    let ip = n["ip_address"].as_array().and_then(|a| a.first()).and_then(Value::as_str).unwrap_or_default().to_string();
    d.value = ip.clone();
    d.sections.push(Section::new("Network", rows(&[("Interface", iface), ("Address", ip), ("MAC address", s(&n["Ethernet"], "MAC Address"))])));
    if kind == Kind::Wifi && let Some(on) = wifi_on {
        if !on {
            d.status = Status::Off("Wi-Fi is off".into());
        }
        d.primary = Some((if on { "Turn off" } else { "Turn on" }.into(), Action::Radio { idx: 0, on: !on, name: "Wi-Fi".into() }));
    }
    Some(d)
}

fn bluetooth(b: &Value, out: &mut Vec<Device>) {
    let c = &b["controller_properties"];
    let on = s(c, "controller_state") == "attrib_on";
    let key = "mac:bt".to_string();
    let mut d = dev(key.clone(), Category::Bluetooth, Kind::Bluetooth, "Bluetooth".into());
    d.vendor = s(c, "controller_vendor").trim_start_matches("attrib_").to_string();
    d.summary = s(c, "controller_chipset");
    if !on {
        d.status = Status::Off("Bluetooth is off".into());
    }
    d.sections.push(Section::new("Controller", rows(&[("Address", s(c, "controller_address")), ("Firmware", s(c, "controller_firmwareVersion"))])));
    d.primary = Some((if on { "Turn off" } else { "Turn on" }.into(), Action::Radio { idx: 1, on: !on, name: "Bluetooth".into() }));
    out.push(d);
    for (list, connected) in [("device_connected", true), ("device_not_connected", false)] {
        for entry in arr(b, list) {
            let Some(obj) = entry.as_object() else { continue };
            for (name, p) in obj {
                let minor = s(p, "device_minorType");
                let icon = match minor.as_str() {
                    "Headphones" | "Headset" => "audio-headphones",
                    "Speaker" => "audio-speakers",
                    "Keyboard" => "input-keyboard",
                    "Mouse" | "Trackpad" => "input-mouse",
                    "Gamepad" => "input-gaming",
                    "Phone" | "Smartphone" => "phone",
                    _ => "",
                };
                let (category, kind, what) = bt_kind(icon);
                let address = s(p, "device_address");
                let mut d = dev(format!("mac:bt:{address}"), category, kind, name.clone());
                d.bus = "Bluetooth".into();
                d.summary = what.to_string();
                d.parent = Some(key.clone());
                d.vendor = s(p, "device_vendorID");
                let battery: Vec<String> = ["Left", "Right", "Case", "Main"]
                    .iter()
                    .filter_map(|k| Some(s(p, &format!("device_batteryLevel{k}"))).filter(|v| !v.is_empty()).map(|v| format!("{k} {v}")))
                    .collect();
                d.value = battery.first().map(|b| b.split(' ').next_back().unwrap_or_default().to_string()).unwrap_or_default();
                if !connected {
                    d.status = Status::Off("Not connected".into());
                }
                d.sections.push(Section::new(
                    "Bluetooth",
                    rows(&[("Address", address.clone()), ("Firmware", s(p, "device_firmwareVersion")), ("Battery", battery.join(", "))]),
                ));
                d.primary = Some((if connected { "Disconnect" } else { "Connect" }.into(), Action::Bluetooth { address, connect: !connected, name: name.clone() }));
                out.push(d);
            }
        }
    }
}

fn audio(i: &Value) -> Device {
    let name = s(i, "_name");
    let input = i["coreaudio_device_input"].as_u64().unwrap_or(0);
    let output = i["coreaudio_device_output"].as_u64().unwrap_or(0);
    let kind = if name.contains("Headphone") { Kind::Headphones } else { Kind::Audio };
    let mut d = dev(format!("mac:audio:{name}"), Category::Audio, kind, name);
    d.vendor = s(i, "coreaudio_device_manufacturer");
    d.bus = match tail(&s(i, "coreaudio_device_transport")).as_str() {
        "builtin" => "Built-in".into(),
        "usb" => "USB".into(),
        "bluetooth" => "Bluetooth".into(),
        "hdmi" | "displayport" => "Display".into(),
        t => t.to_string(),
    };
    let mut parts = Vec::new();
    if output > 0 {
        parts.push("output");
    }
    if input > 0 {
        parts.push("input");
    }
    d.summary = parts.join(", ");
    let defaults: Vec<&str> = [("coreaudio_default_audio_output_device", "output"), ("coreaudio_default_audio_input_device", "input")]
        .iter()
        .filter(|(k, _)| yes(&s(i, k)))
        .map(|(_, w)| *w)
        .collect();
    let rate = i["coreaudio_device_srate"].as_f64().map(|r| format!("{:.1} kHz", r / 1000.0)).unwrap_or_default();
    d.sections.push(Section::new(
        "Audio",
        rows(&[
            ("Channels out", if output > 0 { output.to_string() } else { String::new() }),
            ("Channels in", if input > 0 { input.to_string() } else { String::new() }),
            ("Sample rate", rate),
            ("Default for", defaults.join(", ")),
        ]),
    ));
    d
}

/// `0x046d  (Logitech Inc.)` gives `046d`.
fn hex_id(x: &str) -> String {
    x.split_whitespace().next().unwrap_or_default().trim_start_matches("0x").to_lowercase()
}

fn usb(node: &Value, parent: Option<String>, out: &mut Vec<Device>) {
    for i in arr(node, "_items") {
        let name = s(i, "_name");
        let vid = hex_id(&if s(i, "vendor_id").is_empty() { s(i, "USBDeviceKeyVendorID") } else { s(i, "vendor_id") });
        let pid = hex_id(&if s(i, "product_id").is_empty() { s(i, "USBDeviceKeyProductID") } else { s(i, "product_id") });
        let location = if s(i, "location_id").is_empty() { s(i, "USBKeyLocationID") } else { s(i, "location_id") };
        let key = format!("mac:usb:{location}:{name}");
        let lower = name.to_lowercase();
        let (category, kind) = if lower.contains("hub") {
            (Category::Usb, Kind::Hub)
        } else if lower.contains("keyboard") {
            (Category::Input, Kind::Keyboard)
        } else if lower.contains("mouse") || lower.contains("receiver") {
            (Category::Input, Kind::Mouse)
        } else if lower.contains("camera") || lower.contains("webcam") {
            (Category::Camera, Kind::Camera)
        } else if lower.contains("audio") || lower.contains("headset") {
            (Category::Audio, Kind::Audio)
        } else {
            (Category::Usb, Kind::Usb)
        };
        let mut d = dev(key.clone(), category, kind, name);
        d.vendor = if s(i, "manufacturer").is_empty() { s(i, "USBDeviceKeyVendorName") } else { s(i, "manufacturer") };
        d.bus = "USB".into();
        if !vid.is_empty() {
            d.ids = format!("{vid}:{pid}");
        }
        d.parent = parent.clone();
        let speed = if s(i, "device_speed").is_empty() { s(i, "USBDeviceKeyLinkSpeed") } else { tail(&s(i, "device_speed")) };
        d.sections.push(Section::new(
            "USB",
            rows(&[("IDs", d.ids.clone()), ("Speed", speed), ("Serial", s(i, "serial_num")), ("Power", s(i, "bus_power"))]),
        ));
        out.push(d);
        usb(i, Some(key), out);
    }
}

fn power(items: &[Value], out: &mut Vec<Device>) {
    for p in items {
        match s(p, "_name").as_str() {
            "spbattery_information" => {
                let charge = &p["sppower_battery_charge_info"];
                let health = &p["sppower_battery_health_info"];
                let model = &p["sppower_battery_model_info"];
                let pct = charge["sppower_battery_state_of_charge"].as_u64().unwrap_or(0);
                let mut d = dev("mac:battery".into(), Category::Power, Kind::Battery, "Battery".into());
                d.value = format!("{pct}%");
                d.summary = if yes(&s(charge, "sppower_battery_is_charging")) { "charging".into() } else { String::new() };
                let tone = if pct < 15 { Tone::Bad } else { Tone::Good };
                let mut r = vec![Row::meter("Charge", format!("{pct}%"), pct as f32 / 100.0, tone)];
                r.extend(rows(&[
                    ("Condition", s(health, "sppower_battery_health")),
                    ("Capacity", s(health, "sppower_battery_health_maximum_capacity")),
                    ("Cycles", s(health, "sppower_battery_cycle_count")),
                    ("Model", s(model, "sppower_battery_device_name")),
                    ("Serial", s(model, "sppower_battery_serial_number")),
                ]));
                d.sections.push(Section::new("Battery", r));
                out.push(d);
            }
            "sppower_ac_charger_information" if yes(&s(p, "sppower_battery_charger_connected")) => {
                let mut d = dev("mac:charger".into(), Category::Power, Kind::Plug, "Power adapter".into());
                let w = s(p, "sppower_ac_charger_watts");
                d.value = if w.is_empty() { String::new() } else { format!("{w} W") };
                d.sections.push(Section::new("Charger", rows(&[("Watts", w), ("Name", s(p, "sppower_ac_charger_name"))])));
                out.push(d);
            }
            _ => {}
        }
    }
}

/// `Apple M2 Pro` and the core counts. Apple chips report no clock speed.
pub fn cpu_vendor(brand: &str) -> &'static str {
    if brand.starts_with("Apple") {
        "Apple"
    } else if brand.contains("Intel") {
        "Intel"
    } else {
        ""
    }
}

/// `ps -A -o %cpu` sums the percent of every process. 100 is one thread at full load.
pub fn load_of(ps: &str, threads: usize) -> f32 {
    let sum: f32 = ps.lines().filter_map(|l| l.trim().replace(',', ".").parse::<f32>().ok()).sum();
    (sum / 100.0 / threads.max(1) as f32).clamp(0.0, 1.0)
}

#[cfg(target_os = "macos")]
pub mod live {
    use std::ffi::CString;

    use super::*;
    use crate::hw::raw::Cpu;

    fn sysctl_str(name: &str) -> Option<String> {
        let c = CString::new(name).ok()?;
        let mut len = 0usize;
        // SAFETY: the first call asks for the size, the second fills a buffer of that size.
        unsafe {
            if libc::sysctlbyname(c.as_ptr(), std::ptr::null_mut(), &mut len, std::ptr::null_mut(), 0) != 0 || len == 0 {
                return None;
            }
            let mut buf = vec![0u8; len];
            if libc::sysctlbyname(c.as_ptr(), buf.as_mut_ptr().cast(), &mut len, std::ptr::null_mut(), 0) != 0 {
                return None;
            }
            buf.truncate(len);
            Some(String::from_utf8_lossy(&buf).trim_end_matches('\0').trim().to_string())
        }
    }

    fn sysctl_u64(name: &str) -> Option<u64> {
        let c = CString::new(name).ok()?;
        let mut v = 0u64;
        let mut len = std::mem::size_of::<u64>();
        // SAFETY: the value is at most 8 bytes. Smaller ones fill the low bytes of a zeroed u64.
        let r = unsafe { libc::sysctlbyname(c.as_ptr(), (&mut v as *mut u64).cast(), &mut len, std::ptr::null_mut(), 0) };
        (r == 0).then_some(v)
    }

    fn run(cmd: &str, args: &[&str]) -> String {
        soroi_desktop_mac::run(cmd, args).unwrap_or_default()
    }

    pub fn cpu() -> Cpu {
        let model = sysctl_str("machdep.cpu.brand_string").unwrap_or_default();
        let threads = sysctl_u64("hw.logicalcpu").unwrap_or(1) as usize;
        let cores = sysctl_u64("hw.physicalcpu").unwrap_or(threads as u64) as usize;
        let hybrid = sysctl_u64("hw.perflevel1.physicalcpu").map(|e| (sysctl_u64("hw.perflevel0.physicalcpu").unwrap_or(0) as usize, e as usize));
        let mhz = sysctl_u64("hw.cpufrequency").map_or(0.0, |h| h as f32 / 1e6);
        let max_mhz = sysctl_u64("hw.cpufrequency_max").map_or(0.0, |h| h as f32 / 1e6);
        let caches = [("L1d", "hw.l1dcachesize"), ("L1i", "hw.l1icachesize"), ("L2", "hw.l2cachesize"), ("L3", "hw.l3cachesize")]
            .iter()
            .filter_map(|(n, k)| sysctl_u64(k).filter(|v| *v > 0).map(|v| (n.to_string(), v)))
            .collect();
        Cpu {
            vendor: cpu_vendor(&model).to_string(),
            model,
            threads,
            cores,
            hybrid,
            mhz,
            max_mhz,
            caches,
            virt: None,
            microcode: None,
            scaling: None,
            temp: None,
            load: load_of(&run("ps", &["-A", "-o", "%cpu="]), threads),
        }
    }

    fn wifi_on() -> Option<bool> {
        let ports = run("networksetup", &["-listallhardwareports"]);
        let dev = wifi_device(&ports)?;
        Some(run("networksetup", &["-getairportpower", &dev]).trim_end().ends_with("On"))
    }

    pub fn scan() -> Vec<Device> {
        let mut args = vec!["-json", "-detailLevel", "mini"];
        args.extend(TYPES);
        let json: Value = serde_json::from_str(&run("system_profiler", &args)).unwrap_or(Value::Null);
        devices(&json, wifi_on())
    }

    pub fn machine() -> Machine {
        let hw = run("system_profiler", &["-json", "SPHardwareDataType"]);
        let hw: Value = serde_json::from_str(&hw).unwrap_or(Value::Null);
        let first = &hw["SPHardwareDataType"][0];
        let model = [s(first, "machine_name"), s(first, "machine_model")].iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join(" ");
        Machine {
            vendor: "Apple".into(),
            model,
            kernel: run("sw_vers", &["-productVersion"]).trim().to_string(),
            hostname: soroi_desktop_mac::run("scutil", &["--get", "ComputerName"])
                .map(|h| h.trim().to_string())
                .unwrap_or_else(|_| "Mac".into()),
        }
    }

    /// Runs one device action. Bluetooth needs `blueutil` from Homebrew, macOS has no tool of its own.
    pub fn act(a: &Action) -> Result<String, String> {
        let diskutil = |args: &[&str]| soroi_desktop_mac::run("diskutil", args).map(|_| String::new());
        let blueutil = |args: &[&str]| {
            soroi_desktop_mac::run("blueutil", args).map(|_| String::new()).map_err(|e| {
                if e.contains("No such file") || e.contains("not found") {
                    "Install blueutil (brew install blueutil) to switch Bluetooth from Manifest".into()
                } else {
                    e
                }
            })
        };
        match a {
            Action::Eject { disk, .. } => diskutil(&["eject", disk]),
            Action::Mount { part } => diskutil(&["mount", part]),
            Action::Unmount { part } => diskutil(&["unmount", part]),
            Action::Radio { on, name, .. } if name == "Wi-Fi" => {
                let dev = wifi_device(&run("networksetup", &["-listallhardwareports"])).ok_or("This Mac has no Wi-Fi")?;
                soroi_desktop_mac::run("networksetup", &["-setairportpower", &dev, if *on { "on" } else { "off" }]).map(|_| String::new())
            }
            Action::Radio { on, .. } => blueutil(&["--power", if *on { "1" } else { "0" }]),
            Action::Bluetooth { address, connect, .. } => blueutil(&[if *connect { "--connect" } else { "--disconnect" }, address]),
            Action::Open(path) => soroi_desktop_mac::open(path).map(|_| String::new()),
        }
    }
}

/// `Hardware Port: Wi-Fi` is followed by `Device: en0`.
pub fn wifi_device(ports: &str) -> Option<String> {
    let mut lines = ports.lines();
    while let Some(l) = lines.next() {
        if l.trim() == "Hardware Port: Wi-Fi" {
            return lines.next()?.trim().strip_prefix("Device: ").map(str::to_string);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_system_profiler() {
        let json: Value = serde_json::from_str(
            r#"{"SPDisplaysDataType":[{"_name":"Apple M2 Pro","sppci_model":"Apple M2 Pro","sppci_cores":"16","sppci_bus":"spdisplays_builtin",
                "spdisplays_vendor":"sppci_vendor_Apple","spdisplays_ndrvs":[{"_name":"Color LCD","_spdisplays_resolution":"3024 x 1964 @ 120.00Hz",
                "spdisplays_main":"spdisplays_yes","spdisplays_connection_type":"spdisplays_internal"}]}],
              "SPStorageDataType":[{"_name":"Stick","bsd_name":"disk4s1","file_system":"ExFAT","size_in_bytes":32000000000,
                "free_space_in_bytes":16000000000,"mount_point":"/Volumes/Stick","physical_drive":{"device_name":"Flash","is_internal_disk":"no","protocol":"USB"}}],
              "SPNetworkDataType":[{"_name":"Wi-Fi","interface":"en0","type":"AirPort","hardware":"AirPort","ip_address":["192.168.1.5"]}],
              "SPBluetoothDataType":[{"controller_properties":{"controller_state":"attrib_on","controller_address":"AA:BB"},
                "device_connected":[{"AirPods":{"device_address":"11:22","device_minorType":"Headphones","device_batteryLevelLeft":"80%"}}]}],
              "SPUSBHostDataType":[{"_name":"USB31Bus","_items":[{"_name":"USB Receiver","USBDeviceKeyVendorID":"0x046d","USBDeviceKeyProductID":"0xc52b",
                "USBDeviceKeyVendorName":"Logitech","USBKeyLocationID":"0x01100000"}]}],
              "SPPowerDataType":[{"_name":"spbattery_information","sppower_battery_charge_info":{"sppower_battery_state_of_charge":82}}]}"#,
        )
        .unwrap();
        let d = devices(&json, Some(false));
        let find = |k: &str| d.iter().find(|x| x.key == k).unwrap();
        assert_eq!(find("mac:monitor:Color LCD:").value, "3024x1964");
        assert_eq!(find("mac:monitor:Color LCD:").parent.as_deref(), Some("mac:gpu:Apple M2 Pro"));
        assert!(matches!(find("mac:volume:disk4s1").primary, Some((_, Action::Eject { .. }))));
        assert_eq!(find("mac:net:en0").status, Status::Off("Wi-Fi is off".into()));
        assert_eq!(find("mac:bt:11:22").kind, Kind::Headphones);
        assert_eq!(find("mac:bt:11:22").value, "80%");
        let usb = d.iter().find(|x| x.title == "USB Receiver").unwrap();
        assert_eq!((usb.ids.as_str(), usb.category), ("046d:c52b", Category::Input));
        assert_eq!(find("mac:battery").value, "82%");
    }

    #[test]
    fn reads_ports_and_load() {
        assert_eq!(wifi_device("Hardware Port: Ethernet\nDevice: en1\n\nHardware Port: Wi-Fi\nDevice: en0\n").as_deref(), Some("en0"));
        assert!((load_of("50.0\n 30,0\n", 4) - 0.2).abs() < 1e-6);
    }
}
