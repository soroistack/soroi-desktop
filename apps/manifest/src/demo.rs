//! Made-up hardware for screenshots. It goes through the same build step as real scans.

use crate::hw::edid;
use crate::hw::raw::*;
use crate::hw::{Machine, Snapshot, build};

pub struct Demo {
    tick: u32,
}

const ROOT: &str = "/sys/devices/pci0000:00";

fn pci(slot: &str, vendor: &str, name: &str, class: u32, ids: (u16, u16), driver: Option<&str>) -> Raw {
    Raw {
        key: format!("{ROOT}/{slot}"),
        origin: Origin::Pci(Pci {
            slot: slot.into(),
            vendor: ids.0,
            device: ids.1,
            sub_vendor: 0x1028,
            sub_device: 0x0b14,
            class,
            rev: 4,
            vendor_name: Some(vendor.into()),
            device_name: Some(name.into()),
            class_name: None,
            link: None,
        }),
        driver: driver.map(str::to_string),
        module: driver.map(|d| d.replace('-', "_")),
        modalias: Some(format!("pci:v{:08X}d{:08X}", ids.0, ids.1)),
        runtime: Some("active".into()),
        candidates: driver.is_none().then(Vec::new),
        ..Default::default()
    }
}

fn usb(port: &str, parent: &str, vendor: (&str, u16), product: (&str, u16), ifaces: &[(u8, Option<&str>)]) -> Raw {
    Raw {
        key: format!("{ROOT}/0000:00:14.0/usb3/{port}"),
        origin: Origin::Usb(Usb {
            port: port.into(),
            vendor: vendor.1,
            product: product.1,
            vendor_name: Some(vendor.0.into()),
            product_str: Some(product.0.into()),
            speed: Some("480".into()),
            max_power: Some("100mA".into()),
            ifaces: ifaces.iter().map(|(c, d)| Iface { class: *c, driver: d.map(str::to_string), modalias: None }).collect(),
            ..Default::default()
        }),
        parent: Some(parent.into()),
        ..Default::default()
    }
}

fn other(path: &str, subsystem: &str, parent: Option<&str>) -> Raw {
    Raw {
        key: format!("/sys/devices/{path}"),
        origin: Origin::Other { subsystem: subsystem.into(), name: path.rsplit('/').next().unwrap_or(path).into() },
        parent: parent.map(str::to_string),
        ..Default::default()
    }
}

fn input(name: &str, kind: InputKind, node: u32, bus: u16, vendor: Option<&str>) -> Func {
    Func::Input(Input {
        name: name.into(),
        node: Some(format!("event{node}")),
        kind,
        bus,
        vendor: 0x046d,
        product: 0xc548,
        vendor_name: vendor.map(str::to_string),
        uniq: None,
    })
}

fn power(name: &str, kind: PowerKind) -> Power {
    Power {
        name: name.into(),
        kind,
        system: true,
        online: None,
        percent: None,
        status: None,
        watts: None,
        health: None,
        hours: None,
        cycles: None,
        volts: None,
        amps: None,
        technology: None,
        maker: None,
        model: None,
        usb_type: None,
    }
}

fn part(name: &str, size: u64, fs: &str, label: Option<&str>, mount: Option<&str>, used: f64) -> Part {
    Part {
        name: name.into(),
        size,
        fs: Some(fs.into()),
        label: label.map(str::to_string),
        mounts: mount.map(|m| vec![m.to_string()]).unwrap_or_default(),
        swap: false,
        usage: mount.map(|_| ((size as f64 * used) as u64, size)),
    }
}

impl Demo {
    pub fn new() -> Demo {
        Demo { tick: 0 }
    }

