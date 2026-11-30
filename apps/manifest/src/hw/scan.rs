//! Reads every device from sysfs. Interfaces (network, disks, inputs, sound cards, outputs) attach to the
//! physical device that owns them, so each piece of hardware shows once.

use std::collections::{BTreeMap, HashMap};
use std::ffi::CString;
use std::path::{Path, PathBuf};

use super::edid;
use super::ids::Ids;
use super::peripherals;
use super::raw::*;
use super::sysfs::{self, hex, link_name, num, read};

/// Buses whose devices are their own rows. A platform node directly under a PCI device is part of it.
const BUSES: [&str; 11] = ["hid", "serio", "i2c", "spi", "mmc", "sdio", "scsi", "platform", "acpi", "pnp", "wmi"];

pub struct Scanner {
    ids: Ids,
    /// `modprobe -R` answers by modalias. They never change while the kernel runs.
    candidates: HashMap<String, Option<Vec<String>>>,
}

impl Scanner {
    pub fn new() -> Scanner {
        Scanner { ids: Ids::load(), candidates: HashMap::new() }
    }

    pub fn scan(&mut self) -> Vec<Raw> {
        let mut raws: BTreeMap<PathBuf, Raw> = BTreeMap::new();
        self.pci(&mut raws);
        self.usb(&mut raws);
        for d in peripherals::bluetooth() {
            let key = format!("bluetooth:{}", d.address);
            raws.insert(PathBuf::from(&key), Raw { key, origin: Origin::Bluetooth(d), ..Default::default() });
        }
        let mounts = mounts();
        let swaps = swaps();

        for (name, path) in sysfs::class("net") {
            if path.join("device").exists() {
                attach(&mut raws, &path, Func::Net(net(&name, &path)));
            }
        }
        for (name, path) in sysfs::class("block") {
            if path.join("device").exists() && !path.join("partition").exists() {
                attach(&mut raws, &path, Func::Disk(disk(&name, &path, &mounts, &swaps)));
            }
        }
        let cards = std::fs::read_to_string("/proc/asound/cards").unwrap_or_default();
        for (name, path) in sysfs::class("sound") {
            if let Some(idx) = name.strip_prefix("card").and_then(|n| n.parse().ok()) {
                attach(&mut raws, &path, Func::Sound(sound(idx, &path, &cards)));
            }
        }
        for (path, input) in self.inputs() {
            // A Bluetooth keyboard or mouse joins its BlueZ row, found by its address.
            let bt = input.uniq.as_ref().filter(|_| input.bus == 0x05).map(|u| PathBuf::from(format!("bluetooth:{}", u.to_uppercase())));
            match bt.and_then(|k| raws.get_mut(&k)) {
                Some(r) => r.funcs.push(Func::Input(input)),
                None => attach(&mut raws, &path, Func::Input(input)),
            }
        }
        let mut adapters: HashMap<String, String> = HashMap::new();
        for (name, path) in sysfs::class("bluetooth") {
            if let Some(o) = owner(&mut raws, &path) {
                adapters.insert(name.clone(), o.to_string_lossy().into_owned());
                if let Some(r) = raws.get_mut(&o) {
                    r.funcs.push(Func::Bluetooth(name));
                }
            }
        }
        for r in raws.values_mut() {
            if let Origin::Bluetooth(d) = &r.origin {
                r.parent = adapters.get(&d.adapter).cloned();
            }
        }
        for j in peripherals::jacks() {
            let key = format!("jack:{}:{}", j.sink, j.port);
            let parent = j.card_slot.as_deref().and_then(|slot| {
                raws.values().find(|r| match &r.origin {
                    Origin::Pci(p) => p.slot == slot,
                    Origin::Usb(u) => slot.strip_prefix("usb:").is_some_and(|port| u.port.ends_with(&format!("-{port}"))),
                    _ => false,
                })
            });
            let parent = parent.map(|r| r.key.clone());
            raws.insert(PathBuf::from(&key), Raw { key, origin: Origin::Jack(j), parent, ..Default::default() });
        }
        self.video(&mut raws);
        self.outputs(&mut raws);
        for (_, path) in sysfs::class("power_supply") {
            if let Some(p) = power(&path) {
                attach(&mut raws, &path, Func::Power(p));
            }
        }
        for (name, path) in sysfs::class("rfkill") {
            let (Some(idx), Some(kind)) = (name.strip_prefix("rfkill").and_then(|n| n.parse().ok()), read(path.join("type"))) else {
                continue;
            };
            let radio = RadioRaw { idx, kind, soft: num(path.join("soft")) == Some(1), hard: num(path.join("hard")) == Some(1) };
            if let Some(o) = owner_of(&raws, &path, true)
                && let Some(r) = raws.get_mut(&o)
            {
                r.radios.push(radio);
            }
        }
        for (_, path) in sysfs::class("hwmon") {
            if let Some(o) = owner_of(&raws, &path, true) {
                let t = temps(&path);
                if let Some(r) = raws.get_mut(&o) {
                    r.temps.extend(t);
                }
            }
        }

        let keys: Vec<PathBuf> = raws.keys().cloned().collect();
        for (path, r) in raws.iter_mut() {
            let mut p = path.clone();
            while p.pop() && p.starts_with("/sys/devices") {
                if keys.binary_search(&p).is_ok() {
                    r.parent = Some(p.to_string_lossy().into_owned());
                    break;
                }
            }
            if r.driver.is_none() || matches!(&r.origin, Origin::Usb(u) if u.ifaces.iter().any(|i| i.driver.is_none())) {
                let alias = match &r.origin {
                    Origin::Usb(u) => u.ifaces.iter().find(|i| i.driver.is_none()).and_then(|i| i.modalias.clone()),
                    _ => r.modalias.clone(),
                };
                if let Some(a) = alias {
                    let c = self.candidates.entry(a.clone()).or_insert_with(|| modprobe_alias(&a));
                    r.candidates = c.clone();
                }
            }
        }
        raws.into_values().collect()
    }

