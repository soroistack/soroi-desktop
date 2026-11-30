use std::collections::HashMap;

use crate::theme::Palette;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Connectivity {
    Full,
    Limited,
    Portal,
    None,
    Unknown,
}

impl Connectivity {
    pub fn parse(s: &str) -> Connectivity {
        match s {
            "full" => Connectivity::Full,
            "limited" => Connectivity::Limited,
            "portal" => Connectivity::Portal,
            "none" => Connectivity::None,
            _ => Connectivity::Unknown,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct General {
    pub connectivity: Connectivity,
    /// The hardware switch. Off means a key or a BIOS setting blocks Wi-Fi.
    pub wifi_hw: bool,
    pub wifi: bool,
    pub networking: bool,
}

impl Default for General {
    fn default() -> Self {
        General { connectivity: Connectivity::Unknown, wifi_hw: true, wifi: true, networking: true }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    pub name: String,
    /// NetworkManager's device type: `wifi`, `ethernet`, `loopback`, `wireguard`, ...
    pub kind: String,
    /// The state text without its number: `connected`, `connecting (getting IP configuration)`, `unavailable`.
    pub state: String,
    pub uuid: Option<String>,
    pub mac: Option<String>,
    pub ip4: Vec<String>,
    pub gateway4: Option<String>,
    pub dns4: Vec<String>,
    pub ip6: Vec<String>,
    pub gateway6: Option<String>,
    pub dns6: Vec<String>,
}

impl Device {
    pub fn connected(&self) -> bool {
        self.state == "connected"
    }

    pub fn connecting(&self) -> bool {
        self.state.starts_with("connecting") || self.state.starts_with("deactivating")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Wifi,
    Wired,
    Vpn,
    WireGuard,
}

impl Kind {
    /// The profile types the app shows. Loopback, bridges and container links stay hidden.
    pub fn from_type(t: &str) -> Option<Kind> {
        match t {
            "802-11-wireless" | "wifi" => Some(Kind::Wifi),
            "802-3-ethernet" | "ethernet" => Some(Kind::Wired),
            "vpn" => Some(Kind::Vpn),
            "wireguard" => Some(Kind::WireGuard),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Wifi => "Wi-Fi",
            Kind::Wired => "Wired",
            Kind::Vpn => "VPN",
            Kind::WireGuard => "WireGuard",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActiveState {
    Off,
    Activating,
    Activated,
    Deactivating,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub name: String,
    pub uuid: String,
    pub kind: Kind,
    pub device: Option<String>,
    pub state: ActiveState,
    pub autoconnect: bool,
    /// When the profile last connected, in Unix seconds. 0 means never.
    pub last_used: u64,
}

/// Settings that need a second `nmcli` call per profile. They load when the profile list changes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProfileSettings {
    pub ssid: Option<String>,
    pub metered: bool,
    /// DNS servers set by hand, IPv4 and IPv6 together.
    pub dns: Vec<String>,
    /// True when the profile skips the DNS servers that DHCP gives.
    pub custom_dns: bool,
    pub key_mgmt: Option<String>,
    pub hidden: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ap {
    pub ssid: String,
    pub bssid: String,
    pub chan: u32,
    pub freq: u32,
    pub rate: String,
    pub signal: u8,
    pub security: String,
    pub in_use: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Band {
    G2,
    G5,
    G6,
}

impl Band {
    pub fn of(freq: u32) -> Band {
        match freq {
            0..=3000 => Band::G2,
            3001..=5925 => Band::G5,
            _ => Band::G6,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Band::G2 => "2.4 GHz",
            Band::G5 => "5 GHz",
            Band::G6 => "6 GHz",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Security {
    Open,
    /// WPA, WPA2 or WPA3 with a password.
    Personal,
    Wep,
    /// 802.1X sign-in with a user name. The app cannot set these up yet.
    Enterprise,
    /// Open, but encrypted (OWE). Needs no password.
    Enhanced,
}

impl Security {
    pub fn parse(s: &str) -> Security {
        if s.contains("802.1X") {
            Security::Enterprise
        } else if s.contains("WPA") || s.contains("SAE") {
            Security::Personal
        } else if s.contains("WEP") {
            Security::Wep
        } else if s.contains("OWE") {
            Security::Enhanced
        } else {
            Security::Open
        }
    }

    pub fn needs_password(self) -> bool {
        matches!(self, Security::Personal | Security::Wep)
    }
}

/// One SSID as the list shows it: all its access points merged, the strongest one first.
#[derive(Clone, Debug, PartialEq)]
pub struct Network {
    pub ssid: String,
    pub signal: u8,
    pub security_text: String,
    pub security: Security,
    pub bands: Vec<Band>,
    pub chan: u32,
    pub freq: u32,
    pub rate: String,
    pub bssid: String,
    pub aps: usize,
    pub in_use: bool,
}

pub fn networks(aps: &[Ap]) -> Vec<Network> {
    let mut by_ssid: Vec<Network> = Vec::new();
    for ap in aps.iter().filter(|a| !a.ssid.is_empty() && a.ssid != "--") {
        let band = Band::of(ap.freq);
        if let Some(n) = by_ssid.iter_mut().find(|n| n.ssid == ap.ssid) {
            n.aps += 1;
            n.in_use |= ap.in_use;
            if !n.bands.contains(&band) {
                n.bands.push(band);
                n.bands.sort();
            }
            if ap.in_use || (ap.signal > n.signal && !n.in_use) {
                n.signal = ap.signal;
                n.chan = ap.chan;
                n.freq = ap.freq;
                n.rate = ap.rate.clone();
                n.bssid = ap.bssid.clone();
            }
            continue;
        }
        by_ssid.push(Network {
            ssid: ap.ssid.clone(),
            signal: ap.signal,
            security_text: ap.security.clone(),
            security: Security::parse(&ap.security),
            bands: vec![band],
            chan: ap.chan,
            freq: ap.freq,
            rate: ap.rate.clone(),
            bssid: ap.bssid.clone(),
            aps: 1,
            in_use: ap.in_use,
        });
    }
    by_ssid
}

pub struct Snapshot {
    pub general: General,
    pub devices: Vec<Device>,
    pub profiles: Vec<Profile>,
    /// Keyed by profile UUID.
    pub settings: HashMap<String, ProfileSettings>,
    pub aps: Vec<Ap>,
    pub scanning: bool,
    /// Bytes per second over the physical devices.
    pub rx_rate: f64,
    pub tx_rate: f64,
    pub rx_total: u64,
    pub tx_total: u64,
    pub hostname: String,
    /// The error text when `nmcli` cannot run or NetworkManager does not answer.
    pub error: Option<String>,
    /// `Some` only on samples that checked the desktop theme.
    pub system_theme: Option<Option<Palette>>,
}

impl Snapshot {
    pub fn device(&self, name: &str) -> Option<&Device> {
        self.devices.iter().find(|d| d.name == name)
    }

    pub fn profile(&self, uuid: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.uuid == uuid)
    }

    pub fn wifi_device(&self) -> Option<&Device> {
        self.devices.iter().find(|d| d.kind == "wifi")
    }

    /// The device that carries the default route: the first connected Wi-Fi or wired device with a gateway.
    pub fn primary(&self) -> Option<&Device> {
        let real = |d: &&Device| d.connected() && (d.kind == "wifi" || d.kind == "ethernet");
        self.devices
            .iter()
            .filter(real)
            .find(|d| d.gateway4.is_some() || d.gateway6.is_some())
            .or_else(|| self.devices.iter().find(real))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Wifi,
    Wired,
    Vpn,
    Saved,
}

impl Section {
    pub fn title(self) -> &'static str {
        match self {
            Section::Wifi => "Wi-Fi networks",
            Section::Wired => "Wired",
            Section::Vpn => "VPN",
            Section::Saved => "Saved, not in range",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Profile(String),
    Ssid(String),
    Device(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Connected,
    Connecting,
    Disconnecting,
    Available,
    /// A wired port without a cable, or a saved Wi-Fi network out of range.
    Unavailable,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub key: Key,
    pub section: Section,
    pub kind: Kind,
    pub title: String,
    pub uuid: Option<String>,
    pub network: Option<Network>,
    pub device: Option<String>,
    pub state: State,
    /// When the profile last connected, in Unix seconds. 0 for rows without a profile.
    pub last_used: u64,
}

/// Builds the rows of the list from a snapshot. The order inside each section is: connected, saved, the rest by signal.
pub fn entries(s: &Snapshot) -> Vec<Entry> {
    let mut out = Vec::new();
    let state_of = |p: &Profile| match p.state {
        ActiveState::Activated => State::Connected,
        ActiveState::Activating => State::Connecting,
        ActiveState::Deactivating => State::Disconnecting,
        ActiveState::Off => State::Available,
    };
    let ssid_of = |p: &Profile| s.settings.get(&p.uuid).and_then(|st| st.ssid.clone()).unwrap_or_else(|| p.name.clone());
    let wifi_profiles: Vec<&Profile> = s.profiles.iter().filter(|p| p.kind == Kind::Wifi).collect();
    // The active profile wins, then the one used last.
    let best_profile = |ssid: &str| -> Option<&Profile> {
        wifi_profiles
            .iter()
            .filter(|p| ssid_of(p) == ssid)
            .max_by_key(|p| (p.state != ActiveState::Off, p.last_used))
            .copied()
    };

    let mut wifi: Vec<Entry> = Vec::new();
    if s.general.wifi {
        for n in networks(&s.aps) {
            let profile = best_profile(&n.ssid);
            let mut state = profile.map(state_of).unwrap_or(State::Available);
            if state == State::Available && n.in_use {
                state = State::Connected;
            }
            wifi.push(Entry {
                key: profile.map(|p| Key::Profile(p.uuid.clone())).unwrap_or_else(|| Key::Ssid(n.ssid.clone())),
                section: Section::Wifi,
                kind: Kind::Wifi,
                title: n.ssid.clone(),
                uuid: profile.map(|p| p.uuid.clone()),
                device: profile.and_then(|p| p.device.clone()),
                network: Some(n),
                state,
                last_used: profile.map_or(0, |p| p.last_used),
            });
        }
    }
    let rank = |e: &Entry| match e.state {
        State::Connected | State::Connecting | State::Disconnecting => 0,
        _ if e.uuid.is_some() => 1,
        _ => 2,
    };
    wifi.sort_by(|a, b| {
        rank(a).cmp(&rank(b)).then_with(|| {
            let sig = |e: &Entry| e.network.as_ref().map_or(0, |n| n.signal);
            sig(b).cmp(&sig(a))
        })
    });
    let shown: Vec<String> = wifi.iter().filter_map(|e| e.uuid.clone()).collect();
    out.extend(wifi);

    // A wired port shows its active profile, or the profile used last, or the bare port.
    let wired_profiles: Vec<&Profile> = s.profiles.iter().filter(|p| p.kind == Kind::Wired).collect();
    let mut used_wired = Vec::new();
    for d in s.devices.iter().filter(|d| d.kind == "ethernet") {
        let profile = wired_profiles
            .iter()
            .find(|p| p.device.as_deref() == Some(&d.name))
            .or_else(|| wired_profiles.iter().filter(|p| !used_wired.contains(&p.uuid)).max_by_key(|p| p.last_used))
            .copied();
        let state = if d.state == "unavailable" {
            State::Unavailable
        } else if let Some(p) = profile.filter(|p| p.state != ActiveState::Off) {
            state_of(p)
        } else if d.connecting() {
            State::Connecting
        } else {
            State::Available
        };
        if let Some(p) = profile {
            used_wired.push(p.uuid.clone());
        }
        out.push(Entry {
            key: profile.map(|p| Key::Profile(p.uuid.clone())).unwrap_or_else(|| Key::Device(d.name.clone())),
            section: Section::Wired,
            kind: Kind::Wired,
            title: profile.map(|p| p.name.clone()).unwrap_or_else(|| d.name.clone()),
            uuid: profile.map(|p| p.uuid.clone()),
            network: None,
            device: Some(d.name.clone()),
            state,
            last_used: profile.map_or(0, |p| p.last_used),
        });
    }

    let mut vpns: Vec<&Profile> = s.profiles.iter().filter(|p| matches!(p.kind, Kind::Vpn | Kind::WireGuard)).collect();
    vpns.sort_by_key(|p| p.name.to_lowercase());
    for p in vpns {
        out.push(Entry {
            key: Key::Profile(p.uuid.clone()),
            section: Section::Vpn,
            kind: p.kind,
            title: p.name.clone(),
            uuid: Some(p.uuid.clone()),
            network: None,
            device: p.device.clone(),
            state: state_of(p),
            last_used: p.last_used,
        });
    }

    // Saved Wi-Fi out of range, one row per SSID, the most recent first.
    let mut saved: Vec<&Profile> = wifi_profiles.iter().filter(|p| !shown.contains(&p.uuid)).copied().collect();
    saved.sort_by_key(|p| std::cmp::Reverse(p.last_used));
    let mut seen = Vec::new();
    for p in saved {
        let ssid = ssid_of(p);
        if seen.contains(&ssid) || best_profile(&ssid).is_some_and(|b| shown.contains(&b.uuid)) {
            continue;
        }
        seen.push(ssid);
        let state = match state_of(p) {
            State::Available => State::Unavailable,
            other => other,
        };
        out.push(Entry {
            key: Key::Profile(p.uuid.clone()),
            section: Section::Saved,
            kind: Kind::Wifi,
            title: p.name.clone(),
            uuid: Some(p.uuid.clone()),
            network: None,
            device: p.device.clone(),
            state,
            last_used: p.last_used,
        });
    }
    // Wired profiles that no port shows, for example a dock that is not plugged in.
    for p in wired_profiles.iter().filter(|p| !used_wired.contains(&p.uuid)) {
        out.push(Entry {
            key: Key::Profile(p.uuid.clone()),
            section: Section::Saved,
            kind: Kind::Wired,
            title: p.name.clone(),
            uuid: Some(p.uuid.clone()),
            network: None,
            device: p.device.clone(),
            state: State::Unavailable,
            last_used: p.last_used,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ap(ssid: &str, signal: u8, freq: u32, in_use: bool) -> Ap {
        Ap {
            ssid: ssid.into(),
            bssid: format!("{ssid}-{freq}"),
            chan: 1,
            freq,
            rate: "130 Mbit/s".into(),
            signal,
            security: "WPA2".into(),
            in_use,
        }
    }

    fn profile(name: &str, uuid: &str, kind: Kind, state: ActiveState, last_used: u64) -> Profile {
        Profile { name: name.into(), uuid: uuid.into(), kind, device: None, state, autoconnect: true, last_used }
    }

    fn snap(profiles: Vec<Profile>, aps: Vec<Ap>, devices: Vec<Device>) -> Snapshot {
        Snapshot {
            general: General { connectivity: Connectivity::Full, ..General::default() },
            devices,
            profiles,
            settings: HashMap::new(),
            aps,
            scanning: false,
            rx_rate: 0.0,
            tx_rate: 0.0,
            rx_total: 0,
            tx_total: 0,
            hostname: "host".into(),
            error: None,
            system_theme: None,
        }
    }

    #[test]
    fn access_points_merge_by_ssid() {
        let n = networks(&[ap("Home", 40, 2412, false), ap("Home", 70, 5180, false), ap("--", 90, 2412, false)]);
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].signal, 70);
        assert_eq!(n[0].bands, vec![Band::G2, Band::G5]);
        assert_eq!(n[0].aps, 2);
    }

    #[test]
    fn the_access_point_in_use_wins_over_a_stronger_one() {
        let n = networks(&[ap("Home", 40, 2412, true), ap("Home", 70, 5180, false)]);
        assert_eq!(n[0].signal, 40);
        assert!(n[0].in_use);
    }

    #[test]
    fn connected_and_saved_networks_come_first() {
        let s = snap(
            vec![
                profile("Home", "u1", Kind::Wifi, ActiveState::Activated, 5),
                profile("Cafe", "u2", Kind::Wifi, ActiveState::Off, 3),
                profile("Old", "u3", Kind::Wifi, ActiveState::Off, 9),
            ],
            vec![ap("Strong", 90, 2412, false), ap("Cafe", 30, 2412, false), ap("Home", 50, 5180, true)],
            vec![],
        );
        let e = entries(&s);
        let titles: Vec<_> = e.iter().map(|e| (e.title.as_str(), e.section)).collect();
        assert_eq!(
            titles,
            vec![("Home", Section::Wifi), ("Cafe", Section::Wifi), ("Strong", Section::Wifi), ("Old", Section::Saved)]
        );
        assert_eq!(e[0].state, State::Connected);
        assert_eq!(e[1].key, Key::Profile("u2".into()));
        assert_eq!(e[2].key, Key::Ssid("Strong".into()));
        assert_eq!(e[3].state, State::Unavailable);
    }

    #[test]
    fn a_profile_name_can_differ_from_its_ssid() {
        let mut s = snap(vec![profile("Home 1", "u1", Kind::Wifi, ActiveState::Off, 1)], vec![ap("Home", 50, 2412, false)], vec![]);
        s.settings.insert("u1".into(), ProfileSettings { ssid: Some("Home".into()), ..Default::default() });
        let e = entries(&s);
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].uuid.as_deref(), Some("u1"));
    }

    #[test]
    fn wifi_off_hides_scans_but_keeps_saved() {
        let mut s = snap(vec![profile("Home", "u1", Kind::Wifi, ActiveState::Off, 1)], vec![ap("Home", 50, 2412, false)], vec![]);
        s.general.wifi = false;
        let e = entries(&s);
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].section, Section::Saved);
    }

    #[test]
    fn wired_port_without_cable_is_unavailable() {
        let dev = Device { name: "eno1".into(), kind: "ethernet".into(), state: "unavailable".into(), ..Default::default() };
        let s = snap(
            vec![profile("Wired connection 1", "w1", Kind::Wired, ActiveState::Off, 1), profile("Dock", "w2", Kind::Wired, ActiveState::Off, 0)],
            vec![],
            vec![dev],
        );
        let e = entries(&s);
        assert_eq!(e[0].section, Section::Wired);
        assert_eq!(e[0].state, State::Unavailable);
        assert_eq!(e[0].uuid.as_deref(), Some("w1"));
        assert_eq!(e[1].section, Section::Saved);
        assert_eq!(e[1].title, "Dock");
    }

    #[test]
    fn security_kinds() {
        assert_eq!(Security::parse("WPA1 WPA2"), Security::Personal);
        assert_eq!(Security::parse("WPA3"), Security::Personal);
        assert_eq!(Security::parse("WPA2 802.1X"), Security::Enterprise);
        assert_eq!(Security::parse("WEP"), Security::Wep);
        assert_eq!(Security::parse(""), Security::Open);
        assert_eq!(Security::parse("OWE"), Security::Enhanced);
    }
}
