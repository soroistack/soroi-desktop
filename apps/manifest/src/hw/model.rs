use crate::theme::Palette;

/// The groups of the device list, in list order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Category {
    Processor,
    Display,
    Monitor,
    Storage,
    Network,
    Bluetooth,
    Audio,
    Camera,
    Input,
    Power,
    Usb,
    System,
}

impl Category {
    pub const ALL: [Category; 12] = [
        Category::Processor,
        Category::Display,
        Category::Monitor,
        Category::Storage,
        Category::Network,
        Category::Bluetooth,
        Category::Audio,
        Category::Camera,
        Category::Input,
        Category::Power,
        Category::Usb,
        Category::System,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Category::Processor => "Processor",
            Category::Display => "Graphics",
            Category::Monitor => "Monitors",
            Category::Storage => "Storage",
            Category::Network => "Network",
            Category::Bluetooth => "Bluetooth",
            Category::Audio => "Audio",
            Category::Camera => "Cameras",
            Category::Input => "Keyboards and pointers",
            Category::Power => "Power",
            Category::Usb => "Other USB devices",
            Category::System => "System devices",
        }
    }
}

/// Picks the icon of a device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Cpu,
    Gpu,
    Monitor,
    Disk,
    UsbDrive,
    Wifi,
    Ethernet,
    Bluetooth,
    Audio,
    Camera,
    Keyboard,
    Mouse,
    Touchpad,
    Gamepad,
    Battery,
    Plug,
    Usb,
    Hub,
    Fingerprint,
    Headphones,
    Button,
    Chip,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// A kernel driver runs the device.
    Ok,
    /// No kernel driver. `expected` is true when a device of this type normally has one.
    NoDriver { expected: bool },
    /// Switched off, for example a blocked radio.
    Off(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tone {
    Good,
    Warn,
    Bad,
    Accent,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RowKind {
    Text,
    /// Monospace, copies on click.
    Copy,
    /// A meter from 0 to 1 before the value.
    Meter(f32, Tone),
    /// Selects the device with this key on click.
    Link(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub label: String,
    pub value: String,
    pub kind: RowKind,
    /// A button at the right end of the row.
    pub act: Option<(String, Action)>,
}

impl Row {
    pub fn text(label: impl Into<String>, value: impl Into<String>) -> Row {
        Row { label: label.into(), value: value.into(), kind: RowKind::Text, act: None }
    }
    pub fn copy(label: impl Into<String>, value: impl Into<String>) -> Row {
        Row { label: label.into(), value: value.into(), kind: RowKind::Copy, act: None }
    }
    pub fn meter(label: impl Into<String>, value: impl Into<String>, frac: f32, tone: Tone) -> Row {
        Row { label: label.into(), value: value.into(), kind: RowKind::Meter(frac, tone), act: None }
    }
    pub fn link(label: impl Into<String>, value: impl Into<String>, key: impl Into<String>) -> Row {
        Row { label: label.into(), value: value.into(), kind: RowKind::Link(key.into()), act: None }
    }
    pub fn with_act(mut self, label: &str, a: Action) -> Row {
        self.act = Some((label.into(), a));
        self
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub title: String,
    pub rows: Vec<Row>,
}

impl Section {
    pub fn new(title: impl Into<String>, rows: Vec<Row>) -> Section {
        Section { title: title.into(), rows }
    }
}

/// Things the user can do to a device. They run in a thread, see actions.rs.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Unmounts every partition of the disk, then powers it off.
    Eject {
        disk: String,
        title: String,
    },
    Mount {
        part: String,
    },
    Unmount {
        part: String,
    },
    /// Blocks or unblocks one rfkill switch.
    Radio {
        idx: u32,
        on: bool,
        name: String,
    },
    /// Connects or disconnects a paired Bluetooth device.
    Bluetooth {
        address: String,
        connect: bool,
        name: String,
    },
    Open(String),
}

/// An rfkill switch of a device.
#[derive(Clone, Debug, PartialEq)]
pub struct Radio {
    pub idx: u32,
    pub soft: bool,
    pub hard: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    /// The sysfs path, or a made-up key like "cpu".
    pub key: String,
    pub category: Category,
    pub kind: Kind,
    pub title: String,
    pub vendor: String,
    /// Short bus name for the list, like "PCIe" or "USB".
    pub bus: String,
    pub driver: Option<String>,
    pub status: Status,
    /// What the device does, for the list, like "keyboard, mouse".
    pub summary: String,
    /// A short number at the right end of the list row, like "1 TB" or "87%".
    pub value: String,
    /// "vendor:device" IDs, for search and the details.
    pub ids: String,
    pub parent: Option<String>,
    pub sections: Vec<Section>,
    pub radio: Option<Radio>,
    /// The main button of the detail pane, like Eject or Connect.
    pub primary: Option<(String, Action)>,
    /// Lower case text the filter matches.
    pub search: String,
}

impl Device {
    pub fn subtitle(&self) -> String {
        let mut v: Vec<&str> = Vec::new();
        if !self.vendor.is_empty() && !self.title.starts_with(self.vendor.as_str()) {
            v.push(&self.vendor);
        }
        if !self.bus.is_empty() {
            v.push(&self.bus);
        }
        if !self.summary.is_empty() {
            v.push(&self.summary);
        } else if let Some(d) = &self.driver {
            v.push(d);
        }
        v.join(" · ")
    }

    /// Plain text of every section, for bug reports and forum posts.
    pub fn details_text(&self) -> String {
        let mut out = format!("{}\n", self.title);
        for (k, v) in [("Vendor", &self.vendor), ("Bus", &self.bus), ("IDs", &self.ids)] {
            if !v.is_empty() {
                out += &format!("{k}: {v}\n");
            }
        }
        for s in &self.sections {
            out += &format!("\n[{}]\n", s.title);
            for r in &s.rows {
                out += &format!("{}: {}\n", r.label, r.value);
            }
        }
        out
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Machine {
    pub vendor: String,
    pub model: String,
    pub kernel: String,
    pub hostname: String,
}

pub struct Snapshot {
    pub devices: Vec<Device>,
    pub machine: Machine,
    /// Some when the poller checked the GTK theme on this tick.
    pub system_theme: Option<Option<Palette>>,
}
