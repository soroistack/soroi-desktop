//! What the scan reads from sysfs, before it becomes list rows. The demo builds these by hand.

use super::edid::Edid;

#[derive(Clone, Debug, Default)]
pub struct Raw {
    /// The sysfs path. It is the device key too.
    pub key: String,
    pub origin: Origin,
    pub driver: Option<String>,
    pub module: Option<String>,
    pub modalias: Option<String>,
    /// Kernel modules that match the modalias, read only for devices without a driver.
    pub candidates: Option<Vec<String>>,
    /// "active" or "suspended", from runtime power management.
    pub runtime: Option<String>,
    pub funcs: Vec<Func>,
    pub radios: Vec<RadioRaw>,
    /// Sensor label and degrees Celsius.
    pub temps: Vec<(String, f32)>,
    /// The key of the device this one hangs off, filled in by the scan.
    pub parent: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub enum Origin {
    Pci(Pci),
    Usb(Usb),
    /// A device on another bus: I2C HID, PS/2, ACPI, platform. `subsystem` names the bus.
    Other {
        subsystem: String,
        name: String,
    },
    /// A paired Bluetooth device, from BlueZ.
    Bluetooth(BtDev),
    /// Headphones or speakers in an audio jack, from PipeWire or PulseAudio.
    Jack(Jack),
    #[default]
    None,
}

#[derive(Clone, Debug, Default)]
pub struct BtDev {
    pub address: String,
    pub name: String,
    /// The BlueZ icon name, like "audio-headset" or "input-mouse".
    pub icon: String,
    pub connected: bool,
    pub battery: Option<u8>,
    /// The adapter, like "hci0".
    pub adapter: String,
}

#[derive(Clone, Debug, Default)]
pub struct Jack {
    /// "Headphones", "Headset" or "Line out".
    pub port: String,
    pub description: String,
    pub sink: String,
    /// The PCI or USB slot of the sound card, like "0000:00:1f.3".
    pub card_slot: Option<String>,
    pub active: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Pci {
    pub slot: String,
    pub vendor: u16,
    pub device: u16,
    pub sub_vendor: u16,
    pub sub_device: u16,
    pub class: u32,
    pub rev: u8,
    pub vendor_name: Option<String>,
    pub device_name: Option<String>,
    pub class_name: Option<String>,
    /// "16.0 GT/s PCIe" and the lane count.
    pub link: Option<(String, u32)>,
}

#[derive(Clone, Debug, Default)]
pub struct Usb {
    pub port: String,
    pub vendor: u16,
    pub product: u16,
    pub class: u8,
    pub manufacturer: Option<String>,
    pub product_str: Option<String>,
    pub vendor_name: Option<String>,
    pub product_name: Option<String>,
    pub class_name: Option<String>,
    pub serial: Option<String>,
    /// Mb/s, like "480" or "5000".
    pub speed: Option<String>,
    pub max_power: Option<String>,
    pub ifaces: Vec<Iface>,
}

#[derive(Clone, Debug, Default)]
pub struct Iface {
    pub class: u8,
    pub driver: Option<String>,
    pub modalias: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Func {
    Net(Net),
    Disk(Disk),
    Sound(Sound),
    Input(Input),
    Bluetooth(String),
    Video(Video),
    Output(Output),
    Power(Power),
}

#[derive(Clone, Debug, Default)]
pub struct Net {
    pub iface: String,
    pub mac: Option<String>,
    pub state: String,
    pub speed: Option<u32>,
    pub wireless: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Disk {
    pub name: String,
    pub size: u64,
    pub model: Option<String>,
    pub serial: Option<String>,
    pub firmware: Option<String>,
    pub removable: bool,
    pub rotational: bool,
    pub read_only: bool,
    /// "nvme", "ata", "usb", "mmc" or "scsi".
    pub transport: String,
    pub parts: Vec<Part>,
}

#[derive(Clone, Debug, Default)]
pub struct Part {
    pub name: String,
    pub size: u64,
    pub fs: Option<String>,
    pub label: Option<String>,
    pub mounts: Vec<String>,
    pub swap: bool,
    /// Bytes used and the filesystem size, for mounted filesystems.
    pub usage: Option<(u64, u64)>,
}

#[derive(Clone, Debug, Default)]
pub struct Sound {
    pub index: u32,
    pub id: String,
    pub name: String,
    pub codecs: Vec<String>,
    pub playback: usize,
    pub capture: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum InputKind {
    Keyboard,
    Mouse,
    Touchpad,
    Pen,
    Gamepad,
    MediaKeys,
    Switch,
    Buttons,
}

impl InputKind {
    pub fn label(self) -> &'static str {
        match self {
            InputKind::Keyboard => "keyboard",
            InputKind::Mouse => "mouse",
            InputKind::Touchpad => "touchpad",
            InputKind::Pen => "pen",
            InputKind::Gamepad => "game controller",
            InputKind::MediaKeys => "media keys",
            InputKind::Switch => "switch",
            InputKind::Buttons => "buttons",
        }
    }

    /// Keyboards, pointers and controllers. Buttons, switches and media keys are not.
    pub fn is_main(self) -> bool {
        matches!(self, InputKind::Keyboard | InputKind::Mouse | InputKind::Touchpad | InputKind::Pen | InputKind::Gamepad)
    }
}

#[derive(Clone, Debug)]
pub struct Input {
    pub name: String,
    pub node: Option<String>,
    pub kind: InputKind,
    /// The bus number from /proc/bus/input/devices: 0x03 USB, 0x05 Bluetooth, 0x18 I2C.
    pub bus: u16,
    pub vendor: u16,
    pub product: u16,
    pub vendor_name: Option<String>,
    /// The Bluetooth address of a Bluetooth input.
    pub uniq: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Video {
    pub nodes: Vec<String>,
    pub names: Vec<String>,
    pub sensors: Vec<String>,
}

/// A GPU output. A connected output also becomes a monitor row.
#[derive(Clone, Debug, Default)]
pub struct Output {
    /// The connector sysfs path, the key of the monitor row.
    pub key: String,
    /// "DP-1", "eDP-1", "HDMI-A-1".
    pub name: String,
    pub connected: bool,
    pub enabled: bool,
    pub modes: Vec<String>,
    pub edid: Option<Edid>,
    pub maker_name: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerKind {
    Battery,
    Mains,
    Usb,
}

#[derive(Clone, Debug)]
pub struct Power {
    pub name: String,
    pub kind: PowerKind,
    /// False for the battery of a mouse or keyboard.
    pub system: bool,
    pub online: Option<bool>,
    pub percent: Option<f32>,
    pub status: Option<String>,
    pub watts: Option<f32>,
    pub health: Option<f32>,
    pub hours: Option<f32>,
    pub cycles: Option<u32>,
    pub volts: Option<f32>,
    pub amps: Option<f32>,
    pub technology: Option<String>,
    pub maker: Option<String>,
    pub model: Option<String>,
    pub usb_type: Option<String>,
}

#[derive(Clone, Debug)]
pub struct RadioRaw {
    pub idx: u32,
    /// "wlan" or "bluetooth".
    pub kind: String,
    pub soft: bool,
    pub hard: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Cpu {
    pub model: String,
    pub vendor: String,
    pub threads: usize,
    pub cores: usize,
    /// Performance and efficient cores on hybrid chips.
    pub hybrid: Option<(usize, usize)>,
    pub mhz: f32,
    pub max_mhz: f32,
    pub caches: Vec<(String, u64)>,
    pub virt: Option<String>,
    pub microcode: Option<String>,
    pub scaling: Option<String>,
    pub temp: Option<f32>,
    pub load: f32,
}
