//! Turns what the scan read into list rows and detail sections. No file access here, so the demo and the
//! tests use it too.

use std::collections::{BTreeSet, HashMap};

use super::ids::{short_model, short_vendor};
use super::model::*;
use super::raw::*;
use crate::format;

pub fn devices(raws: &[Raw], cpu: &Cpu) -> Vec<Device> {
    let mut out = vec![processor(cpu)];
    for r in raws {
        out.extend(device(r));
    }
    finish(out)
}

/// Adds the location and child rows, fills the search text and sorts the list. The macOS scan uses it too.
pub fn finish(mut out: Vec<Device>) -> Vec<Device> {
    let titles: HashMap<String, (String, String)> = out.iter().map(|d| (d.key.clone(), (d.title.clone(), d.bus.clone()))).collect();
    let mut children: HashMap<String, Vec<Row>> = HashMap::new();
    for d in &out {
        if let Some(p) = &d.parent {
            children.entry(p.clone()).or_default().push(Row::link(d.bus.clone(), d.title.clone(), d.key.clone()));
        }
    }
    for d in &mut out {
        let mut loc = Vec::new();
        if let Some((title, _)) = d.parent.as_ref().and_then(|p| titles.get(p)) {
            loc.push(Row::link("Connected to", title.clone(), d.parent.clone().unwrap_or_default()));
        }
        if d.key.starts_with("/sys/") {
            loc.push(Row::copy("Sysfs path", d.key.clone()));
        }
        if !loc.is_empty() {
            d.sections.push(Section::new("Location", loc));
        }
        if let Some(mut rows) = children.remove(&d.key) {
            rows.sort_by(|a, b| a.value.cmp(&b.value));
            d.sections.push(Section::new("Connected devices", rows));
        }
        let mut s = vec![d.title.clone(), d.vendor.clone(), d.bus.clone(), d.summary.clone(), d.ids.clone(), d.category.title().into()];
        s.extend(d.driver.clone());
        s.extend(d.sections.iter().flat_map(|x| x.rows.iter().map(|r| r.value.clone())));
        d.search = s.join("\n").to_lowercase();
    }
    out.sort_by(|a, b| {
        a.category.cmp(&b.category).then_with(|| rank(a).cmp(&rank(b))).then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
    out
}

/// Devices that work first, then switched off ones. Inside a group, the order is by name.
fn rank(d: &Device) -> u8 {
    match d.status {
        Status::Off(_) => 1,
        _ => 0,
    }
}

pub fn processor(c: &Cpu) -> Device {
    let title = c
        .model
        .replace("(R)", "")
        .replace("(TM)", "")
        .replace(" CPU", "")
        .split(" @ ")
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let vendor = match c.vendor.as_str() {
        "GenuineIntel" => "Intel",
        "AuthenticAMD" => "AMD",
        v => v,
    };
    let cores = match c.hybrid {
        Some((p, e)) => format!("{} ({p} performance, {e} efficient)", c.cores),
        None => c.cores.to_string(),
    };
    let mut rows = vec![Row::text("Model", c.model.clone()), Row::text("Cores", cores), Row::text("Threads", c.threads.to_string())];
    // Apple chips report no clock speed.
    if c.mhz > 0.0 {
        rows.push(Row::text("Clock now", format!("{} on average", format::ghz(c.mhz))));
    }
    if c.max_mhz > 0.0 {
        rows.push(Row::text("Top clock", format::ghz(c.max_mhz)));
    }
    let tone = if c.load > 0.85 { Tone::Warn } else { Tone::Accent };
    rows.push(Row::meter("Load", format!("{:.0}%", c.load * 100.0), c.load, tone));
    if let Some(t) = c.temp {
        rows.push(temp_row("Temperature", t, 100.0));
    }
    let mut more = Vec::new();
    if !c.caches.is_empty() {
        let s: Vec<String> = c.caches.iter().map(|(n, b)| format!("{n} {}", format::mem(*b))).collect();
        more.push(Row::text("Cache", s.join(", ")));
    }
    if let Some(v) = &c.virt {
        more.push(Row::text("Virtualization", v.clone()));
    }
    if let Some(s) = &c.scaling {
        more.push(Row::copy("Clock control", s.clone()));
    }
    if let Some(m) = &c.microcode {
        more.push(Row::copy("Microcode", m.clone()));
    }
    Device {
        key: "cpu".into(),
        category: Category::Processor,
        kind: Kind::Cpu,
        title,
        vendor: vendor.to_string(),
        bus: String::new(),
        driver: None,
        status: Status::Ok,
        summary: format!("{} cores, {} threads", c.cores, c.threads),
        value: if c.mhz > 0.0 { format::ghz(c.mhz) } else { format!("{:.0}%", c.load * 100.0) },
        ids: String::new(),
        parent: None,
        sections: vec![Section::new("Processor", rows), Section::new("Features", more)],
        radio: None,
        primary: None,
        search: String::new(),
    }
}

fn temp_row(label: &str, c: f32, hot: f32) -> Row {
    let tone = if c >= hot - 5.0 {
        Tone::Bad
    } else if c >= hot - 20.0 {
        Tone::Warn
    } else {
        Tone::Good
    };
    Row::meter(label, format!("{c:.0} °C"), c / hot, tone)
}

struct Parts<'a> {
    inputs: Vec<&'a Input>,
    disks: Vec<&'a Disk>,
    sounds: Vec<&'a Sound>,
    nets: Vec<&'a Net>,
    outputs: Vec<&'a Output>,
    video: Option<&'a Video>,
    powers: Vec<&'a Power>,
    bt: Vec<&'a String>,
}

fn parts(r: &Raw) -> Parts<'_> {
    let mut p = Parts { inputs: vec![], disks: vec![], sounds: vec![], nets: vec![], outputs: vec![], video: None, powers: vec![], bt: vec![] };
    for f in &r.funcs {
        match f {
            Func::Input(i) => p.inputs.push(i),
            Func::Disk(d) => p.disks.push(d),
            Func::Sound(s) => p.sounds.push(s),
            Func::Net(n) => p.nets.push(n),
            Func::Output(o) => p.outputs.push(o),
            Func::Video(v) => p.video = Some(v),
            Func::Power(x) => p.powers.push(x),
            Func::Bluetooth(b) => p.bt.push(b),
        }
    }
    p
}

