//! Reads the monitor name, maker, size and native mode from an EDID block.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Edid {
    /// Three-letter maker code, like "DEL".
    pub maker: String,
    pub product: u16,
    pub name: Option<String>,
    pub serial: Option<String>,
    pub year: Option<u16>,
    /// Image size in millimetres.
    pub size_mm: Option<(u16, u16)>,
    /// Width, height and refresh rate of the first detailed timing, the native mode.
    pub native: Option<(u16, u16, f32)>,
}

pub fn parse(b: &[u8]) -> Option<Edid> {
    if b.len() < 128 || b[..8] != [0, 255, 255, 255, 255, 255, 255, 0] {
        return None;
    }
    let m = u16::from_be_bytes([b[8], b[9]]);
    let letter = |shift: u16| (((m >> shift) & 0x1f) as u8 + b'A' - 1) as char;
    let maker: String = [letter(10), letter(5), letter(0)].iter().collect();
    let product = u16::from_le_bytes([b[10], b[11]]);
    let year = (b[17] > 0).then(|| 1990 + b[17] as u16);
    let mut e = Edid { maker, product, year, ..Default::default() };
    if b[21] > 0 && b[22] > 0 {
        e.size_mm = Some((b[21] as u16 * 10, b[22] as u16 * 10));
    }
    for i in 0..4 {
        let d = &b[54 + i * 18..72 + i * 18];
        let clock = u16::from_le_bytes([d[0], d[1]]);
        if clock != 0 {
            if e.native.is_none() {
                let ha = d[2] as u32 | ((d[4] as u32 >> 4) << 8);
                let hb = d[3] as u32 | ((d[4] as u32 & 0xf) << 8);
                let va = d[5] as u32 | ((d[7] as u32 >> 4) << 8);
                let vb = d[6] as u32 | ((d[7] as u32 & 0xf) << 8);
                let total = (ha + hb) * (va + vb);
                let hz = if total > 0 { clock as f32 * 10_000.0 / total as f32 } else { 0.0 };
                e.native = Some((ha as u16, va as u16, hz));
                let w = d[12] as u16 | ((d[14] as u16 >> 4) << 8);
                let h = d[13] as u16 | ((d[14] as u16 & 0xf) << 8);
                if w > 0 && h > 0 {
                    e.size_mm = Some((w, h));
                }
            }
            continue;
        }
        let text = || {
            let s: String = d[5..18].iter().take_while(|&&c| c != b'\n').map(|&c| c as char).collect();
            let s = s.trim().to_string();
            (!s.is_empty()).then_some(s)
        };
        match d[3] {
            0xfc => e.name = text(),
            0xff => e.serial = text(),
            _ => {}
        }
    }
    Some(e)
}

impl Edid {
    pub fn inches(&self) -> Option<f32> {
        let (w, h) = self.size_mm?;
        Some(((w as f32).powi(2) + (h as f32).powi(2)).sqrt() / 25.4)
    }
}

/// Builds an EDID block with a name and a 2560x1440 native mode, for the demo and the tests.
pub fn sample(name: &str, maker: &str, w: u16, h: u16) -> Vec<u8> {
    let mut b = vec![0u8; 128];
    b[..8].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0]);
    let c: Vec<u16> = maker.bytes().map(|x| (x - b'A' + 1) as u16).collect();
    let m = (c[0] << 10) | (c[1] << 5) | c[2];
    b[8..10].copy_from_slice(&m.to_be_bytes());
    b[10..12].copy_from_slice(&0xa0b1u16.to_le_bytes());
    b[17] = 32;
    // 2560x1440 at 60 Hz: 241.5 MHz, blanking 160 x 41.
    let d = &mut b[54..72];
    d[0..2].copy_from_slice(&24150u16.to_le_bytes());
    d[2] = (w & 0xff) as u8;
    d[3] = 160;
    d[4] = ((w >> 8) << 4) as u8;
    d[5] = (h & 0xff) as u8;
    d[6] = 41;
    d[7] = ((h >> 8) << 4) as u8;
    d[12] = (597 & 0xff) as u8;
    d[13] = (336 & 0xff) as u8;
    d[14] = (((597 >> 8) << 4) | (336 >> 8)) as u8;
    let n = &mut b[72..90];
    n[3] = 0xfc;
    for (i, ch) in name.bytes().chain(std::iter::once(b'\n')).take(13).enumerate() {
        n[5 + i] = ch;
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_name_maker_and_native_mode() {
        let e = parse(&sample("DELL U2723QE", "DEL", 2560, 1440)).unwrap();
        assert_eq!(e.maker, "DEL");
        assert_eq!(e.product, 0xa0b1);
        assert_eq!(e.name.as_deref(), Some("DELL U2723QE"));
        assert_eq!(e.year, Some(2022));
        let (w, h, hz) = e.native.unwrap();
        assert_eq!((w, h), (2560, 1440));
        assert!((hz - 59.95).abs() < 0.1, "{hz}");
        assert_eq!(e.size_mm, Some((597, 336)));
        assert!((e.inches().unwrap() - 27.0).abs() < 0.1);
    }

    #[test]
    fn rejects_short_or_bad_blocks() {
        assert_eq!(parse(&[0u8; 64]), None);
        assert_eq!(parse(&[1u8; 128]), None);
    }
}
