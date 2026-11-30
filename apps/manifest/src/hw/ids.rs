//! Names for vendor and device IDs, from the hwdata files that lspci and lsusb use.

use std::collections::HashMap;

#[derive(Default)]
pub struct Table {
    vendors: HashMap<u16, String>,
    devices: HashMap<(u16, u16), String>,
    classes: HashMap<u8, String>,
    subclasses: HashMap<(u8, u8), String>,
}

impl Table {
    pub fn vendor(&self, v: u16) -> Option<&str> {
        self.vendors.get(&v).map(String::as_str)
    }
    pub fn device(&self, v: u16, d: u16) -> Option<&str> {
        self.devices.get(&(v, d)).map(String::as_str)
    }
    /// The class name alone, without a subclass. USB subclasses are mostly "No Subclass".
    pub fn base_class(&self, c: u8) -> Option<&str> {
        self.classes.get(&c).map(String::as_str)
    }
    pub fn class(&self, c: u8, sub: u8) -> Option<&str> {
        self.subclasses.get(&(c, sub)).or(self.classes.get(&c)).map(String::as_str)
    }

    /// Parses the pci.ids and usb.ids format: vendors at the left edge, their devices one tab in,
    /// and a class list after a line that starts with "C ".
    pub fn parse(text: &str) -> Table {
        let mut t = Table::default();
        let mut vendor: Option<u16> = None;
        let mut class: Option<u8> = None;
        let mut in_classes = false;
        for line in text.lines() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(rest) = line.strip_prefix("C ") {
                in_classes = true;
                vendor = None;
                let (id, name) = split_id(rest);
                class = u8::from_str_radix(id, 16).ok();
                if let Some(c) = class {
                    t.classes.insert(c, name.to_string());
                }
                continue;
            }
            if !line.starts_with('\t') {
                // Other lists follow the classes in usb.ids (HID usages, languages). Skip them.
                let (id, name) = split_id(line);
                if in_classes || id.len() != 4 {
                    class = None;
                    vendor = None;
                    continue;
                }
                vendor = u16::from_str_radix(id, 16).ok();
                if let Some(v) = vendor {
                    t.vendors.insert(v, name.to_string());
                }
                continue;
            }
            if line.starts_with("\t\t") {
                continue;
            }
            let (id, name) = split_id(&line[1..]);
            if let Some(v) = vendor
                && let Ok(d) = u16::from_str_radix(id, 16)
            {
                t.devices.insert((v, d), name.to_string());
            } else if let Some(c) = class
                && let Ok(s) = u8::from_str_radix(id, 16)
            {
                t.subclasses.insert((c, s), name.to_string());
            }
        }
        t
    }
}

fn split_id(s: &str) -> (&str, &str) {
    match s.split_once(char::is_whitespace) {
        Some((id, name)) => (id.trim(), name.trim()),
        None => (s.trim(), ""),
    }
}

#[derive(Default)]
pub struct Ids {
    pub pci: Table,
    pub usb: Table,
    /// Monitor makers by their three-letter EDID code.
    pub pnp: HashMap<String, String>,
}

impl Ids {
    pub fn load() -> Ids {
        let read = |name: &str| {
            ["/usr/share/hwdata", "/usr/share/misc", "/usr/share"]
                .iter()
                .find_map(|d| std::fs::read(format!("{d}/{name}")).ok())
                .map(|b| String::from_utf8_lossy(&b).into_owned())
                .unwrap_or_default()
        };
        let pnp = read("pnp.ids").lines().filter_map(|l| l.split_once('\t')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).collect();
        Ids { pci: Table::parse(&read("pci.ids")), usb: Table::parse(&read("usb.ids")), pnp }
    }
}

/// "Intel Corporation" becomes "Intel", "Advanced Micro Devices, Inc. [AMD/ATI]" becomes "AMD".
pub fn short_vendor(name: &str) -> String {
    let name = name.trim();
    if let Some(open) = name.rfind('[')
        && let Some(inner) = name[open + 1..].strip_suffix(']')
    {
        return inner.split('/').next().unwrap_or(inner).trim().to_string();
    }
    const TAIL: [&str; 24] = [
        ",",
        ".",
        " Inc",
        " Corp",
        " Corporation",
        " Co",
        " Ltd",
        " Co.,Ltd",
        " Limited",
        " LLC",
        " GmbH",
        " AG",
        " AB",
        " SA",
        " S.A",
        " B.V",
        " Technology",
        " Technologies",
        " Semiconductor",
        " Electronics",
        " Microelectronics",
        " International",
        " Computer",
        " Systems",
    ];
    let mut s = name.to_string();
    for lead in ["Shenzhen ", "Beijing "] {
        if let Some(rest) = s.strip_prefix(lead) {
            s = rest.to_string();
        }
    }
    loop {
        let before = s.len();
        for t in TAIL {
            if s.len() > t.len() + 2
                && let Some(rest) = s.strip_suffix(t)
            {
                s = rest.trim_end().to_string();
            }
        }
        if s.len() == before {
            break;
        }
    }
    s
}