const FINGERPRINT_VENDORS: [u16; 6] = [0x27c6, 0x1c7a, 0x10a5, 0x138a, 0x147e, 0x2808];

fn device(r: &Raw) -> Vec<Device> {
    let p = parts(r);
    let mut extra = Vec::new();
    let (pci, usb) = match &r.origin {
        Origin::Pci(x) => (Some(x), None),
        Origin::Usb(x) => (None, Some(x)),
        Origin::Bluetooth(b) => return vec![bluetooth(r, b, &p)],
        Origin::Jack(j) => return vec![jack(r, j)],
        Origin::None => return Vec::new(),
        // Interfaces that found no owner leave an empty row behind. It shows nothing useful.
        Origin::Other { .. } if r.funcs.is_empty() => return Vec::new(),
        Origin::Other { .. } => (None, None),
    };
    let class = pci.map_or(0, |x| x.class >> 8);
    let usb_class = |c: u8| usb.is_some_and(|u| u.class == c || u.ifaces.iter().any(|i| i.class == c));
    let main_inputs: BTreeSet<InputKind> = p.inputs.iter().map(|i| i.kind).filter(|k| k.is_main()).collect();
    let fingerprint = usb.is_some_and(|u| {
        FINGERPRINT_VENDORS.contains(&u.vendor) || u.product_str.as_deref().unwrap_or_default().to_lowercase().contains("fingerprint")
    });
    let removable = p.disks.iter().any(|d| d.removable || matches!(d.transport.as_str(), "usb" | "mmc")) || usb.is_some();

    let (category, kind) = if !p.outputs.is_empty() || class >> 8 == 0x03 {
        (Category::Display, Kind::Gpu)
    } else if p.video.is_some() || usb_class(0x0e) {
        (Category::Camera, Kind::Camera)
    } else if !p.disks.is_empty() {
        (Category::Storage, if removable { Kind::UsbDrive } else { Kind::Disk })
    } else if class >> 8 == 0x01 {
        (Category::Storage, Kind::Chip)
    } else if let Some(n) = p.nets.first() {
        (Category::Network, if n.wireless { Kind::Wifi } else { Kind::Ethernet })
    } else if class >> 8 == 0x02 {
        (Category::Network, if class & 0xff == 0x80 { Kind::Wifi } else { Kind::Ethernet })
    } else if !p.bt.is_empty() || usb_class(0xe0) {
        (Category::Bluetooth, Kind::Bluetooth)
    } else if !p.sounds.is_empty() || class >> 8 == 0x04 || usb_class(0x01) {
        (Category::Audio, Kind::Audio)
    } else if !main_inputs.is_empty() {
        (Category::Input, input_kind(&main_inputs, &r.key))
    } else if p.powers.iter().any(|x| x.system) {
        let battery = p.powers.iter().any(|x| x.kind == PowerKind::Battery);
        (Category::Power, if battery { Kind::Battery } else { Kind::Plug })
    } else if let Some(u) = usb {
        let kind = if fingerprint {
            Kind::Fingerprint
        } else if u.class == 0x09 {
            Kind::Hub
        } else {
            Kind::Usb
        };
        (Category::Usb, kind)
    } else if !p.inputs.is_empty() {
        (Category::System, Kind::Button)
    } else {
        (Category::System, if class >> 8 == 0x0c && class & 0xff == 0x03 { Kind::Usb } else { Kind::Chip })
    };

    let mut sections = Vec::new();
    let mut summary = String::new();
    let mut value = String::new();
    let (title, vendor, bus, ids);
    let driver;
    let mut status;

    match &r.origin {
        Origin::Pci(x) => {
            let full = x.device_name.clone().or_else(|| x.class_name.clone()).unwrap_or_else(|| format!("Device {:04x}", x.device));
            title = match p.disks.as_slice() {
                [d] => d.model.clone().unwrap_or_else(|| short_model(&full)),
                _ => short_model(&full),
            };
            vendor = x.vendor_name.as_deref().map(short_vendor).unwrap_or_else(|| format!("{:04x}", x.vendor));
            bus = if x.link.is_some() { "PCIe".to_string() } else { "PCI".to_string() };
            ids = format!("{:04x}:{:04x}", x.vendor, x.device);
            driver = r.driver.clone();
            // Bridges, host bridges, memory and system peripherals often run without a driver.
            let expected = !matches!(x.class >> 16, 0x05 | 0x06 | 0x08 | 0x11 | 0x13 | 0xff);
            status = if driver.is_some() { Status::Ok } else { Status::NoDriver { expected } };
            let mut rows = vec![Row::text("Name", full)];
            if let Some(v) = &x.vendor_name {
                rows.push(Row::text("Vendor", v.clone()));
            }
            if let Some(c) = &x.class_name {
                rows.push(Row::text("Type", c.clone()));
            }
            rows.push(Row::copy("IDs", ids.clone()));
            if x.sub_vendor != 0 {
                rows.push(Row::copy("Subsystem", format!("{:04x}:{:04x}", x.sub_vendor, x.sub_device)));
            }
            rows.push(Row::text("Revision", format!("{:02x}", x.rev)));
            sections.push(Section::new("Device", rows));
            let mut conn = vec![Row::copy("Slot", x.slot.clone())];
            if let Some((speed, w)) = &x.link {
                conn.insert(0, Row::text("Link", format!("{}, {}", format::pcie(speed, *w), speed)));
            }
            sections.push(Section::new("Connection", conn));
        }
        Origin::Usb(u) => {
            let named = u.product_str.clone().or_else(|| u.product_name.clone()).unwrap_or_else(|| "USB device".into());
            title = if fingerprint && !named.to_lowercase().contains("finger") { "Fingerprint reader".into() } else { named.clone() };
            vendor = u.vendor_name.as_deref().or(u.manufacturer.as_deref()).map(short_vendor).unwrap_or_else(|| format!("{:04x}", u.vendor));
            bus = "USB".into();
            ids = format!("{:04x}:{:04x}", u.vendor, u.product);
            let drivers: BTreeSet<&str> = u.ifaces.iter().filter_map(|i| i.driver.as_deref()).collect();
            driver = (!drivers.is_empty()).then(|| drivers.into_iter().collect::<Vec<_>>().join(", "));
            let missing: Vec<&Iface> = u.ifaces.iter().filter(|i| i.driver.is_none()).collect();
            status = if missing.iter().any(|i| i.class != 0xff && i.class != 0xfe) {
                Status::NoDriver { expected: true }
            } else if driver.is_none() {
                // Vendor-specific devices, like fingerprint readers, often work through a program instead.
                Status::NoDriver { expected: false }
            } else {
                Status::Ok
            };
            let mut rows = vec![Row::text("Name", named)];
            if let Some(m) = &u.manufacturer {
                rows.push(Row::text("Maker", m.clone()));
            }
            if let Some(v) = &u.vendor_name {
                rows.push(Row::text("Vendor", v.clone()));
            }
            if let Some(c) = &u.class_name {
                rows.push(Row::text("Type", c.clone()));
            }
            rows.push(Row::copy("IDs", ids.clone()));
            if let Some(s) = &u.serial {
                rows.push(Row::copy("Serial", s.clone()));
            }
            sections.push(Section::new("Device", rows));
            let mut conn = Vec::new();
            if let Some(s) = &u.speed {
                conn.push(Row::text("Speed", format::usb_speed(s)));
            }
            conn.push(Row::copy("Port", u.port.clone()));
            if let Some(mp) = &u.max_power {
                conn.push(Row::text("Max power", mp.replace("mA", " mA")));
            }
            sections.push(Section::new("Connection", conn));
        }
        Origin::Other { subsystem, name } => {
            title = other_title(&p, name);
            vendor = p
                .inputs
                .iter()
                .find_map(|i| i.vendor_name.as_deref())
                .map(short_vendor)
                .or_else(|| p.powers.iter().find_map(|x| x.maker.clone()))
                .unwrap_or_default();
            bus = other_bus(subsystem, &p);
            ids = p.inputs.iter().find(|i| i.vendor != 0).map(|i| format!("{:04x}:{:04x}", i.vendor, i.product)).unwrap_or_default();
            driver = r.driver.clone();
            status = Status::Ok;
            let mut rows = vec![Row::text("Bus", bus.clone()), Row::copy("Name", name.clone())];
            if !ids.is_empty() {
                rows.push(Row::copy("IDs", ids.clone()));
            }
            sections.push(Section::new("Device", rows));
        }
        _ => unreachable!("handled above"),
    }

    sections.push(driver_section(r, &driver, &status));

    if let Some(radio) = r.radios.first() {
        if radio.hard {
            status = Status::Off("Blocked by a hardware switch".into());
        } else if radio.soft {
            status = Status::Off("Radio off".into());
        }
    }

    for n in &p.nets {
        let state = match n.state.as_str() {
            "up" => "Connected",
            "dormant" => "Connecting",
            "down" if p.radios_off(r) => "Radio off",
            "down" => "Not connected",
            _ => "Unknown",
        };
        let mut rows =
            vec![Row::copy("Interface", n.iface.clone()), Row::text("Type", if n.wireless { "Wi-Fi" } else { "Wired" }), Row::text("State", state)];
        if let Some(m) = &n.mac {
            rows.push(Row::copy("MAC", m.clone()));
        }
        if let Some(s) = n.speed {
            rows.push(Row::text("Speed", format!("{s} Mb/s")));
        }
        sections.push(Section::new("Network interface", rows));
        summary = n.iface.clone();
    }
    for b in &p.bt {
        sections.push(Section::new("Bluetooth", vec![Row::copy("Adapter", (*b).clone())]));
        summary = format!("adapter {b}");
    }
    if let Some(radio) = r.radios.first() {
        let state = if radio.hard {
            "Blocked by a hardware switch or the airplane key"
        } else if radio.soft {
            "Off"
        } else {
            "On"
        };
        let name = if radio.kind == "wlan" { "Wi-Fi" } else { "Bluetooth" };
        sections.push(Section::new("Radio", vec![Row::text(name, state), Row::copy("Switch", format!("rfkill{}", radio.idx))]));
    }
    for d in &p.disks {
        let (sec, parts_sec) = disk_sections(d, removable);
        sections.push(sec);
        if let Some(ps) = parts_sec {
            sections.push(ps);
        }
    }
    let size: u64 = p.disks.iter().map(|d| d.size).sum();
    if !p.disks.is_empty() {
        value = if size > 0 { format::disk(size) } else { "No media".into() };
        summary = match p.disks.first().map(|d| d.transport.as_str()) {
            Some("nvme") => "NVMe".into(),
            Some("ata") => "SATA".into(),
            Some("usb") => "USB drive".into(),
            Some("mmc") => "SD card".into(),
            _ => String::new(),
        };
    }
    for s in &p.sounds {
        let mut rows = vec![Row::copy("Card", format!("card{} ({})", s.index, s.id))];
        if !s.name.is_empty() {
            rows.push(Row::text("Name", s.name.clone()));
        }
        if !s.codecs.is_empty() {
            rows.push(Row::text("Codecs", s.codecs.join(", ")));
        }
        rows.push(Row::text("Streams", format!("{} playback, {} capture", s.playback, s.capture)));
        sections.push(Section::new("Sound card", rows));
        if summary.is_empty() {
            summary = s.codecs.first().cloned().unwrap_or_else(|| s.id.clone());
        }
    }
    if let Some(v) = p.video {
        let mut rows = Vec::new();
        if !v.sensors.is_empty() {
            rows.push(Row::text("Sensor", v.sensors.join(", ")));
        }
        let nodes = match v.nodes.as_slice() {
            [one] => format!("/dev/{one}"),
            [first, .., last] => format!("/dev/{first} to /dev/{last} ({} nodes)", v.nodes.len()),
            [] => String::new(),
        };
        rows.push(Row::copy("Video", nodes));
        rows.push(Row::text("Names", v.names.iter().take(3).cloned().collect::<Vec<_>>().join(", ")));
        sections.push(Section::new("Camera", rows));
        summary = v.sensors.first().map(|s| format!("sensor {s}")).unwrap_or_default();
    }
    if !p.outputs.is_empty() {
        let mut rows = Vec::new();
        let mut on = 0;
        for o in &p.outputs {
            if o.connected {
                on += 1;
                let m = monitor(r, o);
                rows.push(Row::link(o.name.clone(), m.title.clone(), m.key.clone()));
                extra.push(m);
            } else {
                rows.push(Row::text(o.name.clone(), "Not connected"));
            }
        }
        sections.push(Section::new("Outputs", rows));
        summary = match on {
            0 => "no displays".into(),
            1 => "1 display".into(),
            n => format!("{n} displays"),
        };
    }
    if !p.inputs.is_empty() {
        sections.push(input_section(&p.inputs));
        if category == Category::Input || category == Category::System {
            let kinds: BTreeSet<InputKind> = p.inputs.iter().map(|i| i.kind).collect();
            summary = kinds.iter().map(|k| k.label()).collect::<Vec<_>>().join(", ");
        }
    }
    for x in &p.powers {
        sections.push(power_section(x));
        if let Some(pc) = x.percent {
            value = format!("{pc:.0}%");
        } else if x.kind != PowerKind::Battery && x.online == Some(true) {
            value = x.watts.map(|w| format!("{w:.0} W")).unwrap_or_else(|| "On".into());
        }
        if category == Category::Power {
            summary =
                x.status.clone().unwrap_or_else(|| if x.online == Some(true) { "plugged in".into() } else { "unplugged".into() }).to_lowercase();
        }
    }
    if !r.temps.is_empty() {
        let rows = r.temps.iter().map(|(l, t)| temp_row(l, *t, 85.0)).collect();
        sections.push(Section::new("Sensors", rows));
    }

    let primary =
        p.disks.iter().find(|d| removable && d.size > 0).map(|d| ("Eject".to_string(), Action::Eject { disk: d.name.clone(), title: title.clone() }));
    let mut out = vec![Device {
        key: r.key.clone(),
        category,
        kind,
        title,
        vendor,
        bus,
        driver,
        status,
        summary,
        value,
        ids,
        parent: r.parent.clone(),
        sections,
        radio: r.radios.first().map(|x| Radio { idx: x.idx, soft: x.soft, hard: x.hard }),
        primary,
        search: String::new(),
    }];
    out.extend(extra);
    out
}

