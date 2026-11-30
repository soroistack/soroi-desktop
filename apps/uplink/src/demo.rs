//! Made-up networks for screenshots, so they never show this machine's networks.

use std::collections::HashMap;

use crate::model::{ActiveState, Ap, Connectivity, Device, General, Kind, Profile, ProfileSettings, Snapshot};

pub struct Demo {
    tick: u32,
    rx_total: u64,
    tx_total: u64,
    seed: u32,
}

impl Demo {
    pub fn new() -> Demo {
        Demo { tick: 0, rx_total: 18_400_000_000, tx_total: 2_150_000_000, seed: 7 }
    }

    fn rand(&mut self) -> f64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed % 10_000) as f64 / 10_000.0
    }

    pub fn sample(&mut self) -> Snapshot {
        self.tick += 1;
        let t = self.tick as f64;
        // A download that ramps up and down, with some noise, over a quiet baseline.
        let wave = ((t / 9.0).sin().max(0.0)).powi(2);
        let rx_rate = 40_000.0 + wave * 6_200_000.0 + self.rand() * 300_000.0;
        let tx_rate = 12_000.0 + wave * 380_000.0 + self.rand() * 60_000.0;
        self.rx_total += rx_rate as u64;
        self.tx_total += tx_rate as u64;

        let profile = |name: &str, uuid: &str, kind: Kind, state: ActiveState, device: Option<&str>, last_used: u64| Profile {
            name: name.into(),
            uuid: uuid.into(),
            kind,
            device: device.map(String::from),
            state,
            autoconnect: kind != Kind::Vpn,
            last_used,
        };
        let profiles = vec![
            profile("Harbor", "d-1", Kind::Wifi, ActiveState::Activated, Some("wlan0"), 1_795_990_000),
            profile("Kohvik Guest", "d-2", Kind::Wifi, ActiveState::Off, None, 1_795_800_000),
            profile("Office 5G", "d-3", Kind::Wifi, ActiveState::Off, None, 1_795_500_000),
            profile("Train Wi-Fi", "d-4", Kind::Wifi, ActiveState::Off, None, 1_790_000_000),
            profile("Grandma", "d-5", Kind::Wifi, ActiveState::Off, None, 1_780_000_000),
            profile("Wired connection 1", "d-6", Kind::Wired, ActiveState::Off, None, 1_795_000_000),
            profile("Work VPN", "d-7", Kind::Vpn, ActiveState::Off, None, 1_795_100_000),
            profile("Home WireGuard", "d-8", Kind::WireGuard, ActiveState::Off, None, 1_794_000_000),
        ];
        let mut settings = HashMap::new();
        for (uuid, ssid) in [("d-1", "Harbor"), ("d-2", "Kohvik Guest"), ("d-3", "Office 5G"), ("d-4", "Train Wi-Fi"), ("d-5", "Grandma")] {
            settings.insert(
                uuid.to_string(),
                ProfileSettings { ssid: Some(ssid.into()), key_mgmt: Some("wpa-psk".into()), ..Default::default() },
            );
        }
        settings.insert("d-6".into(), ProfileSettings::default());
        let ap = |ssid: &str, bssid: &str, chan: u32, freq: u32, signal: u8, security: &str, in_use: bool| Ap {
            ssid: ssid.into(),
            bssid: bssid.into(),
            chan,
            freq,
            rate: if freq > 5000 { "866 Mbit/s".into() } else { "144 Mbit/s".into() },
            signal: signal.saturating_sub((self.tick % 3) as u8),
            security: security.into(),
            in_use,
        };
        let aps = vec![
            ap("Harbor", "A4:2B:B0:11:7C:01", 44, 5220, 84, "WPA2 WPA3", true),
            ap("Harbor", "A4:2B:B0:11:7C:02", 6, 2437, 71, "WPA2 WPA3", false),
            ap("Kohvik Guest", "3C:84:6A:20:19:AA", 1, 2412, 58, "WPA2", false),
            ap("Lighthouse", "F0:9F:C2:0D:31:4E", 149, 5745, 66, "WPA3", false),
            ap("Pixel 9", "DA:A1:19:5E:00:21", 11, 2462, 49, "WPA2", false),
            ap("Library Public", "00:1E:58:99:12:C3", 36, 5180, 41, "", false),
            ap("Kodu 2.4", "98:9D:5D:BD:F2:C9", 8, 2447, 33, "WPA1 WPA2", false),
            ap("eduroam", "00:0B:86:44:21:10", 52, 5260, 28, "WPA2 802.1X", false),
            ap("DIRECT-7F Printer", "7A:11:2E:90:4B:7F", 6, 2437, 19, "WPA2", false),
        ];
        let devices = vec![
            Device {
                name: "wlan0".into(),
                kind: "wifi".into(),
                state: "connected".into(),
                uuid: Some("d-1".into()),
                mac: Some("2C:33:58:4E:91:0A".into()),
                ip4: vec!["192.168.1.42/24".into()],
                gateway4: Some("192.168.1.1".into()),
                dns4: vec!["192.168.1.1".into()],
                ip6: vec!["2001:db8:4a1::42/64".into(), "fe80::2e33:58ff:fe4e:910a/64".into()],
                gateway6: Some("fe80::1".into()),
                dns6: vec![],
            },
            Device {
                name: "enp3s0".into(),
                kind: "ethernet".into(),
                state: "unavailable".into(),
                mac: Some("8C:16:45:2A:77:E1".into()),
                ..Default::default()
            },
        ];
        Snapshot {
            general: General { connectivity: Connectivity::Full, wifi_hw: true, wifi: true, networking: true },
            devices,
            profiles,
            settings,
            aps,
            scanning: false,
            rx_rate,
            tx_rate,
            rx_total: self.rx_total,
            tx_total: self.tx_total,
            hostname: "atlas".into(),
            error: None,
            system_theme: Some(None),
        }
    }
}