    fn raws(&self) -> Vec<Raw> {
        let xhci = format!("{ROOT}/0000:00:14.0");
        let hda = format!("{ROOT}/0000:00:1f.3");
        let mut v = Vec::new();

        let mut gpu = pci("0000:00:02.0", "Intel Corporation", "Raptor Lake-P [Iris Xe Graphics]", 0x030000, (0x8086, 0xa7a1), Some("i915"));
        let out = |name: &str, edid: Option<Vec<u8>>, maker: Option<&str>| Output {
            key: format!("{ROOT}/0000:00:02.0/drm/card1/card1-{name}"),
            name: name.into(),
            connected: edid.is_some(),
            enabled: edid.is_some(),
            modes: if edid.is_some() { vec!["2560x1440".into(), "1920x1080".into(), "1280x720".into()] } else { vec![] },
            edid: edid.and_then(|b| edid::parse(&b)),
            maker_name: maker.map(str::to_string),
        };
        let mut builtin = edid::sample("", "SHP", 2880, 1800);
        builtin[72..90].fill(0);
        gpu.funcs = vec![
            Func::Output(out("eDP-1", Some(builtin), Some("Sharp Corporation"))),
            Func::Output(out("DP-1", Some(edid::sample("DELL U2723QE", "DEL", 2560, 1440)), Some("Dell Inc."))),
            Func::Output(out("DP-2", None, None)),
            Func::Output(out("HDMI-A-1", None, None)),
        ];
        v.push(gpu);

        let mut nvme =
            pci("10000:e1:00.0", "Samsung Electronics Co Ltd", "NVMe SSD Controller PM9A1/PM9A3/980PRO", 0x010802, (0x144d, 0xa80a), Some("nvme"));
        if let Origin::Pci(p) = &mut nvme.origin {
            p.link = Some(("16.0 GT/s PCIe".into(), 4));
        }
        nvme.funcs.push(Func::Disk(Disk {
            name: "nvme0n1".into(),
            size: 1_024_209_543_168,
            model: Some("Samsung SSD 990 PRO 1TB".into()),
            serial: Some("S6Z2NF0W123456".into()),
            firmware: Some("4B2QJXD7".into()),
            transport: "nvme".into(),
            parts: vec![
                part("nvme0n1p1", 1_073_741_824, "vfat", Some("EFI"), Some("/boot"), 0.21),
                part("nvme0n1p2", 1_023_135_801_344, "ext4", None, Some("/"), 0.46),
            ],
            ..Default::default()
        }));
        nvme.temps = vec![("Composite".into(), 41.9), ("Sensor 1".into(), 39.0)];
        v.push(nvme);

        let mut wifi = pci("0000:00:14.3", "Intel Corporation", "Raptor Lake PCH CNVi WiFi", 0x028000, (0x8086, 0x51f1), Some("iwlwifi"));
        wifi.funcs.push(Func::Net(Net {
            iface: "wlp0s20f3".into(),
            mac: Some("a4:6b:b6:12:9e:01".into()),
            state: "up".into(),
            speed: None,
            wireless: true,
        }));
        wifi.radios.push(RadioRaw { idx: 0, kind: "wlan".into(), soft: false, hard: false });
        v.push(wifi);

        let mut audio = pci(
            "0000:00:1f.3",
            "Intel Corporation",
            "Raptor Lake High Definition Audio Controller",
            0x040300,
            (0x8086, 0x51ca),
            Some("snd_hda_intel"),
        );
        audio.funcs.push(Func::Sound(Sound {
            index: 0,
            id: "PCH".into(),
            name: "HDA Intel PCH".into(),
            codecs: vec!["Realtek ALC289".into(), "Intel Raptor Lake HDMI".into()],
            playback: 5,
            capture: 2,
        }));
        v.push(audio);
        v.push(Raw {
            key: "jack:alsa_output.pci-0000_00_1f.3.analog-stereo:Headphones".into(),
            origin: Origin::Jack(Jack {
                port: "Headphones".into(),
                description: "Headphones".into(),
                sink: "alsa_output.pci-0000_00_1f.3.analog-stereo".into(),
                card_slot: None,
                active: true,
            }),
            parent: Some(hda.clone()),
            ..Default::default()
        });

        let mut cam =
            pci("0000:00:05.0", "Intel Corporation", "Raptor Lake Imaging Signal Processor", 0x048000, (0x8086, 0xa75d), Some("intel-ipu6"));
        cam.funcs.push(Func::Video(Video {
            nodes: (0..8).map(|i| format!("video{i}")).collect(),
            names: vec!["Intel IPU6 ISYS Capture 0".into()],
            sensors: vec!["ov02c10".into()],
        }));
        v.push(cam);

        v.push(pci(
            "0000:00:14.0",
            "Intel Corporation",
            "Raptor Lake USB 3.2 Gen 2x1 (10 Gb/s) xHCI Host Controller",
            0x0c0330,
            (0x8086, 0xa71e),
            Some("xhci_hcd"),
        ));
        v.push(pci("0000:00:1f.4", "Intel Corporation", "Raptor Lake SMBus Controller", 0x0c0500, (0x8086, 0x51a3), Some("i801_smbus")));
        v.push(pci(
            "0000:00:00.0",
            "Intel Corporation",
            "Raptor Lake-P 6p+8e cores Host Bridge/DRAM Controller",
            0x060000,
            (0x8086, 0xa706),
            Some("igen6_edac"),
        ));
        v.push(pci("0000:00:08.0", "Intel Corporation", "Raptor Lake Gaussian & Neural-Network Accelerator", 0x088000, (0x8086, 0xa74f), None));
        v.push(pci("0000:00:1f.0", "Intel Corporation", "Raptor Lake LPC/eSPI Controller", 0x060100, (0x8086, 0x519d), None));
        v.push(pci("0000:00:16.0", "Intel Corporation", "Raptor Lake CSME HECI #1", 0x078000, (0x8086, 0x51e0), Some("mei_me")));

        let mut bt = usb("3-10", &xhci, ("Intel Corp.", 0x8087), ("AX211 Bluetooth", 0x0033), &[(0xe0, Some("btusb")), (0xe0, Some("btusb"))]);
        bt.funcs.push(Func::Bluetooth("hci0".into()));
        bt.radios.push(RadioRaw { idx: 1, kind: "bluetooth".into(), soft: false, hard: false });
        let bt_key = bt.key.clone();
        v.push(bt);

        let mut recv = usb(
            "3-3.3",
            &format!("{xhci}/usb3/3-3"),
            ("Logitech, Inc.", 0x046d),
            ("USB Receiver", 0xc548),
            &[(3, Some("usbhid")), (3, Some("usbhid")), (3, Some("usbhid"))],
        );
        let logi = Some("Logitech, Inc.");
        recv.funcs = vec![
            input("Logitech USB Receiver", InputKind::Keyboard, 4, 3, logi),
            input("Logitech USB Receiver Mouse", InputKind::Mouse, 5, 3, logi),
            input("Logitech USB Receiver Consumer Control", InputKind::MediaKeys, 6, 3, logi),
        ];
        let mut mouse_bat = power("hidpp_battery_0", PowerKind::Battery);
        mouse_bat.system = false;
        mouse_bat.percent = Some(85.0);
        mouse_bat.status = Some("Discharging".into());
        mouse_bat.model = Some("MX Master 3S".into());
        recv.funcs.push(Func::Power(mouse_bat));
        v.push(recv);

        let mut hub = usb("3-3", &xhci, ("Realtek Semiconductor Corp.", 0x0bda), ("USB2.1 Hub", 0x5409), &[(9, Some("hub"))]);
        if let Origin::Usb(u) = &mut hub.origin {
            u.class = 9;
        }
        v.push(hub);

        let mut stick = usb("3-3.1", &format!("{xhci}/usb3/3-3"), ("SanDisk Corp.", 0x0781), ("Ultra", 0x5591), &[(8, Some("uas"))]);
        if let Origin::Usb(u) = &mut stick.origin {
            u.speed = Some("5000".into());
            u.max_power = Some("896mA".into());
        }
        stick.funcs.push(Func::Disk(Disk {
            name: "sda".into(),
            size: 64_023_257_088,
            model: Some("SanDisk Ultra".into()),
            transport: "usb".into(),
            removable: true,
            parts: vec![part("sda1", 64_022_208_512, "exfat", Some("STICK"), Some("/run/media/you/STICK"), 0.31)],
            ..Default::default()
        }));
        v.push(stick);

        let mut fp = usb("3-9", &xhci, ("Shenzhen Goodix Technology Co.,Ltd.", 0x27c6), ("Goodix USB2.0 MISC", 0x63bc), &[(0xff, None)]);
        fp.candidates = Some(Vec::new());
        v.push(fp);

        let bt_dev = |addr: &str, name: &str, icon: &str, connected: bool, battery: Option<u8>| Raw {
            key: format!("bluetooth:{addr}"),
            origin: Origin::Bluetooth(BtDev {
                address: addr.into(),
                name: name.into(),
                icon: icon.into(),
                connected,
                battery,
                adapter: "hci0".into(),
            }),
            parent: Some(bt_key.clone()),
            ..Default::default()
        };
        v.push(bt_dev("38:8F:30:E8:39:11", "Galaxy Buds2", "audio-headset", true, Some(80)));
        v.push(bt_dev("60:AB:D2:B1:C4:35", "Bose QC35 II", "audio-headphones", false, None));
        let mut keys = bt_dev("D4:3A:2C:11:7E:02", "MX Keys", "input-keyboard", true, Some(64));
        keys.funcs.push(input("MX Keys Keyboard", InputKind::Keyboard, 27, 5, None));
        v.push(keys);

        let mut pad =
            other("pci0000:00/0000:00:15.1/i2c_designware.1/i2c-1/i2c-VEN_04F3:00/0018:04F3:31D1.000A", "hid", Some(&format!("{ROOT}/0000:00:15.1")));
        pad.funcs = vec![
            input("VEN_04F3:00 04F3:31D1 Touchpad", InputKind::Touchpad, 17, 0x18, Some("Elan Microelectronics Corp.")),
            input("VEN_04F3:00 04F3:31D1 Mouse", InputKind::Mouse, 16, 0x18, Some("Elan Microelectronics Corp.")),
        ];
        pad.driver = Some("hid-multitouch".into());
        v.push(pad);
        v.push(pci(
            "0000:00:15.1",
            "Intel Corporation",
            "Raptor Lake Serial IO I2C Host Controller #1",
            0x0c8000,
            (0x8086, 0x51e9),
            Some("intel-lpss"),
        ));

        let mut kbd = other("platform/i8042/serio0", "serio", None);
        kbd.funcs.push(input("AT Translated Set 2 keyboard", InputKind::Keyboard, 2, 0x11, None));
        kbd.driver = Some("atkbd".into());
        v.push(kbd);
        let mut lid = other("platform/PNP0C0D:00", "acpi", None);
        lid.funcs.push(input("Lid Switch", InputKind::Switch, 0, 0x19, None));
        v.push(lid);
        let mut btn = other("platform/PNP0C0C:00", "acpi", None);
        btn.funcs.push(input("Power Button", InputKind::Buttons, 1, 0x19, None));
        v.push(btn);

        let mut bat = other("LNXSYSTM:00/LNXSYBUS:00/PNP0C0A:00", "acpi", None);
        let mut b = power("BAT0", PowerKind::Battery);
        let charge = 78.0 - (self.tick % 40) as f32 * 0.05;
        b.percent = Some(charge);
        b.status = Some("Discharging".into());
        b.watts = Some(6.8 + (self.tick % 7) as f32 * 0.3);
        b.health = Some(0.87);
        b.hours = Some(4.6);
        b.cycles = Some(214);
        b.technology = Some("Li-poly".into());
        b.maker = Some("SMP".into());
        b.model = Some("DELL J7H5M24".into());
        bat.funcs.push(Func::Power(b));
        v.push(bat);
        let mut ac = other("platform/ACPI0003:00", "platform", None);
        let mut a = power("AC", PowerKind::Mains);
        a.online = Some(false);
        ac.funcs.push(Func::Power(a));
        v.push(ac);
        v
    }