impl Parts<'_> {
    fn radios_off(&self, r: &Raw) -> bool {
        r.radios.iter().any(|x| x.soft || x.hard)
    }
}

fn input_kind(kinds: &BTreeSet<InputKind>, key: &str) -> Kind {
    let lower = key.to_lowercase();
    if kinds.contains(&InputKind::Gamepad) {
        Kind::Gamepad
    } else if kinds.contains(&InputKind::Touchpad) {
        Kind::Touchpad
    } else if kinds.contains(&InputKind::Mouse) && !(kinds.contains(&InputKind::Keyboard) && lower.contains("keyboard")) {
        Kind::Mouse
    } else {
        Kind::Keyboard
    }
}

fn other_title(p: &Parts, name: &str) -> String {
    if let Some(d) = p.disks.first() {
        return d.model.clone().unwrap_or_else(|| d.name.clone());
    }
    if let Some(x) = p.powers.first() {
        return match x.kind {
            PowerKind::Battery => "Battery".into(),
            PowerKind::Mains => "AC adapter".into(),
            PowerKind::Usb => "USB-C power".into(),
        };
    }
    if p.inputs.iter().any(|i| i.kind == InputKind::Touchpad) {
        return "Touchpad".into();
    }
    let main = p.inputs.iter().find(|i| i.kind.is_main()).or(p.inputs.first());
    match main {
        Some(i) if i.name.starts_with("AT Translated") || i.name.starts_with("AT Raw Set") => "Built-in keyboard".into(),
        Some(i) => i.name.clone(),
        None => name.to_string(),
    }
}

