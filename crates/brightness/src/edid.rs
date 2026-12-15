//! Make, model, serial and size from the EDID in /sys/class/drm. Desktop tools often give only the
//! port name, so the apps read the screen's own data.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Edid {
    pub make: String,
    pub model: String,
    pub serial: String,
    pub mm: (u32, u32),
}

pub fn parse(b: &[u8]) -> Option<Edid> {
    if b.len() < 128 || b[..8] != [0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0] {
        return None;
    }
    let id = u16::from_be_bytes([b[8], b[9]]);
    let letter = |shift: u16| (((id >> shift) & 0x1f) as u8 + b'A' - 1) as char;
    let pnp: String = [letter(10), letter(5), letter(0)].iter().collect();
    let mut e = Edid { make: vendor(&pnp).unwrap_or(&pnp).to_string(), mm: (b[21] as u32 * 10, b[22] as u32 * 10), ..Default::default() };
    for d in (54..126).step_by(18) {
        if b[d] != 0 || b[d + 1] != 0 {
            continue;
        }
        let text: String = b[d + 5..d + 18].iter().take_while(|&&c| c != 0x0a).map(|&c| c as char).collect();
        match b[d + 3] {
            0xfc => e.model = text.trim().to_string(),
            0xff => e.serial = text.trim().to_string(),
            _ => {}
        }
    }
    Some(e)
}

/// Common PNP ids. Others show as the three letters.
fn vendor(pnp: &str) -> Option<&'static str> {
    Some(match pnp {
        "ACR" => "Acer",
        "AOC" => "AOC",
        "APP" => "Apple",
        "AUO" => "AU Optronics",
        "AUS" => "ASUS",
        "BNQ" => "BenQ",
        "BOE" => "BOE",
        "CMN" => "Chimei Innolux",
        "DEL" => "Dell",
        "ENC" => "EIZO",
        "GBT" => "Gigabyte",
        "GSM" => "LG",
        "HWP" => "HP",
        "IVM" => "Iiyama",
        "LEN" => "Lenovo",
        "LGD" => "LG Display",
        "MSI" => "MSI",
        "NEC" => "NEC",
        "PHL" => "Philips",
        "SAM" => "Samsung",
        "SDC" => "Samsung Display",
        "SHP" => "Sharp",
        "SNY" => "Sony",
        "VSC" => "ViewSonic",
        _ => return None,
    })
}

/// The EDID of a DRM connector like DP-1 or HDMI-A-1.
pub fn of_connector(name: &str) -> Option<Edid> {
    std::fs::read(crate::connector_dir(name)?.join("edid")).ok().and_then(|b| parse(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_edid() {
        let mut b = vec![0u8; 128];
        b[..8].copy_from_slice(&[0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0]);
        // "DEL": D=4, E=5, L=12.
        let id: u16 = (4 << 10) | (5 << 5) | 12;
        b[8..10].copy_from_slice(&id.to_be_bytes());
        b[21] = 60;
        b[22] = 34;
        let name = b"DELL S2725DC\n";
        b[72..77].copy_from_slice(&[0, 0, 0, 0xfc, 0]);
        b[77..90].copy_from_slice(name);
        b[90..95].copy_from_slice(&[0, 0, 0, 0xff, 0]);
        b[95..102].copy_from_slice(b"1SNKPC4");
        b[102] = 0x0a;
        let e = parse(&b).unwrap();
        assert_eq!(e.make, "Dell");
        assert_eq!(e.model, "DELL S2725DC");
        assert_eq!(e.serial, "1SNKPC4");
        assert_eq!(e.mm, (600, 340));
        assert!(parse(&b[..100]).is_none());
    }
}
