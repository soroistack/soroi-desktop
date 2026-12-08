//! Reads QR codes from the screen, for 2FA setup codes and Google Authenticator exports.
//! The capture runs only when the person presses a scan button. The image stays in memory.

use std::process::Command;

pub struct Gray {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

/// The text of every QR code in the image.
pub fn decode(img: &Gray) -> Vec<String> {
    let mut prepared =
        rqrr::PreparedImage::prepare_from_greyscale(img.width, img.height, |x, y| {
            img.pixels[y * img.width + x]
        });
    prepared
        .detect_grids()
        .into_iter()
        .filter_map(|g| g.decode().ok().map(|(_, text)| text))
        .collect()
}

/// Reads the binary PPM (P6) that `grim -t ppm` writes.
fn from_ppm(bytes: &[u8]) -> Option<Gray> {
    let mut fields = vec![];
    let mut at = 0;
    while fields.len() < 4 {
        while bytes.get(at)?.is_ascii_whitespace() {
            at += 1;
        }
        if *bytes.get(at)? == b'#' {
            while *bytes.get(at)? != b'\n' {
                at += 1;
            }
            continue;
        }
        let start = at;
        while !bytes.get(at)?.is_ascii_whitespace() {
            at += 1;
        }
        fields.push(std::str::from_utf8(&bytes[start..at]).ok()?);
    }
    at += 1;
    if fields[0] != "P6" || fields[3] != "255" {
        return None;
    }
    let (width, height): (usize, usize) = (fields[1].parse().ok()?, fields[2].parse().ok()?);
    let rgb = bytes.get(at..at + width * height * 3)?;
    let pixels = rgb.as_chunks::<3>().0.iter().map(|p| luma(p)).collect();
    Some(Gray {
        width,
        height,
        pixels,
    })
}

fn luma(p: &[u8]) -> u8 {
    ((u32::from(p[0]) * 299 + u32::from(p[1]) * 587 + u32::from(p[2]) * 114) / 1000) as u8
}

#[cfg_attr(target_os = "linux", allow(dead_code))]
fn from_png(bytes: &[u8]) -> Option<Gray> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let step = info.color_type.samples();
    let pixels = buf[..info.buffer_size()]
        .chunks_exact(step)
        .map(|p| if step >= 3 { luma(p) } else { p[0] })
        .collect();
    Some(Gray {
        width: info.width as usize,
        height: info.height as usize,
        pixels,
    })
}

#[cfg(target_os = "linux")]
fn capture() -> Result<Gray, String> {
    let out = Command::new("grim")
        .args(["-t", "ppm", "-"])
        .output()
        .map_err(|_| {
            "Scanning the screen needs grim (Wayland). Paste the setup key instead.".to_string()
        })?;
    if !out.status.success() {
        return Err(format!(
            "The screen capture failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    from_ppm(&out.stdout).ok_or_else(|| "The screen capture could not be read.".into())
}

#[cfg(target_os = "macos")]
fn capture() -> Result<Gray, String> {
    let path = std::env::temp_dir().join(format!("soroi-secrets-scan-{}.png", std::process::id()));
    let status = Command::new("screencapture")
        .args(["-x", "-t", "png"])
        .arg(&path)
        .status()
        .map_err(|e| format!("screencapture: {e}"))?;
    let bytes = std::fs::read(&path);
    let _ = std::fs::remove_file(&path);
    if !status.success() {
        return Err(
            "The screen capture failed. Allow Secrets to record the screen in System Settings."
                .into(),
        );
    }
    let bytes = bytes.map_err(|e| e.to_string())?;
    from_png(&bytes).ok_or_else(|| "The screen capture could not be read.".into())
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn capture() -> Result<Gray, String> {
    Err("Scanning the screen does not work on this system. Paste the setup key instead.".into())
}

/// The QR codes on screen now. `SOROI_SECRETS_SCAN_IMAGE` (a PNG or PPM file) replaces the
/// capture in tests.
pub fn scan_screen() -> Result<Vec<String>, String> {
    let img = match std::env::var_os("SOROI_SECRETS_SCAN_IMAGE") {
        Some(path) => {
            let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
            from_ppm(&bytes)
                .or_else(|| from_png(&bytes))
                .ok_or("The test image could not be read.")?
        }
        None => capture()?,
    };
    Ok(decode(&img))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn qr_image(text: &str, scale: usize) -> Gray {
        let code = qrcode::QrCode::new(text.as_bytes()).unwrap();
        let n = code.width();
        let quiet = 4;
        let side = (n + 2 * quiet) * scale;
        let mut pixels = vec![255u8; side * side];
        for y in 0..n {
            for x in 0..n {
                if code[(x, y)] == qrcode::Color::Dark {
                    for dy in 0..scale {
                        for dx in 0..scale {
                            pixels[((y + quiet) * scale + dy) * side + (x + quiet) * scale + dx] =
                                0;
                        }
                    }
                }
            }
        }
        Gray {
            width: side,
            height: side,
            pixels,
        }
    }

    #[test]
    fn reads_codes() {
        let link = "otpauth://totp/GitHub:kaarel?secret=JBSWY3DPEHPK3PXP&issuer=GitHub";
        assert_eq!(decode(&qr_image(link, 4)), vec![link.to_string()]);
        let blank = Gray {
            width: 64,
            height: 64,
            pixels: vec![255; 64 * 64],
        };
        assert!(decode(&blank).is_empty());
    }

    #[test]
    fn reads_ppm() {
        let mut ppm = b"P6\n# grim\n2 1\n255\n".to_vec();
        ppm.extend([255, 255, 255, 0, 0, 0]);
        let g = from_ppm(&ppm).unwrap();
        assert_eq!((g.width, g.height, g.pixels.clone()), (2, 1, vec![255, 0]));
    }
}
