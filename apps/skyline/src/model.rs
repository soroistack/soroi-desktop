//! Everything the bar shows. Sources send `Update`s; the bar applies them and redraws.

use std::sync::Arc;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Workspace {
    pub id: i32,
    pub name: String,
    pub monitor: String,
    pub windows: u32,
    pub urgent: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Monitor {
    pub name: String,
    pub active_workspace: i32,
    pub focused: bool,
    /// Title of the last focused window on the active workspace. Empty for an empty workspace.
    pub title: String,
    pub class: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hypr {
    pub workspaces: Vec<Workspace>,
    pub monitors: Vec<Monitor>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    Wifi {
        ssid: String,
        signal: u8,
    },
    Ethernet,
    /// A cable or radio is up but has no address.
    NoAddress,
    Disconnected,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Net {
    pub link: Link,
    pub device: String,
    pub address: String,
    pub gateway: String,
    /// Bytes per second.
    pub down: f64,
    pub up: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Charge {
    Charging,
    Discharging,
    Full,
    /// On the charger but not charging, for example held at a charge limit.
    Plugged,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Battery {
    pub percent: f32,
    pub charge: Charge,
    /// Minutes until empty while discharging, or until full while charging.
    pub minutes: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Volume {
    pub percent: u32,
    pub muted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Notify {
    pub paused: bool,
    pub waiting: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Updates {
    pub repo: u32,
    pub aur: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Urgency {
    Later,
    Soon,
    Now,
}

/// The next event from Dayglass.
#[derive(Clone, Debug, PartialEq)]
pub struct Agenda {
    pub text: String,
    pub urgency: Urgency,
    /// Plain lines for the tooltip. A line that starts with `#` is a heading.
    pub lines: Vec<String>,
}

/// An icon in premultiplied RGBA, ready for tiny-skia.
#[derive(Clone, Debug, PartialEq)]
pub struct Icon {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrayItem {
    /// The D-Bus name and object path, `:1.42/StatusNotifierItem`.
    pub key: String,
    pub title: String,
    pub icon: Option<Arc<Icon>>,
    pub needs_attention: bool,
    pub has_menu: bool,
    /// The item wants a menu on a left click too.
    pub is_menu: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MenuEntry {
    Item {
        id: i32,
        label: String,
        enabled: bool,
        check: Option<bool>,
        depth: u8,
    },
    /// A submenu title. Its entries follow with a larger depth.
    Heading {
        label: String,
        depth: u8,
    },
    Separator,
}

/// A dbusmenu, flattened. Submenus show inline under a heading.
#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    pub item: String,
    pub entries: Vec<MenuEntry>,
}

pub enum Update {
    Hypr(Hypr),
    Net(Option<Net>),
    Volume(Option<Volume>),
    Notify(Option<Notify>),
    Updates(Option<Updates>),
    Agenda(Option<Agenda>),
    Tray(Vec<TrayItem>),
    Menu(Menu),
}

/// One redraw's worth of data. `None` hides a module.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    pub hypr: Hypr,
    pub net: Option<Net>,
    pub battery: Option<Battery>,
    pub backlight: Option<u32>,
    pub volume: Option<Volume>,
    pub notify: Option<Notify>,
    pub updates: Option<Updates>,
    pub agenda: Option<Agenda>,
    pub tray: Vec<TrayItem>,
    /// Local time, already formatted with the clock format.
    pub clock: String,
    /// The network shows speeds instead of the name, after a left click.
    pub show_speed: bool,
    /// The battery shows time left instead of the percent, after a left click.
    pub show_time: bool,
}

impl Model {
    pub fn apply(&mut self, u: Update) {
        match u {
            Update::Hypr(h) => self.hypr = h,
            Update::Net(n) => self.net = n,
            Update::Volume(v) => self.volume = v,
            Update::Notify(n) => self.notify = n,
            Update::Updates(u) => self.updates = u,
            Update::Agenda(a) => self.agenda = a,
            Update::Tray(t) => self.tray = t,
            Update::Menu(_) => {}
        }
    }
}