fn other_bus(subsystem: &str, p: &Parts) -> String {
    let input_bus = p.inputs.first().map_or(0, |i| i.bus);
    match subsystem {
        "hid" => match input_bus {
            0x03 => "USB",
            0x05 => "Bluetooth",
            0x18 => "I²C",
            _ => "HID",
        },
        "serio" => "PS/2",
        "i2c" => "I²C",
        "spi" => "SPI",
        "mmc" | "sdio" => "SD",
        "scsi" => match p.disks.first().map(|d| d.transport.as_str()) {
            Some("ata") => "SATA",
            Some("usb") => "USB",
            _ => "SCSI",
        },
        _ => "Built-in",
    }
    .to_string()
}

fn driver_section(r: &Raw, driver: &Option<String>, status: &Status) -> Section {
    let mut rows = Vec::new();
    match driver {
        Some(d) => {
            rows.push(Row::copy("Driver", d.clone()));
            if let Some(m) = &r.module
                && Some(m.replace('_', "-")) != Some(d.replace('_', "-"))
            {
                rows.push(Row::copy("Kernel module", m.clone()));
            }
        }
        None => rows.push(Row::text("Driver", "None")),
    }
    if let Some(c) = &r.candidates {
        let v = if c.is_empty() { "None in this kernel".to_string() } else { c.join(", ") };
        rows.push(Row::text("Modules that fit", v));
    }
    if matches!(status, Status::NoDriver { expected: false }) && matches!(r.origin, Origin::Usb(_)) {
        rows.push(Row::text("Note", "Devices like this often work through a program, without a kernel driver"));
    }
    match r.runtime.as_deref() {
        Some("active") => rows.push(Row::text("Power state", "Awake")),
        Some("suspended") => rows.push(Row::text("Power state", "Sleeping to save power")),
        _ => {}
    }
    if let Some(m) = &r.modalias {
        rows.push(Row::copy("Modalias", m.clone()));
    }
    Section::new("Driver", rows)
}