    fn pci(&self, raws: &mut BTreeMap<PathBuf, Raw>) {
        let Ok(dir) = std::fs::read_dir("/sys/bus/pci/devices") else {
            return;
        };
        for e in dir.flatten() {
            let Ok(path) = std::fs::canonicalize(e.path()) else {
                continue;
            };
            let h = |f: &str| hex(path.join(f)).unwrap_or(0);
            let (vendor, device, class) = (h("vendor") as u16, h("device") as u16, h("class"));
            let link = match (read(path.join("current_link_speed")), num::<u32>(path.join("current_link_width"))) {
                (Some(s), Some(w)) if w > 0 && !s.contains("Unknown") => Some((s, w)),
                _ => None,
            };
            let pci = Pci {
                slot: sysfs::name(&path),
                vendor,
                device,
                sub_vendor: h("subsystem_vendor") as u16,
                sub_device: h("subsystem_device") as u16,
                class,
                rev: h("revision") as u8,
                vendor_name: self.ids.pci.vendor(vendor).map(str::to_string),
                device_name: self.ids.pci.device(vendor, device).map(str::to_string),
                class_name: self.ids.pci.class((class >> 16) as u8, (class >> 8) as u8).map(str::to_string),
                link,
            };
            raws.insert(path.clone(), base(&path, Origin::Pci(pci)));
        }
    }

