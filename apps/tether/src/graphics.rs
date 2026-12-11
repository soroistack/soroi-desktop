//! The Kitty graphics protocol: programs send pictures as APC G commands.
//! A placement is pinned to a grid cell with an invisible mark (a zero-width character), so it
//! scrolls with the text, moves on reflow and goes away when the screen is cleared.

use std::collections::HashMap;
use std::sync::Arc;

use base64::Engine;

/// First character of the placement marks. A mark is this plus the placement's slot.
pub const MARK_BASE: u32 = 0xF0000;
pub const MARK_SLOTS: u32 = 0xFFFD;
/// Stops a runaway program from filling the memory with pictures.
const MAX_BYTES: usize = 320 * 1024 * 1024;
const MAX_PIXELS: u64 = 10_000 * 10_000;

pub fn is_mark(c: char) -> bool {
    (MARK_BASE..MARK_BASE + MARK_SLOTS).contains(&(c as u32))
}

pub struct Image {
    pub w: u32,
    pub h: u32,
    pub rgba: Arc<Vec<u8>>,
    pub number: u32,
    /// Changes when the pixels change, so the GPU texture is made again.
    pub version: u64,
}

#[derive(Clone, Debug)]
pub struct Placement {
    pub image: u32,
    pub id: u32,
    /// Source rectangle in image pixels.
    pub src: [u32; 4],
    /// Pixel offset inside the first cell.
    pub off: [u32; 2],
    pub z: i32,
    /// Columns and rows the program asked for. The picture is scaled to fit them.
    pub fit: (u32, u32),
}

#[derive(Default)]
pub struct Store {
    pub images: HashMap<u32, Image>,
    /// By slot, the number in the cell mark.
    pub placements: HashMap<u32, Placement>,
    next_slot: u32,
    next_auto_id: u32,
    next_version: u64,
    /// A transfer in chunks (`m=1`) that is not finished yet.
    pending: Option<(Cmd, Vec<u8>)>,
    bytes: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Cmd {
    pub action: u8,
    pub format: u32,
    pub medium: u8,
    pub width: u32,
    pub height: u32,
    pub id: u32,
    pub number: u32,
    pub placement: u32,
    pub more: bool,
    pub zlib: bool,
    pub quiet: u8,
    pub src: [u32; 4],
    pub cols: u32,
    pub rows: u32,
    pub off: [u32; 2],
    pub z: i32,
    pub no_move: bool,
    pub delete: u8,
    pub virtual_: bool,
}

pub fn parse(body: &[u8]) -> (Cmd, &[u8]) {
    let (ctrl, payload) = match body.iter().position(|b| *b == b';') {
        Some(i) => (&body[..i], &body[i + 1..]),
        None => (body, &body[body.len()..]),
    };
    let mut c = Cmd {
        action: b't',
        format: 32,
        medium: b'd',
        ..Default::default()
    };
    for kv in ctrl.split(|b| *b == b',') {
        let (k, v) = match kv.iter().position(|b| *b == b'=') {
            Some(i) => (&kv[..i], &kv[i + 1..]),
            None => continue,
        };
        let num = || {
            std::str::from_utf8(v)
                .ok()
                .and_then(|s| s.parse::<i64>().ok())
                .unwrap_or(0)
        };
        let u = || num().clamp(0, u32::MAX as i64) as u32;
        match k {
            b"a" => c.action = v.first().copied().unwrap_or(b't'),
            b"f" => c.format = u(),
            b"t" => c.medium = v.first().copied().unwrap_or(b'd'),
            b"s" => c.width = u(),
            b"v" => c.height = u(),
            b"i" => c.id = u(),
            b"I" => c.number = u(),
            b"p" => c.placement = u(),
            b"m" => c.more = num() == 1,
            b"o" => c.zlib = v == b"z",
            b"q" => c.quiet = u() as u8,
            b"x" => c.src[0] = u(),
            b"y" => c.src[1] = u(),
            b"w" => c.src[2] = u(),
            b"h" => c.src[3] = u(),
            b"c" => c.cols = u(),
            b"r" => c.rows = u(),
            b"X" => c.off[0] = u(),
            b"Y" => c.off[1] = u(),
            b"z" => c.z = num().clamp(i32::MIN as i64, i32::MAX as i64) as i32,
            b"C" => c.no_move = num() == 1,
            b"d" => c.delete = v.first().copied().unwrap_or(b'a'),
            b"U" => c.virtual_ = num() == 1,
            _ => {}
        }
    }
    (c, payload)
}

/// What the terminal must do after a command.
#[derive(Debug, Default)]
pub struct Outcome {
    /// Bytes for the program, like `ESC _G i=1;OK ESC \`.
    pub reply: Option<String>,
    /// Put a mark for this slot at the cursor and move the cursor past `cols` x `rows` cells.
    pub place: Option<(u32, u32, u32, bool)>,
}

impl Store {
    /// Handles one APC G command. `cell` is the cell size in pixels.
    pub fn command(&mut self, body: &[u8], cell: (u32, u32)) -> Outcome {
        let (cmd, payload) = parse(body);
        // Later chunks carry only `m` (and maybe `q`); the first chunk's keys apply.
        if let Some((first, mut data)) = self.pending.take() {
            data.extend_from_slice(payload);
            if cmd.more {
                self.pending = Some((first, data));
                return Outcome::default();
            }
            return self.finish(first, data, cell);
        }
        if cmd.more && matches!(cmd.action, b't' | b'T' | b'q') {
            self.pending = Some((cmd, payload.to_vec()));
            return Outcome::default();
        }
        self.finish(cmd, payload.to_vec(), cell)
    }