fn disk_sections(d: &Disk, removable: bool) -> (Section, Option<Section>) {
    let kind = match d.transport.as_str() {
        "nvme" => "NVMe SSD",
        "mmc" => "SD or eMMC card",
        "usb" => "USB drive",
        _ if d.rotational => "Hard disk",
        _ => "SSD",
    };
    let mut rows = vec![Row::copy("Disk", format!("/dev/{}", d.name)), Row::text("Size", format::disk(d.size)), Row::text("Type", kind)];
    if let Some(m) = &d.model {
        rows.push(Row::text("Model", m.clone()));
    }
    if let Some(s) = &d.serial {
        rows.push(Row::copy("Serial", s.clone()));
    }
    if let Some(f) = &d.firmware {
        rows.push(Row::copy("Firmware", f.clone()));
    }
    if d.read_only {
        rows.push(Row::text("Write", "Read only"));
    }
    let sec = Section::new(format!("Disk {}", d.name), rows);
    if d.parts.is_empty() {
        return (sec, None);
    }
    let mut rows = Vec::new();
    for p in &d.parts {
        let mut bits: Vec<String> = Vec::new();
        bits.extend(p.fs.clone());
        bits.extend(p.label.clone());
        if p.swap {
            bits.push("swap".into());
        }
        bits.extend(p.mounts.first().cloned());
        let dev = format!("/dev/{}", p.name);
        let row = match p.usage {
            Some((used, total)) => {
                bits.push(format!("{} of {} used", format::disk(used), format::disk(total)));
                let frac = used as f32 / total.max(1) as f32;
                let tone = if frac > 0.95 {
                    Tone::Bad
                } else if frac > 0.85 {
                    Tone::Warn
                } else {
                    Tone::Accent
                };
                Row::meter(p.name.clone(), bits.join(" · "), frac, tone)
            }
            None => {
                bits.push(format::disk(p.size));
                Row::text(p.name.clone(), bits.join(" · "))
            }
        };
        let row = match (p.mounts.first(), removable, p.fs.is_some() && !p.swap) {
            (Some(_), true, _) => row.with_act("Unmount", Action::Unmount { part: dev }),
            (Some(m), false, _) => row.with_act("Open", Action::Open(m.clone())),
            (None, true, true) => row.with_act("Mount", Action::Mount { part: dev }),
            _ => row,
        };
        rows.push(row);
    }
    (sec, Some(Section::new("Partitions", rows)))
}