    fn usb(&self, raws: &mut BTreeMap<PathBuf, Raw>) {
        let Ok(dir) = std::fs::read_dir("/sys/bus/usb/devices") else {
            return;
        };
        for e in dir.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            // Root hubs (usb1) are part of their controller. Names with a colon are interfaces.
            if name.contains(':') || name.starts_with("usb") {
                continue;
            }
            let Ok(path) = std::fs::canonicalize(e.path()) else {
                continue;
            };
            let h = |f: &str| hex(path.join(f)).unwrap_or(0);
            let (vendor, product, class) = (h("idVendor") as u16, h("idProduct") as u16, h("bDeviceClass") as u8);
            let mut ifaces: Vec<(String, Iface)> = std::fs::read_dir(&path)
                .into_iter()
                .flatten()
                .flatten()
                .filter(|i| i.file_name().to_string_lossy().starts_with(&format!("{name}:")))
                .map(|i| {
                    let p = i.path();
                    let iface = Iface {
                        class: hex(p.join("bInterfaceClass")).unwrap_or(0) as u8,
                        driver: link_name(p.join("driver")),
                        modalias: read(p.join("modalias")),
                    };
                    (i.file_name().to_string_lossy().into_owned(), iface)
                })
                .collect();
            ifaces.sort_by(|a, b| sysfs::natural(&a.0, &b.0));
            let class_of = if class == 0 { ifaces.first().map_or(0, |i| i.1.class) } else { class };
            let usb = Usb {
                port: name.clone(),
                vendor,
                product,
                class,
                manufacturer: read(path.join("manufacturer")),
                product_str: read(path.join("product")),
                vendor_name: self.ids.usb.vendor(vendor).map(str::to_string),
                product_name: self.ids.usb.device(vendor, product).map(str::to_string),
                class_name: self.ids.usb.base_class(class_of).map(str::to_string),
                serial: read(path.join("serial")),
                speed: read(path.join("speed")),
                max_power: read(path.join("bMaxPower")),
                ifaces: ifaces.into_iter().map(|(_, i)| i).collect(),
            };
            let mut raw = base(&path, Origin::Usb(usb));
            // Every USB device binds the generic "usb" driver. The interfaces carry the real ones.
            raw.driver = None;
            raws.insert(path, raw);
        }
    }

    fn inputs(&self) -> Vec<(PathBuf, Input)> {
        let text = std::fs::read_to_string("/proc/bus/input/devices").unwrap_or_default();
        let mut out = Vec::new();
        for block in text.split("\n\n") {
            let mut f: HashMap<&str, String> = HashMap::new();
            let mut bits: HashMap<&str, String> = HashMap::new();
            for line in block.lines() {
                let Some((tag, rest)) = line.split_once(": ") else {
                    continue;
                };
                if tag == "B" {
                    if let Some((k, v)) = rest.split_once('=') {
                        bits.insert(k, v.to_string());
                    }
                } else {
                    f.insert(tag, rest.to_string());
                }
            }
            let Some(sys) = f.get("S").and_then(|s| s.strip_prefix("Sysfs=")) else {
                continue;
            };
            let id = f.get("I").cloned().unwrap_or_default();
            let field = |k: &str| id.split_whitespace().find_map(|p| p.strip_prefix(k)).and_then(|v| u16::from_str_radix(v, 16).ok()).unwrap_or(0);
            let (bus, vendor, product) = (field("Bus="), field("Vendor="), field("Product="));
            let uniq = f.get("U").and_then(|u| u.strip_prefix("Uniq=")).map(str::to_string).filter(|u| !u.is_empty());
            // Virtual inputs come from programs. Bluetooth keyboards and mice are virtual too, through uhid.
            if sys.starts_with("/devices/virtual") && bus != 0x05 {
                continue;
            }
            let name = f.get("N").map(|n| n.trim_start_matches("Name=").trim_matches('"').to_string()).unwrap_or_default();
            let handlers = f.get("H").map(|h| h.trim_start_matches("Handlers=").to_string()).unwrap_or_default();
            let kind = classify(&name, &handlers, &bits);
            let node = handlers.split_whitespace().find(|h| h.starts_with("event")).map(str::to_string);
            let vendor_name = (vendor != 0 && matches!(bus, 0x03 | 0x05 | 0x18)).then(|| self.ids.usb.vendor(vendor).map(str::to_string)).flatten();
            out.push((PathBuf::from(format!("/sys{sys}")), Input { name, node, kind, bus, vendor, product, vendor_name, uniq }));
        }
        out
    }

    fn video(&self, raws: &mut BTreeMap<PathBuf, Raw>) {
        let mut by_owner: BTreeMap<PathBuf, Video> = BTreeMap::new();
        for (node, path) in sysfs::class("video4linux") {
            let Some(o) = owner(raws, &path) else {
                continue;
            };
            let v = by_owner.entry(o).or_default();
            let name = read(path.join("name")).unwrap_or_default();
            if node.starts_with("video") {
                v.nodes.push(node);
                if !v.names.contains(&name) {
                    v.names.push(name);
                }
            } else if let Some(first) = name.split_whitespace().next()
                && first.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
                && first.chars().any(|c| c.is_ascii_digit())
            {
                // Camera sensors have chip names like "ov01a10". Bridges and receivers do not.
                v.sensors.push(first.to_string());
            }
        }
        for (o, v) in by_owner {
            if let Some(r) = raws.get_mut(&o)
                && !v.nodes.is_empty()
            {
                r.funcs.push(Func::Video(v));
            }
        }
    }

    fn outputs(&self, raws: &mut BTreeMap<PathBuf, Raw>) {
        for (name, path) in sysfs::class("drm") {
            let Some((card, conn)) = name.split_once('-') else {
                continue;
            };
            if !card.starts_with("card") || conn.starts_with("Writeback") || conn.starts_with("Virtual") {
                continue;
            }
            let edid = std::fs::read(path.join("edid")).ok().and_then(|b| edid::parse(&b));
            let mut modes: Vec<String> = Vec::new();
            for m in std::fs::read_to_string(path.join("modes")).unwrap_or_default().lines() {
                if !modes.iter().any(|x| x == m) {
                    modes.push(m.to_string());
                }
            }
            let maker_name = edid.as_ref().and_then(|e| self.ids.pnp.get(&e.maker).cloned());
            let out = Output {
                key: path.to_string_lossy().into_owned(),
                name: conn.to_string(),
                connected: read(path.join("status")).as_deref() == Some("connected"),
                enabled: read(path.join("enabled")).as_deref() == Some("enabled"),
                modes,
                edid,
                maker_name,
            };
            attach(raws, &path, Func::Output(out));
        }
    }
}