    fn reply(cmd: &Cmd, msg: &str) -> Option<String> {
        let ok = msg == "OK";
        if (ok && cmd.quiet >= 1) || (!ok && cmd.quiet >= 2) || (cmd.id == 0 && cmd.number == 0) {
            return None;
        }
        let mut keys = Vec::new();
        if cmd.id != 0 {
            keys.push(format!("i={}", cmd.id));
        }
        if cmd.number != 0 {
            keys.push(format!("I={}", cmd.number));
        }
        if cmd.placement != 0 {
            keys.push(format!("p={}", cmd.placement));
        }
        Some(format!("\x1b_G{};{}\x1b\\", keys.join(","), msg))
    }

    fn finish(&mut self, mut cmd: Cmd, payload: Vec<u8>, cell: (u32, u32)) -> Outcome {
        match cmd.action {
            b't' | b'T' | b'q' => {
                let loaded = self.load(&cmd, &payload);
                if cmd.action == b'q' {
                    let msg = match &loaded {
                        Ok(_) => "OK".to_string(),
                        Err(e) => e.clone(),
                    };
                    return Outcome {
                        reply: Self::reply(&cmd, &msg),
                        ..Default::default()
                    };
                }
                let img = match loaded {
                    Ok(img) => img,
                    Err(e) => {
                        return Outcome {
                            reply: Self::reply(&cmd, &e),
                            ..Default::default()
                        };
                    }
                };
                if cmd.id == 0 {
                    // Kitty picks a free id for `I=` transfers.
                    self.next_auto_id = self.next_auto_id.wrapping_add(1).max(1 << 24);
                    cmd.id = self.next_auto_id;
                }
                self.next_version += 1;
                let size = img.1.len();
                if let Some(old) = self.images.insert(
                    cmd.id,
                    Image {
                        w: img.0.0,
                        h: img.0.1,
                        rgba: Arc::new(img.1),
                        number: cmd.number,
                        version: self.next_version,
                    },
                ) {
                    self.bytes = self.bytes.saturating_sub(old.rgba.len());
                }
                self.bytes += size;
                self.evict(cmd.id);
                if cmd.action == b'T' {
                    return self.put(&cmd, cell);
                }
                Outcome {
                    reply: Self::reply(&cmd, "OK"),
                    ..Default::default()
                }
            }
            b'p' => {
                if cmd.id == 0 && cmd.number != 0 {
                    cmd.id = self
                        .images
                        .iter()
                        .filter(|(_, i)| i.number == cmd.number)
                        .map(|(id, _)| *id)
                        .max()
                        .unwrap_or(0);
                }
                if !self.images.contains_key(&cmd.id) {
                    return Outcome {
                        reply: Self::reply(&cmd, "ENOENT:image not found"),
                        ..Default::default()
                    };
                }
                self.put(&cmd, cell)
            }
            b'd' => self.delete(&cmd),
            _ => Outcome::default(),
        }
    }

