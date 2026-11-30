/// Disk sizes in decimal units, like the label on the box: "1.02 TB", "512 GB".
pub fn disk(b: u64) -> String {
    units(b as f64, 1000.0)
}

/// Memory sizes in binary units: "15.4 GB".
pub fn mem(b: u64) -> String {
    units(b as f64, 1024.0)
}

fn units(mut v: f64, step: f64) -> String {
    let names = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut i = 0;
    while v >= step && i < names.len() - 1 {
        v /= step;
        i += 1;
    }
    if i == 0 || v >= 100.0 {
        format!("{v:.0} {}", names[i])
    } else if v >= 10.0 {
        format!("{v:.1} {}", names[i]).replace(".0 ", " ")
    } else {
        format!("{v:.2} {}", names[i]).replace(".00 ", " ")
    }
}

pub fn ghz(mhz: f32) -> String {
    if mhz >= 1000.0 { format!("{:.2} GHz", mhz / 1000.0) } else { format!("{mhz:.0} MHz") }
}

pub fn hours(h: f32) -> String {
    let m = (h * 60.0).round() as u32;
    match (m / 60, m % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// USB speeds from the sysfs `speed` file, in Mb/s.
pub fn usb_speed(mbps: &str) -> String {
    match mbps {
        "1.5" => "USB 1.0, 1.5 Mb/s".into(),
        "12" => "USB 1.1, 12 Mb/s".into(),
        "480" => "USB 2.0, 480 Mb/s".into(),
        "5000" => "USB 3, 5 Gb/s".into(),
        "10000" => "USB 3, 10 Gb/s".into(),
        "20000" => "USB 3, 20 Gb/s".into(),
        s => format!("USB, {s} Mb/s"),
    }
}

/// "16.0 GT/s PCIe" with 4 lanes becomes "PCIe 4.0 x4".
pub fn pcie(speed: &str, width: u32) -> String {
    let version = match speed.split_whitespace().next().unwrap_or_default() {
        "2.5" => "1.0",
        "5.0" | "5" => "2.0",
        "8.0" | "8" => "3.0",
        "16.0" | "16" => "4.0",
        "32.0" | "32" => "5.0",
        "64.0" | "64" => "6.0",
        _ => "",
    };
    if version.is_empty() { format!("PCIe x{width}") } else { format!("PCIe {version} x{width}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(disk(1_024_209_543_168), "1.02 TB");
        assert_eq!(disk(512_000_000_000), "512 GB");
        assert_eq!(disk(2_000_000_000), "2 GB");
        assert_eq!(mem(16 * 1024 * 1024 * 1024), "16 GB");
        assert_eq!(mem(15_400_000_000), "14.3 GB");
        assert_eq!(mem(300), "300 B");
    }

    #[test]
    fn other_units() {
        assert_eq!(ghz(3400.0), "3.40 GHz");
        assert_eq!(ghz(800.0), "800 MHz");
        assert_eq!(hours(3.25), "3 h 15 min");
        assert_eq!(hours(0.5), "30 min");
        assert_eq!(pcie("16.0 GT/s PCIe", 4), "PCIe 4.0 x4");
        assert_eq!(usb_speed("480"), "USB 2.0, 480 Mb/s");
    }
}