fn base(path: &Path, origin: Origin) -> Raw {
    Raw {
        key: path.to_string_lossy().into_owned(),
        origin,
        driver: link_name(path.join("driver")),
        module: link_name(path.join("driver/module")),
        modalias: read(path.join("modalias")),
        runtime: read(path.join("power/runtime_status")),
        ..Default::default()
    }
}

fn attach(raws: &mut BTreeMap<PathBuf, Raw>, path: &Path, f: Func) {
    if let Some(o) = owner(raws, path)
        && let Some(r) = raws.get_mut(&o)
    {
        r.funcs.push(f);
    }
}

/// Finds the device that owns an interface, and makes a row for a device on another bus when none exists.
fn owner(raws: &mut BTreeMap<PathBuf, Raw>, start: &Path) -> Option<PathBuf> {
    if let Some(o) = owner_of(raws, start, false) {
        return Some(o);
    }
    let (p, sub) = first_bus(start)?;
    if !raws.contains_key(&p) {
        let name = sysfs::name(&p);
        raws.insert(p.clone(), base(&p, Origin::Other { subsystem: sub, name }));
    }
    Some(p)
}

/// Walks up from `start` to a known device. A HID, PS/2, I2C or SCSI node on the way means the interface
/// belongs to that node, not to the PCI controller above it. `hw_only` stops at PCI and USB devices.
fn owner_of(raws: &BTreeMap<PathBuf, Raw>, start: &Path, hw_only: bool) -> Option<PathBuf> {
    let mut other: Option<String> = None;
    let mut p = start.to_path_buf();
    while p.starts_with("/sys/devices") && p.components().count() > 3 {
        if let Some(r) = raws.get(&p) {
            return match (&r.origin, &other) {
                (Origin::Usb(_), _) => Some(p),
                (Origin::Pci(_), Some(sub)) if sub != "platform" => None,
                (Origin::Pci(_), _) => Some(p),
                _ if hw_only => None,
                _ => Some(p),
            };
        }
        if other.is_none()
            && let Some(sub) = sysfs::subsystem(&p)
            && BUSES.contains(&sub.as_str())
        {
            other = Some(sub);
        }
        p.pop();
    }
    None
}

fn first_bus(start: &Path) -> Option<(PathBuf, String)> {
    let mut p = start.to_path_buf();
    while p.starts_with("/sys/devices") && p.components().count() > 3 {
        if let Some(sub) = sysfs::subsystem(&p)
            && BUSES.contains(&sub.as_str())
        {
            return Some((p, sub));
        }
        p.pop();
    }
    None
}

