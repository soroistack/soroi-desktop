//! Just enough ZIP for .xlsx and .ods files: write deflated entries, and read stored or deflated ones.

use std::collections::HashMap;

fn u16_at(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

/// Every file in the archive by name. Encrypted, ZIP64 and unknown compression are refused.
pub fn read(bytes: &[u8]) -> Result<HashMap<String, Vec<u8>>, String> {
    let bad = || "This is not an .xlsx or .ods file.".to_string();
    let end = (0..bytes.len().saturating_sub(21)).rev().take(70_000).find(|&i| u32_at(bytes, i) == Some(0x0605_4b50)).ok_or_else(bad)?;
    let count = u16_at(bytes, end + 10).ok_or_else(bad)? as usize;
    let mut at = u32_at(bytes, end + 16).ok_or_else(bad)? as usize;
    let mut out = HashMap::new();
    for _ in 0..count {
        if u32_at(bytes, at) != Some(0x0201_4b50) {
            return Err(bad());
        }
        let flags = u16_at(bytes, at + 8).ok_or_else(bad)?;
        let method = u16_at(bytes, at + 10).ok_or_else(bad)?;
        let size = u32_at(bytes, at + 20).ok_or_else(bad)? as usize;
        let name_len = u16_at(bytes, at + 28).ok_or_else(bad)? as usize;
        let extra_len = u16_at(bytes, at + 30).ok_or_else(bad)? as usize;
        let comment_len = u16_at(bytes, at + 32).ok_or_else(bad)? as usize;
        let local = u32_at(bytes, at + 42).ok_or_else(bad)? as usize;
        let name = String::from_utf8_lossy(bytes.get(at + 46..at + 46 + name_len).ok_or_else(bad)?).into_owned();
        at += 46 + name_len + extra_len + comment_len;
        if flags & 1 != 0 {
            return Err("The Word file is password protected.".into());
        }
        if u32_at(bytes, local) != Some(0x0403_4b50) {
            return Err(bad());
        }
        let start = local + 30 + u16_at(bytes, local + 26).ok_or_else(bad)? as usize + u16_at(bytes, local + 28).ok_or_else(bad)? as usize;
        let data = bytes.get(start..start + size).ok_or_else(bad)?;
        let content = match method {
            0 => data.to_vec(),
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(data, 256 * 1024 * 1024).map_err(|_| bad())?,
            _ => return Err(bad()),
        };
        out.insert(name, content);
    }
    Ok(out)
}

/// A ZIP file with these entries, deflated. An entry named `mimetype` is stored, as OpenDocument requires.
pub fn write(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let stored = *name == "mimetype";
        let packed = if stored { data.to_vec() } else { miniz_oxide::deflate::compress_to_vec(data, 6) };
        let method: u16 = if stored { 0 } else { 8 };
        let crc = crc32fast::hash(data);
        let offset = out.len() as u32;
        let head = |sig: u32, central: bool| {
            let mut h = Vec::new();
            h.extend(sig.to_le_bytes());
            if central {
                h.extend(20u16.to_le_bytes());
            }
            h.extend(20u16.to_le_bytes());
            h.extend(0u16.to_le_bytes());
            h.extend(method.to_le_bytes());
            // 1980-01-01 00:00, so the same document gives the same bytes.
            h.extend(0u16.to_le_bytes());
            h.extend(0x21u16.to_le_bytes());
            h.extend(crc.to_le_bytes());
            h.extend((packed.len() as u32).to_le_bytes());
            h.extend((data.len() as u32).to_le_bytes());
            h.extend((name.len() as u16).to_le_bytes());
            h.extend(0u16.to_le_bytes());
            h
        };
        out.extend(head(0x0403_4b50, false));
        out.extend(name.as_bytes());
        out.extend(&packed);
        let mut c = head(0x0201_4b50, true);
        // Comment length, disk, internal and external attributes.
        c.extend([0u8; 10]);
        c.extend(offset.to_le_bytes());
        c.extend(name.as_bytes());
        central.extend(c);
    }
    let start = out.len() as u32;
    out.extend(&central);
    out.extend(0x0605_4b50u32.to_le_bytes());
    out.extend([0u8; 4]);
    out.extend((entries.len() as u16).to_le_bytes());
    out.extend((entries.len() as u16).to_le_bytes());
    out.extend((central.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_what_it_reads() {
        let big = "hello ".repeat(1000);
        let zip = write(&[("a.txt", b"one"), ("mimetype", b"application/x"), ("xl/sheet.xml", big.as_bytes())]);
        let files = read(&zip).unwrap();
        assert_eq!(files["a.txt"], b"one");
        assert_eq!(files["mimetype"], b"application/x");
        assert_eq!(files["xl/sheet.xml"], big.as_bytes());
        assert!(read(b"not a zip").is_err());
    }
}