    pub fn sample(&mut self) -> Snapshot {
        let t = self.tick as f32;
        self.tick += 1;
        let load = 0.2 + 0.1 * (t * 0.09).sin() + 0.05 * (t * 0.31).sin();
        let cpu = Cpu {
            model: "13th Gen Intel(R) Core(TM) i7-1360P".into(),
            vendor: "GenuineIntel".into(),
            threads: 16,
            cores: 12,
            hybrid: Some((4, 8)),
            mhz: 1850.0 + 600.0 * (t * 0.45).sin().abs(),
            max_mhz: 5000.0,
            caches: vec![("L1d".into(), 48 * 1024), ("L1i".into(), 32 * 1024), ("L2".into(), 1280 * 1024), ("L3".into(), 18 * 1024 * 1024)],
            virt: Some("Intel VT-x".into()),
            microcode: Some("0x4121".into()),
            scaling: Some("intel_pstate, powersave".into()),
            temp: Some(52.0 + 6.0 * (t * 0.3).sin()),
            load,
        };
        let raws = self.raws();
        Snapshot {
            devices: build::devices(&raws, &cpu),
            machine: Machine { vendor: "Dell Inc.".into(), model: "XPS 13 9340".into(), kernel: "6.12.4-arch1-1".into(), hostname: "atlas".into() },
            system_theme: None,
        }
    }
}