fn net(name: &str, path: &Path) -> Net {
    let state = read(path.join("operstate")).unwrap_or_default();
    let speed = (state == "up").then(|| num::<i64>(path.join("speed"))).flatten().filter(|s| *s > 0).map(|s| s as u32);
    Net {
        iface: name.to_string(),
        mac: read(path.join("address")).filter(|m| m != "00:00:00:00:00:00"),
        state,
        speed,
        wireless: path.join("wireless").exists() || path.join("phy80211").exists(),
    }
}

/// Mount points by "major:minor".
fn mounts() -> HashMap<String, Vec<String>> {
    let mut m: HashMap<String, Vec<String>> = HashMap::new();
    for line in std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default().lines() {
        let f: Vec<&str> = line.split(' ').collect();
        if f.len() > 4 {
            let point = f[4].replace("\\040", " ");
            let v = m.entry(f[2].to_string()).or_default();
            if !v.contains(&point) {
                v.push(point);
            }
        }
    }
    m
}

fn swaps() -> Vec<String> {
    std::fs::read_to_string("/proc/swaps")
        .unwrap_or_default()
        .lines()
        .skip(1)
        .filter_map(|l| l.split_whitespace().next()?.strip_prefix("/dev/").map(str::to_string))
        .collect()
}

fn disk(name: &str, path: &Path, mounts: &HashMap<String, Vec<String>>, swaps: &[String]) -> Disk {
    let dev = read(path.join("dev")).unwrap_or_default();
    let props = sysfs::udev_props('b', &dev);
    let prop = |k: &str| props.get(k).map(|v| v.replace('_', " ").trim().to_string()).filter(|v| !v.is_empty());
    let transport = if name.starts_with("nvme") {
        "nvme".to_string()
    } else if name.starts_with("mmcblk") {
        "mmc".to_string()
    } else {
        props.get("ID_BUS").cloned().unwrap_or_else(|| "scsi".into())
    };
    let part = |pname: &str, ppath: &Path, pprops: &HashMap<String, String>| {
        let pdev = read(ppath.join("dev")).unwrap_or_default();
        let pmounts = mounts.get(&pdev).cloned().unwrap_or_default();
        Part {
            name: pname.to_string(),
            size: num::<u64>(ppath.join("size")).unwrap_or(0) * 512,
            fs: pprops.get("ID_FS_TYPE").cloned(),
            label: pprops.get("ID_FS_LABEL").cloned(),
            usage: pmounts.first().and_then(|m| usage(m)),
            mounts: pmounts,
            swap: swaps.iter().any(|s| s == pname),
        }
    };
    let mut parts: Vec<Part> = std::fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().join("partition").exists())
        .map(|e| {
            let pname = e.file_name().to_string_lossy().into_owned();
            let pdev = read(e.path().join("dev")).unwrap_or_default();
            part(&pname, &e.path(), &sysfs::udev_props('b', &pdev))
        })
        .collect();
    parts.sort_by(|a, b| sysfs::natural(&a.name, &b.name));
    // A stick formatted without a partition table has its filesystem on the disk itself.
    if parts.is_empty() && props.contains_key("ID_FS_TYPE") {
        parts.push(part(name, path, &props));
    }
    Disk {
        name: name.to_string(),
        size: num::<u64>(path.join("size")).unwrap_or(0) * 512,
        model: read(path.join("device/model")).or_else(|| prop("ID_MODEL")).or_else(|| read(path.join("device/name"))),
        serial: prop("ID_SERIAL_SHORT").or_else(|| read(path.join("device/serial"))),
        firmware: read(path.join("device/firmware_rev")).or_else(|| read(path.join("device/rev"))).or_else(|| prop("ID_REVISION")),
        removable: num(path.join("removable")) == Some(1),
        rotational: num(path.join("queue/rotational")) == Some(1),
        read_only: num(path.join("ro")) == Some(1),
        transport,
        parts,
    }
}

/// Used bytes and size of a mounted filesystem.
fn usage(mount: &str) -> Option<(u64, u64)> {
    let c = CString::new(mount).ok()?;
    // SAFETY: statvfs fills the zeroed struct and reads a valid C string.
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
        return None;
    }
    let f = s.f_frsize as u64;
    let total = s.f_blocks as u64 * f;
    (total > 0).then(|| ((s.f_blocks as u64 - s.f_bfree as u64) * f, total))
}