    fn put(&mut self, cmd: &Cmd, cell: (u32, u32)) -> Outcome {
        let Some(img) = self.images.get(&cmd.id) else {
            return Outcome::default();
        };
        let mut src = cmd.src;
        src[0] = src[0].min(img.w);
        src[1] = src[1].min(img.h);
        if src[2] == 0 || src[0] + src[2] > img.w {
            src[2] = img.w - src[0];
        }
        if src[3] == 0 || src[1] + src[3] > img.h {
            src[3] = img.h - src[1];
        }
        let (cw, ch) = (cell.0.max(1), cell.1.max(1));
        let cols = if cmd.cols > 0 {
            cmd.cols
        } else {
            (src[2] + cmd.off[0]).div_ceil(cw).max(1)
        };
        let rows = if cmd.rows > 0 {
            cmd.rows
        } else {
            (src[3] + cmd.off[1]).div_ceil(ch).max(1)
        };
        // A placement with the same image and placement id replaces the old one.
        if cmd.placement != 0 {
            self.placements
                .retain(|_, p| !(p.image == cmd.id && p.id == cmd.placement));
        }
        if cmd.virtual_ {
            // Unicode placeholder placements are not drawn yet. Programs still get their OK.
            return Outcome {
                reply: Self::reply(cmd, "OK"),
                ..Default::default()
            };
        }
        let slot = self.next_slot;
        self.next_slot = (self.next_slot + 1) % MARK_SLOTS;
        self.placements.insert(
            slot,
            Placement {
                image: cmd.id,
                id: cmd.placement,
                src,
                off: cmd.off,
                z: cmd.z,
                fit: (cmd.cols, cmd.rows),
            },
        );
        Outcome {
            reply: Self::reply(cmd, "OK"),
            place: Some((slot, cols, rows, !cmd.no_move)),
        }
    }

    fn delete(&mut self, cmd: &Cmd) -> Outcome {
        let free = cmd.delete.is_ascii_uppercase();
        let gone: Vec<u32> = match cmd.delete.to_ascii_lowercase() {
            b'i' => self
                .placements
                .iter()
                .filter(|(_, p)| p.image == cmd.id && (cmd.placement == 0 || p.id == cmd.placement))
                .map(|(s, _)| *s)
                .collect(),
            b'n' => {
                let ids: Vec<u32> = self
                    .images
                    .iter()
                    .filter(|(_, i)| i.number == cmd.number)
                    .map(|(id, _)| *id)
                    .collect();
                self.placements
                    .iter()
                    .filter(|(_, p)| ids.contains(&p.image))
                    .map(|(s, _)| *s)
                    .collect()
            }
            b'z' => self
                .placements
                .iter()
                .filter(|(_, p)| p.z == cmd.z)
                .map(|(s, _)| *s)
                .collect(),
            // Cell and cursor based deletes need the grid; they clear everything for now.
            _ => self.placements.keys().copied().collect(),
        };
        for s in &gone {
            self.placements.remove(s);
        }
        if free {
            self.drop_unused();
        }
        Outcome::default()
    }