fn input_section(inputs: &[&Input]) -> Section {
    let mut v: Vec<&&Input> = inputs.iter().collect();
    v.sort_by_key(|i| (i.kind, i.node.clone()));
    let rows = v
        .into_iter()
        .map(|i| {
            let mut label = i.kind.label().to_string();
            label[..1].make_ascii_uppercase();
            let value = match &i.node {
                Some(n) => format!("{} · /dev/input/{n}", i.name),
                None => i.name.clone(),
            };
            Row::text(label, value)
        })
        .collect();
    Section::new("Input", rows)
}

fn power_section(x: &Power) -> Section {
    let mut rows = Vec::new();
    let title = match (x.kind, x.system) {
        (PowerKind::Battery, true) => "Battery",
        (PowerKind::Battery, false) => "Device battery",
        (PowerKind::Mains, _) => "Power adapter",
        (PowerKind::Usb, _) => "USB-C port",
    };
    if let Some(pc) = x.percent {
        let tone = if pc < 15.0 {
            Tone::Bad
        } else if pc < 30.0 {
            Tone::Warn
        } else {
            Tone::Good
        };
        rows.push(Row::meter("Charge", format!("{pc:.0}%"), pc / 100.0, tone));
    }
    if let Some(s) = &x.status {
        rows.push(Row::text("Status", s.clone()));
    } else if let Some(on) = x.online {
        rows.push(Row::text("Status", if on { "Plugged in" } else { "Unplugged" }));
    }
    if let Some(h) = x.health {
        let tone = if h < 0.6 {
            Tone::Bad
        } else if h < 0.8 {
            Tone::Warn
        } else {
            Tone::Good
        };
        rows.push(Row::meter("Health", format!("{:.0}% of the design capacity", h * 100.0), h, tone));
    }
    if let Some(c) = x.cycles {
        rows.push(Row::text("Charge cycles", c.to_string()));
    }
    if let Some(h) = x.hours {
        let what = if x.status.as_deref() == Some("Charging") { "until full" } else { "left" };
        rows.push(Row::text("Time", format!("{} {what}", format::hours(h))));
    }
    match (x.kind, x.watts, x.volts, x.amps) {
        (PowerKind::Usb, _, Some(v), Some(a)) if x.online == Some(true) => {
            rows.push(Row::text("Supply", format!("{v:.0} V, {a:.2} A ({:.0} W)", v * a)));
        }
        (PowerKind::Battery, Some(w), _, _) => rows.push(Row::text("Power draw", format!("{w:.1} W"))),
        _ => {}
    }
    if let Some(t) = &x.usb_type {
        rows.push(Row::text("Protocol", t.replace("PD", "USB Power Delivery")));
    }
    if let Some(t) = &x.technology {
        rows.push(Row::text("Chemistry", t.clone()));
    }
    let made: Vec<String> = [x.maker.clone(), x.model.clone()].into_iter().flatten().collect();
    if !made.is_empty() {
        rows.push(Row::text("Model", made.join(" ")));
    }
    rows.push(Row::copy("Supply", x.name.clone()));
    Section::new(title, rows)
}

fn monitor(gpu: &Raw, o: &Output) -> Device {
    let builtin = o.name.starts_with("eDP") || o.name.starts_with("LVDS") || o.name.starts_with("DSI");
    let e = o.edid.as_ref();
    let title = e.and_then(|e| e.name.clone()).unwrap_or_else(|| if builtin { "Built-in display".into() } else { format!("{} monitor", o.name) });
    let title = if builtin && !title.to_lowercase().contains("built-in") && e.and_then(|e| e.name.as_ref()).is_none() {
        "Built-in display".into()
    } else {
        title
    };
    let vendor = o.maker_name.as_deref().map(short_vendor).or_else(|| e.map(|e| e.maker.clone())).unwrap_or_default();
    let bus = if builtin {
        "Built-in"
    } else if o.name.starts_with("HDMI") {
        "HDMI"
    } else if o.name.starts_with("DP") {
        "DisplayPort"
    } else if o.name.starts_with("DVI") {
        "DVI"
    } else if o.name.starts_with("VGA") {
        "VGA"
    } else {
        "Display"
    };
    let native = e.and_then(|e| e.native);
    let res = native.map(|(w, h, _)| format!("{w}×{h}")).or_else(|| o.modes.first().map(|m| m.replace('x', "×"))).unwrap_or_default();
    let mut rows = vec![Row::text("Name", title.clone())];
    if let Some(m) = &o.maker_name {
        rows.push(Row::text("Maker", m.clone()));
    }
    rows.push(Row::copy("Output", o.name.clone()));
    if let Some((w, h, hz)) = native {
        rows.push(Row::text("Native mode", format!("{w} × {h} at {hz:.0} Hz")));
    }
    if let Some(i) = e.and_then(|e| e.inches()) {
        let (w, h) = e.and_then(|e| e.size_mm).unwrap_or_default();
        rows.push(Row::text("Size", format!("{i:.1} inch ({} × {} cm)", w / 10, h / 10)));
    }
    if !o.modes.is_empty() {
        rows.push(Row::text("Modes", format!("{} resolutions", o.modes.len())));
    }
    if let Some(y) = e.and_then(|e| e.year) {
        rows.push(Row::text("Made", y.to_string()));
    }
    if let Some(s) = e.and_then(|e| e.serial.clone()) {
        rows.push(Row::copy("Serial", s));
    }
    rows.push(Row::text("State", if o.enabled { "On" } else { "Connected, turned off" }));
    Device {
        key: o.key.clone(),
        category: Category::Monitor,
        kind: Kind::Monitor,
        title,
        vendor,
        bus: bus.into(),
        driver: None,
        status: if o.enabled { Status::Ok } else { Status::Off("Turned off".into()) },
        summary: o.name.clone(),
        value: res,
        ids: e.map(|e| format!("{}:{:04x}", e.maker, e.product)).unwrap_or_default(),
        parent: Some(gpu.key.clone()),
        sections: vec![Section::new("Monitor", rows)],
        radio: None,
        primary: None,
        search: String::new(),
    }
}