fn sound(index: u32, path: &Path, cards: &str) -> Sound {
    let head = format!("{index} [");
    let name = cards
        .lines()
        .find(|l| l.trim_start().starts_with(&head))
        .and_then(|l| l.split_once(" - "))
        .map(|(_, n)| n.trim().to_string())
        .unwrap_or_default();
    let proc = PathBuf::from(format!("/proc/asound/card{index}"));
    let mut codecs = Vec::new();
    let (mut playback, mut capture) = (0, 0);
    let mut entries: Vec<String> =
        std::fs::read_dir(&proc).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    entries.sort();
    for n in entries {
        if n.starts_with("codec#") {
            let first = std::fs::read_to_string(proc.join(&n)).unwrap_or_default();
            if let Some(c) = first.lines().next().and_then(|l| l.strip_prefix("Codec: ")) {
                codecs.push(c.trim().to_string());
            }
        } else if n.starts_with("pcm") {
            if n.ends_with('p') {
                playback += 1;
            } else if n.ends_with('c') {
                capture += 1;
            }
        }
    }
    Sound { index, id: read(path.join("id")).unwrap_or_default(), name, codecs, playback, capture }
}

fn has_bit(bitmap: Option<&String>, bit: usize) -> bool {
    let Some(b) = bitmap else { return false };
    let words: Vec<&str> = b.split_whitespace().collect();
    let Some(w) = words.len().checked_sub(1 + bit / 64).and_then(|i| words.get(i)) else {
        return false;
    };
    u64::from_str_radix(w, 16).is_ok_and(|v| v & (1 << (bit % 64)) != 0)
}

pub fn classify(name: &str, handlers: &str, bits: &HashMap<&str, String>) -> InputKind {
    let lower = name.to_lowercase();
    let h: Vec<&str> = handlers.split_whitespace().collect();
    if h.iter().any(|x| x.starts_with("js")) {
        InputKind::Gamepad
    } else if lower.contains("touchpad") || lower.contains("trackpad") {
        InputKind::Touchpad
    } else if lower.contains(" pen") || lower.contains("stylus") {
        InputKind::Pen
    } else if h.iter().any(|x| x.starts_with("mouse")) {
        InputKind::Mouse
    } else if [16, 30, 44, 57].iter().all(|&k| has_bit(bits.get("KEY"), k)) {
        // Q, A, Z and space: a real keyboard, not a few hotkeys.
        InputKind::Keyboard
    } else if has_bit(bits.get("EV"), 5) {
        InputKind::Switch
    } else if lower.contains("consumer control") {
        InputKind::MediaKeys
    } else {
        InputKind::Buttons
    }
}