/// A shorter name for the list. The marketing name in a trailing "[...]" wins: "Alder Lake-P GT2 [Iris Xe Graphics]"
/// becomes "Iris Xe Graphics". A bracket inside parentheses is a code name and stays.
pub fn short_model(name: &str) -> String {
    let name = name.trim();
    if let Some(inner) = name.strip_suffix(']')
        && let Some(open) = inner.rfind('[')
        && depth(&name[..open]) == 0
    {
        let t = inner[open + 1..].trim();
        if !t.is_empty() && !t.contains('/') {
            return t.to_string();
        }
    }
    name.to_string()
}

fn depth(s: &str) -> i32 {
    s.chars().fold(0, |d, c| match c {
        '(' => d + 1,
        ')' => d - 1,
        _ => d,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PCI: &str = "# comment\n8086  Intel Corporation\n\t46a6  Alder Lake-P GT2 [Iris Xe Graphics]\n\t\t1028 0b14  Dell thing\n144d  Samsung Electronics Co Ltd\n\ta80a  NVMe SSD Controller PM9A1/PM9A3/980PRO\nC 02  Network controller\n\t80  Network controller\nC 03  Display controller\n\t00  VGA compatible controller\n\t\t00  VGA controller\n";

    #[test]
    fn parses_vendors_devices_and_classes() {
        let t = Table::parse(PCI);
        assert_eq!(t.vendor(0x8086), Some("Intel Corporation"));
        assert_eq!(t.device(0x8086, 0x46a6), Some("Alder Lake-P GT2 [Iris Xe Graphics]"));
        assert_eq!(t.device(0x144d, 0xa80a), Some("NVMe SSD Controller PM9A1/PM9A3/980PRO"));
        assert_eq!(t.device(0x8086, 0xa80a), None);
        assert_eq!(t.class(0x03, 0x00), Some("VGA compatible controller"));
        assert_eq!(t.class(0x03, 0x80), Some("Display controller"));
        assert_eq!(t.class(0x02, 0x80), Some("Network controller"));
    }

    #[test]
    fn usb_lists_after_classes_are_skipped() {
        let t = Table::parse("046d  Logitech, Inc.\n\tc548  Logi Bolt Receiver\nC 03  Human Interface Device\nHID 00  Undefined\n\t01  x\n");
        assert_eq!(t.device(0x046d, 0xc548), Some("Logi Bolt Receiver"));
        assert_eq!(t.vendor(0x0000), None);
        assert_eq!(t.class(0x03, 0x01), Some("Human Interface Device"));
    }

    #[test]
    fn vendor_names_get_short() {
        assert_eq!(short_vendor("Intel Corporation"), "Intel");
        assert_eq!(short_vendor("Advanced Micro Devices, Inc. [AMD/ATI]"), "AMD");
        assert_eq!(short_vendor("Realtek Semiconductor Corp."), "Realtek");
        assert_eq!(short_vendor("Samsung Electronics Co Ltd"), "Samsung");
        assert_eq!(short_vendor("Shenzhen Goodix Technology Co.,Ltd."), "Goodix");
        assert_eq!(short_vendor("Elan Microelectronics Corp."), "Elan");
        assert_eq!(short_vendor("Logitech, Inc."), "Logitech");
        assert_eq!(short_vendor("NVIDIA Corporation"), "NVIDIA");
        assert_eq!(short_vendor("Dell Inc."), "Dell");
    }

    #[test]
    fn model_names_prefer_the_marketing_name() {
        assert_eq!(short_model("Alder Lake-P GT2 [Iris Xe Graphics]"), "Iris Xe Graphics");
        assert_eq!(short_model("AX211 (Wi-Fi 6E [Garfield Peak])"), "AX211 (Wi-Fi 6E [Garfield Peak])");
        assert_eq!(short_model("Navi 21 [Radeon RX 6800/6800 XT / 6900 XT]"), "Navi 21 [Radeon RX 6800/6800 XT / 6900 XT]");
        assert_eq!(short_model("Raptor Lake PCH CNVi WiFi"), "Raptor Lake PCH CNVi WiFi");
    }
}
