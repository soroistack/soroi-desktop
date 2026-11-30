use std::io::Cursor;
use std::path::Path;

/// Straight (not premultiplied) RGBA pixels, row by row.
#[derive(Clone)]
pub struct Image {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

/// A rectangle in image pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PxRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Image {
    /// Reads the binary PPM (P6) that `grim -t ppm` writes. It has no alpha and no compression, so it is fast.
    pub fn from_ppm(data: &[u8]) -> Result<Image, String> {
        let mut fields = Vec::new();
        let mut i = 0;
        while fields.len() < 4 {
            while i < data.len() && data[i].is_ascii_whitespace() {
                i += 1;
            }
            if data.get(i) == Some(&b'#') {
                while i < data.len() && data[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            let start = i;
            while i < data.len() && !data[i].is_ascii_whitespace() {
                i += 1;
            }
            if start == i {
                return Err("short PPM header".into());
            }
            fields.push(String::from_utf8_lossy(&data[start..i]).to_string());
        }
        // One whitespace byte separates the header from the pixels.
        i += 1;
        if fields[0] != "P6" || fields[3] != "255" {
            return Err(format!("unsupported PPM {} {}", fields[0], fields[3]));
        }
        let w: u32 = fields[1].parse().map_err(|_| "bad PPM width")?;
        let h: u32 = fields[2].parse().map_err(|_| "bad PPM height")?;
        let px = data
            .get(i..i + (w * h * 3) as usize)
            .ok_or("short PPM data")?;
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for c in px.as_chunks::<3>().0 {
            rgba.extend_from_slice(&[c[0], c[1], c[2], 255]);
        }
        Ok(Image { w, h, rgba })
    }

    pub fn load_png(path: &Path) -> Result<Image, String> {
        let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut decoder = png::Decoder::new(Cursor::new(data));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
        let mut buf = vec![0; reader.output_buffer_size().ok_or("image too large")?];
        let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
        buf.truncate(info.buffer_size());
        let rgba = match info.color_type {
            png::ColorType::Rgba => buf,
            png::ColorType::Rgb => buf
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|c| [c[0], c[1], c[2], 255])
                .collect(),
            png::ColorType::GrayscaleAlpha => buf
                .as_chunks::<2>()
                .0
                .iter()
                .flat_map(|c| [c[0], c[0], c[0], c[1]])
                .collect(),
            png::ColorType::Grayscale => buf.iter().flat_map(|&g| [g, g, g, 255]).collect(),
            png::ColorType::Indexed => return Err("indexed PNG was not expanded".into()),
        };
        Ok(Image {
            w: info.width,
            h: info.height,
            rgba,
        })
    }

    pub fn png_bytes(&self) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, self.w, self.h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            // Fast keeps a 4K save under a second. The file is about 20 percent larger.
            enc.set_compression(png::Compression::Fast);
            let mut writer = enc.write_header().map_err(|e| e.to_string())?;
            writer
                .write_image_data(&self.rgba)
                .map_err(|e| e.to_string())?;
        }
        Ok(out)
    }

    pub fn save_png(&self, path: &Path) -> Result<Vec<u8>, String> {
        let bytes = self.png_bytes()?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        std::fs::write(path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(bytes)
    }

    pub fn crop(&self, r: PxRect) -> Image {
        let r = self.clamp(r);
        let mut rgba = Vec::with_capacity((r.w * r.h * 4) as usize);
        for y in r.y..r.y + r.h {
            let start = ((y * self.w + r.x) * 4) as usize;
            rgba.extend_from_slice(&self.rgba[start..start + (r.w * 4) as usize]);
        }
        Image {
            w: r.w,
            h: r.h,
            rgba,
        }
    }

    pub fn clamp(&self, r: PxRect) -> PxRect {
        let x = r.x.min(self.w.saturating_sub(1));
        let y = r.y.min(self.h.saturating_sub(1));
        PxRect {
            x,
            y,
            w: r.w.clamp(1, self.w - x),
            h: r.h.clamp(1, self.h - y),
        }
    }

    /// Replaces each `block` square inside `r` with its average color. Unlike a blur, it cannot be undone.
    pub fn pixelate(&mut self, r: PxRect, block: u32) {
        let r = self.clamp(r);
        let block = block.max(2);
        let mut by = r.y;
        while by < r.y + r.h {
            let bh = block.min(r.y + r.h - by);
            let mut bx = r.x;
            while bx < r.x + r.w {
                let bw = block.min(r.x + r.w - bx);
                let mut sum = [0u64; 4];
                for y in by..by + bh {
                    for x in bx..bx + bw {
                        let i = ((y * self.w + x) * 4) as usize;
                        for (s, v) in sum.iter_mut().zip(&self.rgba[i..i + 4]) {
                            *s += *v as u64;
                        }
                    }
                }
                let n = (bw * bh) as u64;
                let avg = sum.map(|s| (s / n) as u8);
                for y in by..by + bh {
                    for x in bx..bx + bw {
                        let i = ((y * self.w + x) * 4) as usize;
                        self.rgba[i..i + 4].copy_from_slice(&avg);
                    }
                }
                bx += bw;
            }
            by += bh;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_grim_ppm() {
        let mut data = b"P6\n2 1\n255\n".to_vec();
        data.extend_from_slice(&[255, 0, 0, 0, 0, 255]);
        let img = Image::from_ppm(&data).unwrap();
        assert_eq!((img.w, img.h), (2, 1));
        assert_eq!(img.rgba, vec![255, 0, 0, 255, 0, 0, 255, 255]);
    }

    #[test]
    fn crop_stays_inside_the_image() {
        let img = Image {
            w: 4,
            h: 4,
            rgba: (0..64).collect(),
        };
        let c = img.crop(PxRect {
            x: 3,
            y: 3,
            w: 10,
            h: 10,
        });
        assert_eq!((c.w, c.h), (1, 1));
        assert_eq!(c.rgba, vec![60, 61, 62, 63]);
    }

    #[test]
    fn pixelate_averages_each_block() {
        let mut img = Image {
            w: 2,
            h: 1,
            rgba: vec![0, 0, 0, 255, 200, 100, 50, 255],
        };
        img.pixelate(
            PxRect {
                x: 0,
                y: 0,
                w: 2,
                h: 1,
            },
            2,
        );
        assert_eq!(img.rgba, vec![100, 50, 25, 255, 100, 50, 25, 255]);
    }

    #[test]
    fn png_round_trip() {
        let img = Image {
            w: 2,
            h: 2,
            rgba: (0..16).map(|v| v * 10).collect(),
        };
        let dir = std::env::temp_dir().join(format!("viewfinder-test-{}", std::process::id()));
        let path = dir.join("a.png");
        img.save_png(&path).unwrap();
        let back = Image::load_png(&path).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(back.rgba, img.rgba);
    }
}