/// Where a Bluetooth device goes, from its BlueZ icon name, and a word for what it is.
pub fn bt_kind(icon: &str) -> (Category, Kind, &'static str) {
    match icon {
        "audio-headset" => (Category::Audio, Kind::Headphones, "headset"),
        "audio-headphones" => (Category::Audio, Kind::Headphones, "headphones"),
        i if i.starts_with("audio") => (Category::Audio, Kind::Audio, "speaker"),
        "input-keyboard" => (Category::Input, Kind::Keyboard, "keyboard"),
        "input-mouse" => (Category::Input, Kind::Mouse, "mouse"),
        "input-gaming" => (Category::Input, Kind::Gamepad, "game controller"),
        "input-tablet" => (Category::Input, Kind::Touchpad, "tablet"),
        "phone" => (Category::Bluetooth, Kind::Bluetooth, "phone"),
        "computer" => (Category::Bluetooth, Kind::Bluetooth, "computer"),
        _ => (Category::Bluetooth, Kind::Bluetooth, "device"),
    }
}

fn bluetooth(r: &Raw, b: &BtDev, p: &Parts) -> Device {
    let (category, kind, what) = bt_kind(&b.icon);
    let state = if b.connected { "Connected" } else { "Paired, not connected" };
    let act = Action::Bluetooth { address: b.address.clone(), connect: !b.connected, name: b.name.clone() };
    let mut rows =
        vec![Row::text("Name", b.name.clone()), Row::text("Type", what), Row::copy("Address", b.address.clone()), Row::text("State", state)];
    if let Some(pc) = b.battery {
        let tone = if pc < 15 {
            Tone::Bad
        } else if pc < 30 {
            Tone::Warn
        } else {
            Tone::Good
        };
        rows.push(Row::meter("Battery", format!("{pc}%"), pc as f32 / 100.0, tone));
    }
    rows.push(Row::copy("Adapter", b.adapter.clone()));
    let mut sections = vec![Section::new("Bluetooth device", rows)];
    if !p.inputs.is_empty() {
        sections.push(input_section(&p.inputs));
    }
    Device {
        key: r.key.clone(),
        category,
        kind,
        title: b.name.clone(),
        vendor: String::new(),
        bus: "Bluetooth".into(),
        driver: None,
        status: if b.connected { Status::Ok } else { Status::Off("Not connected".into()) },
        summary: if b.connected { what.to_string() } else { format!("{what}, not connected") },
        value: b.battery.filter(|_| b.connected).map(|pc| format!("{pc}%")).unwrap_or_default(),
        ids: b.address.clone(),
        parent: r.parent.clone(),
        sections,
        radio: None,
        primary: Some((if b.connected { "Disconnect" } else { "Connect" }.into(), act)),
        search: String::new(),
    }
}