fn power(path: &Path) -> Option<Power> {
    let u = sysfs::keyvals(&std::fs::read_to_string(path.join("uevent")).ok()?, "POWER_SUPPLY_");
    let get = |k: &str| u.get(k).cloned();
    let f = |k: &str| u.get(k).and_then(|v| v.parse::<f64>().ok());
    let kind = match get("TYPE")?.as_str() {
        "Battery" => PowerKind::Battery,
        "Mains" => PowerKind::Mains,
        "USB" => PowerKind::Usb,
        _ => return None,
    };
    let volts = f("VOLTAGE_NOW").map(|v| v / 1e6);
    let amps = f("CURRENT_NOW").map(|a| a / 1e6);
    let watts = f("POWER_NOW").map(|p| p / 1e6).or_else(|| Some(volts? * amps?)).filter(|w| *w > 0.05);
    let status = get("STATUS");
    let (now, full, design, rate) = match (f("ENERGY_NOW"), f("CHARGE_NOW")) {
        (Some(e), _) => (Some(e), f("ENERGY_FULL"), f("ENERGY_FULL_DESIGN"), f("POWER_NOW")),
        (None, Some(c)) => (Some(c), f("CHARGE_FULL"), f("CHARGE_FULL_DESIGN"), f("CURRENT_NOW")),
        _ => (None, None, None, None),
    };
    let hours = match (status.as_deref(), now, full, rate) {
        (Some("Discharging"), Some(n), _, Some(r)) if r > 0.0 => Some(n / r),
        (Some("Charging"), Some(n), Some(fu), Some(r)) if r > 0.0 => Some((fu - n).max(0.0) / r),
        _ => None,
    };
    let health = match (full, design) {
        (Some(fu), Some(d)) if d > 0.0 => Some((fu / d).min(1.0) as f32),
        _ => None,
    };
    let usb_type =
        get("USB_TYPE").map(|t| t.split_whitespace().find_map(|w| w.strip_prefix('[')?.strip_suffix(']').map(str::to_string)).unwrap_or(t));
    Some(Power {
        name: get("NAME").unwrap_or_else(|| sysfs::name(path)),
        kind,
        system: get("SCOPE").as_deref() != Some("Device"),
        online: get("ONLINE").map(|o| o == "1"),
        percent: f("CAPACITY").map(|c| c as f32),
        status,
        watts: watts.map(|w| w as f32),
        health,
        hours: hours.map(|h| h as f32),
        cycles: u.get("CYCLE_COUNT").and_then(|c| c.parse().ok()).filter(|c| *c > 0),
        volts: volts.map(|v| v as f32),
        amps: amps.or(f("CURRENT_MAX").map(|a| a / 1e6)).map(|a| a as f32),
        technology: get("TECHNOLOGY").filter(|t| t != "Unknown"),
        maker: get("MANUFACTURER"),
        model: get("MODEL_NAME"),
        usb_type,
    })
}

fn temps(path: &Path) -> Vec<(String, f32)> {
    let mut v = Vec::new();
    for i in 1..=8 {
        let Some(milli) = num::<f32>(path.join(format!("temp{i}_input"))) else {
            continue;
        };
        let label = read(path.join(format!("temp{i}_label"))).unwrap_or_else(|| "Temperature".into());
        v.push((label, milli / 1000.0));
    }
    v.truncate(3);
    v
}

/// Kernel modules that would bind this device. None when the module folder of the running kernel is gone,
/// which happens after a kernel upgrade without a reboot.
fn modprobe_alias(alias: &str) -> Option<Vec<String>> {
    let release = read("/proc/sys/kernel/osrelease")?;
    if !Path::new("/lib/modules").join(&release).join("modules.alias").exists() {
        return None;
    }
    let out = std::process::Command::new("modprobe").args(["-R", alias]).stderr(std::process::Stdio::null()).output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bits(pairs: &[(&'static str, &str)]) -> HashMap<&'static str, String> {
        pairs.iter().map(|(k, v)| (*k, v.to_string())).collect()
    }

    #[test]
    fn classifies_inputs() {
        let kbd = bits(&[("EV", "120013"), ("KEY", "402000000 3803078f800d001 feffffdfffefffff fffffffffffffffe")]);
        assert_eq!(classify("AT Translated Set 2 keyboard", "sysrq kbd leds event2", &kbd), InputKind::Keyboard);
        assert_eq!(classify("Logitech USB Receiver Mouse", "event5 mouse0", &bits(&[])), InputKind::Mouse);
        assert_eq!(classify("VEN_04F3:00 04F3:31D1 Touchpad", "event17 mouse3", &bits(&[])), InputKind::Touchpad);
        assert_eq!(classify("Lid Switch", "event0", &bits(&[("EV", "21")])), InputKind::Switch);
        assert_eq!(classify("Power Button", "kbd event1", &bits(&[("EV", "3"), ("KEY", "10000000000000 0")])), InputKind::Buttons);
        assert_eq!(classify("Logitech USB Receiver Consumer Control", "kbd event6", &bits(&[("EV", "1f")])), InputKind::MediaKeys);
        assert_eq!(classify("Xbox Wireless Controller", "event20 js0", &bits(&[])), InputKind::Gamepad);
    }

    #[test]
    fn bitmap_words_count_from_the_right() {
        let b = Some("1 0".to_string());
        assert!(has_bit(b.as_ref(), 64));
        assert!(!has_bit(b.as_ref(), 0));
        assert!(!has_bit(b.as_ref(), 200));
    }
}