    /// Frees pictures that nothing shows.
    pub fn drop_unused(&mut self) {
        let used: std::collections::HashSet<u32> =
            self.placements.values().map(|p| p.image).collect();
        let before: usize = self.images.values().map(|i| i.rgba.len()).sum();
        self.images.retain(|id, _| used.contains(id));
        let after: usize = self.images.values().map(|i| i.rgba.len()).sum();
        self.bytes = self.bytes.saturating_sub(before - after);
    }

    fn evict(&mut self, keep: u32) {
        while self.bytes > MAX_BYTES {
            let Some(victim) = self
                .images
                .iter()
                .filter(|(id, _)| **id != keep)
                .min_by_key(|(_, i)| i.version)
                .map(|(id, _)| *id)
            else {
                break;
            };
            if let Some(img) = self.images.remove(&victim) {
                self.bytes = self.bytes.saturating_sub(img.rgba.len());
            }
            self.placements.retain(|_, p| p.image != victim);
        }
    }

    #[allow(clippy::type_complexity)]
    fn load(&self, cmd: &Cmd, payload: &[u8]) -> Result<((u32, u32), Vec<u8>), String> {
        let raw = base64::engine::general_purpose::STANDARD
            .decode(
                payload
                    .iter()
                    .copied()
                    .filter(|b| !b.is_ascii_whitespace())
                    .collect::<Vec<u8>>(),
            )
            .map_err(|_| "EINVAL:bad base64".to_string())?;
        let data = match cmd.medium {
            b'd' => raw,
            b'f' | b't' => {
                let path = String::from_utf8(raw).map_err(|_| "EINVAL:bad path".to_string())?;
                let bytes = std::fs::read(&path).map_err(|e| format!("EBADF:{e}"))?;
                // Kitty deletes temporary files once read, but only ones that look like they are meant for it.
                if cmd.medium == b't'
                    && path.contains("tty-graphics-protocol")
                    && path.starts_with(&std::env::temp_dir().to_string_lossy().to_string())
                {
                    let _ = std::fs::remove_file(&path);
                }
                bytes
            }
            b's' => read_shm(&raw)?,
            _ => return Err("EINVAL:unknown medium".into()),
        };
        let data = if cmd.zlib {
            miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&data, MAX_BYTES)
                .map_err(|_| "EINVAL:bad zlib data".to_string())?
        } else {
            data
        };
        match cmd.format {
            100 => decode_png(&data),
            24 | 32 => {
                let (w, h) = (cmd.width, cmd.height);
                if w == 0 || h == 0 || w as u64 * h as u64 > MAX_PIXELS {
                    return Err("EINVAL:bad size".into());
                }
                let bpp = if cmd.format == 24 { 3 } else { 4 };
                let need = (w * h) as usize * bpp;
                if data.len() < need {
                    return Err("ENODATA:not enough data".into());
                }
                let rgba = if bpp == 4 {
                    data[..need].to_vec()
                } else {
                    data[..need]
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .flat_map(|p| [p[0], p[1], p[2], 255])
                        .collect()
                };
                Ok(((w, h), premultiply(rgba)))
            }
            _ => Err("EINVAL:unknown format".into()),
        }
    }
}

fn premultiply(mut rgba: Vec<u8>) -> Vec<u8> {
    for p in rgba.as_chunks_mut::<4>().0 {
        let a = p[3] as u16;
        if a < 255 {
            p[0] = (p[0] as u16 * a / 255) as u8;
            p[1] = (p[1] as u16 * a / 255) as u8;
            p[2] = (p[2] as u16 * a / 255) as u8;
        }
    }
    rgba
}