fn jack(r: &Raw, j: &Jack) -> Device {
    let rows = vec![
        Row::text("Port", j.description.clone()),
        Row::text("In use", if j.active { "Yes, sound plays here" } else { "No, another output plays" }),
        Row::copy("Sink", j.sink.clone()),
    ];
    Device {
        key: r.key.clone(),
        category: Category::Audio,
        kind: Kind::Headphones,
        title: j.port.clone(),
        vendor: String::new(),
        bus: "Audio jack".into(),
        driver: None,
        status: Status::Ok,
        summary: if j.active { "playing here".into() } else { "plugged in".into() },
        value: String::new(),
        ids: String::new(),
        parent: r.parent.clone(),
        sections: vec![Section::new("Audio jack", rows)],
        radio: None,
        primary: None,
        search: String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usb_raw(port: &str, vendor: u16, product: &str, ifaces: Vec<Iface>) -> Raw {
        Raw {
            key: format!("/sys/devices/pci0000:00/0000:00:14.0/usb3/{port}"),
            origin: Origin::Usb(Usb { port: port.into(), vendor, product: 1, product_str: Some(product.into()), ifaces, ..Default::default() }),
            ..Default::default()
        }
    }

    fn input(name: &str, kind: InputKind) -> Func {
        Func::Input(Input { name: name.into(), node: Some("event5".into()), kind, bus: 3, vendor: 0x046d, product: 1, vendor_name: None, uniq: None })
    }

    #[test]
    fn usb_receiver_is_an_input_device() {
        let mut r = usb_raw("3-3.3", 0x046d, "USB Receiver", vec![Iface { class: 3, driver: Some("usbhid".into()), modalias: None }]);
        r.funcs = vec![
            input("Logitech USB Receiver", InputKind::Keyboard),
            input("Logitech USB Receiver Mouse", InputKind::Mouse),
            input("Consumer Control", InputKind::MediaKeys),
        ];
        let d = &device(&r)[0];
        assert_eq!(d.category, Category::Input);
        assert_eq!(d.status, Status::Ok);
        assert_eq!(d.driver.as_deref(), Some("usbhid"));
        assert_eq!(d.summary, "keyboard, mouse, media keys");
        assert_eq!(d.kind, Kind::Mouse);
    }

    #[test]
    fn fingerprint_reader_without_driver_is_not_alarming() {
        let r = usb_raw("3-9", 0x27c6, "Goodix USB2.0 MISC", vec![Iface { class: 0xff, driver: None, modalias: None }]);
        let d = &device(&r)[0];
        assert_eq!(d.title, "Fingerprint reader");
        assert_eq!(d.kind, Kind::Fingerprint);
        assert_eq!(d.status, Status::NoDriver { expected: false });
    }

    #[test]
    fn gpu_outputs_become_monitor_rows() {
        let edid = super::super::edid::parse(&super::super::edid::sample("DELL U2723QE", "DEL", 2560, 1440));
        let out = Output {
            key: "/sys/devices/x/card1-DP-1".into(),
            name: "DP-1".into(),
            connected: true,
            enabled: true,
            modes: vec!["2560x1440".into()],
            edid,
            maker_name: Some("Dell Inc.".into()),
        };
        let off = Output { key: "/sys/devices/x/card1-DP-2".into(), name: "DP-2".into(), ..Default::default() };
        let r = Raw {
            key: "/sys/devices/x".into(),
            origin: Origin::Pci(Pci {
                class: 0x030000,
                device_name: Some("Alder Lake-P GT2 [Iris Xe Graphics]".into()),
                vendor_name: Some("Intel Corporation".into()),
                ..Default::default()
            }),
            driver: Some("i915".into()),
            funcs: vec![Func::Output(out), Func::Output(off)],
            ..Default::default()
        };
        let all = devices(&[r], &Cpu::default());
        let gpu = all.iter().find(|d| d.category == Category::Display).unwrap();
        assert_eq!(gpu.title, "Iris Xe Graphics");
        assert_eq!(gpu.vendor, "Intel");
        assert_eq!(gpu.summary, "1 display");
        let m = all.iter().find(|d| d.category == Category::Monitor).unwrap();
        assert_eq!(m.title, "DELL U2723QE");
        assert_eq!(m.vendor, "Dell");
        assert_eq!(m.value, "2560×1440");
        assert_eq!(m.bus, "DisplayPort");
        assert!(gpu.sections.iter().any(|s| s.title == "Connected devices"));
    }

    #[test]
    fn paired_headphones_show_in_audio() {
        let b = BtDev {
            address: "38:8F".into(),
            name: "Galaxy Buds2".into(),
            icon: "audio-headset".into(),
            connected: false,
            battery: None,
            adapter: "hci0".into(),
        };
        let r = Raw { key: "bluetooth:38:8F".into(), origin: Origin::Bluetooth(b), ..Default::default() };
        let d = &device(&r)[0];
        assert_eq!(d.category, Category::Audio);
        assert_eq!(d.kind, Kind::Headphones);
        assert_eq!(d.status, Status::Off("Not connected".into()));
        assert!(matches!(&d.primary, Some((l, Action::Bluetooth { connect: true, .. })) if l == "Connect"));
    }

    #[test]
    fn removable_drive_can_be_ejected() {
        let disk = Disk {
            name: "sda".into(),
            size: 64_000_000_000,
            model: Some("Ultra".into()),
            transport: "usb".into(),
            removable: true,
            parts: vec![Part {
                name: "sda1".into(),
                fs: Some("exfat".into()),
                mounts: vec!["/run/media/u/STICK".into()],
                usage: Some((1, 2)),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut r = usb_raw("4-1", 0x0781, "Ultra", vec![Iface { class: 8, driver: Some("uas".into()), modalias: None }]);
        r.funcs = vec![Func::Disk(disk)];
        let d = &device(&r)[0];
        assert_eq!(d.category, Category::Storage);
        assert_eq!(d.kind, Kind::UsbDrive);
        assert_eq!(d.value, "64 GB");
        assert!(matches!(&d.primary, Some((_, Action::Eject { disk, .. })) if disk == "sda"));
        let parts = d.sections.iter().find(|s| s.title == "Partitions").unwrap();
        assert!(matches!(&parts.rows[0].act, Some((l, Action::Unmount { .. })) if l == "Unmount"));
    }
}