#[allow(clippy::type_complexity)]
fn decode_png(data: &[u8]) -> Result<((u32, u32), Vec<u8>), String> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(data));
    dec.set_transformations(
        png::Transformations::normalize_to_color8() | png::Transformations::ALPHA,
    );
    let mut r = dec.read_info().map_err(|_| "EINVAL:bad png".to_string())?;
    let (w, h) = (r.info().width, r.info().height);
    if w as u64 * h as u64 > MAX_PIXELS {
        return Err("EINVAL:image too big".into());
    }
    let mut buf = vec![0; r.output_buffer_size().ok_or("EINVAL:bad png")?];
    let info = r
        .next_frame(&mut buf)
        .map_err(|_| "EINVAL:bad png".to_string())?;
    buf.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => buf
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => buf
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Grayscale => buf.iter().flat_map(|v| [*v, *v, *v, 255]).collect(),
        png::ColorType::Indexed => return Err("EINVAL:indexed png".into()),
    };
    Ok(((w, h), premultiply(rgba)))
}

#[cfg(unix)]
fn read_shm(name: &[u8]) -> Result<Vec<u8>, String> {
    let cname = std::ffi::CString::new(name.to_vec()).map_err(|_| "EINVAL:bad name".to_string())?;
    // SAFETY: plain POSIX calls on a name the program gave us. The mapping is copied and unmapped.
    unsafe {
        let fd = libc::shm_open(cname.as_ptr(), libc::O_RDONLY, 0);
        if fd < 0 {
            return Err("EBADF:shared memory not found".into());
        }
        let mut st: libc::stat = std::mem::zeroed();
        if libc::fstat(fd, &mut st) != 0 || st.st_size <= 0 || st.st_size as usize > MAX_BYTES {
            libc::close(fd);
            return Err("EINVAL:bad shared memory".into());
        }
        let len = st.st_size as usize;
        let p = libc::mmap(
            std::ptr::null_mut(),
            len,
            libc::PROT_READ,
            libc::MAP_SHARED,
            fd,
            0,
        );
        libc::close(fd);
        if p == libc::MAP_FAILED {
            return Err("EINVAL:mmap failed".into());
        }
        let out = std::slice::from_raw_parts(p as *const u8, len).to_vec();
        libc::munmap(p, len);
        libc::shm_unlink(cname.as_ptr());
        Ok(out)
    }
}

#[cfg(not(unix))]
fn read_shm(_: &[u8]) -> Result<Vec<u8>, String> {
    Err("EINVAL:no shared memory".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b64(b: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(b)
    }

    #[test]
    fn query_replies_ok() {
        let mut s = Store::default();
        let o = s.command(
            format!("a=q,i=31,s=1,v=1,f=24,t=d;{}", b64(&[0, 0, 0])).as_bytes(),
            (8, 16),
        );
        assert_eq!(o.reply.as_deref(), Some("\x1b_Gi=31;OK\x1b\\"));
        assert!(s.images.is_empty());
    }

    #[test]
    fn transmit_and_place_in_chunks() {
        let mut s = Store::default();
        let px = [255u8, 0, 0, 255].repeat(20 * 10);
        let enc = b64(&px);
        let (a, b) = enc.split_at(enc.len() / 2);
        let o1 = s.command(
            format!("a=T,i=7,f=32,s=20,v=10,m=1;{a}").as_bytes(),
            (8, 16),
        );
        assert!(o1.place.is_none() && o1.reply.is_none());
        let o2 = s.command(format!("m=0;{b}").as_bytes(), (8, 16));
        assert_eq!(o2.place, Some((0, 3, 1, true)));
        assert_eq!(o2.reply.as_deref(), Some("\x1b_Gi=7;OK\x1b\\"));
        assert_eq!(s.images[&7].w, 20);
        let o3 = s.command(b"a=d,d=I,i=7", (8, 16));
        assert!(o3.reply.is_none() && s.placements.is_empty());
        assert!(s.images.is_empty());
    }

    #[test]
    fn png_decodes() {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, 2, 2);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12])
                .unwrap();
        }
        let ((w, h), rgba) = decode_png(&out).unwrap();
        assert_eq!((w, h), (2, 2));
        assert_eq!(&rgba[..4], &[1, 2, 3, 255]);
    }
}
