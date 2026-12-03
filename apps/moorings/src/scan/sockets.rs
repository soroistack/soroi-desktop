//! Listening TCP sockets from /proc/net/tcp and /proc/net/tcp6.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

#[derive(Clone, Debug, PartialEq)]
pub struct Socket {
    pub ip: IpAddr,
    pub port: u16,
    pub uid: u32,
    pub inode: u64,
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
const LISTEN: &str = "0A";

#[cfg(target_os = "macos")]
pub fn read() -> Vec<Socket> {
    super::mac::sockets()
}

#[cfg(not(target_os = "macos"))]
pub fn read() -> Vec<Socket> {
    ["/proc/net/tcp", "/proc/net/tcp6"]
        .iter()
        .flat_map(|f| parse(&std::fs::read_to_string(f).unwrap_or_default()))
        .collect()
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
fn parse(text: &str) -> Vec<Socket> {
    text.lines().skip(1).filter_map(line).collect()
}

fn line(l: &str) -> Option<Socket> {
    let f: Vec<&str> = l.split_whitespace().collect();
    if f.get(3) != Some(&LISTEN) {
        return None;
    }
    let (ip, port) = f[1].split_once(':')?;
    Some(Socket {
        ip: addr(ip)?,
        port: u16::from_str_radix(port, 16).ok()?,
        uid: f.get(7)?.parse().ok()?,
        inode: f.get(9)?.parse().ok()?,
    })
}

/// The kernel prints each 32-bit word of the address in host byte order.
fn addr(hex: &str) -> Option<IpAddr> {
    let word = |i: usize| u32::from_str_radix(hex.get(i * 8..i * 8 + 8)?, 16).ok().map(u32::to_le_bytes);
    if hex.len() == 8 {
        return Some(IpAddr::V4(Ipv4Addr::from(word(0)?)));
    }
    let mut b = [0u8; 16];
    for i in 0..4 {
        b[i * 4..i * 4 + 4].copy_from_slice(&word(i)?);
    }
    let v6 = Ipv6Addr::from(b);
    Some(v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TCP: &str = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 0100007F:0BD1 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 4242 1 0 100 0 0 10 0
   1: 0100007F:0BD1 0100007F:9999 01 00000000:00000000 00:00000000 00000000  1000        0 4243 1 0 100 0 0 10 0";

    #[test]
    fn keeps_listening_sockets_only() {
        let v = parse(TCP);
        assert_eq!(v, vec![Socket { ip: "127.0.0.1".parse().unwrap(), port: 3025, uid: 1000, inode: 4242 }]);
    }

    #[test]
    fn reads_v6_addresses() {
        assert_eq!(addr("00000000000000000000000001000000"), Some("::1".parse().unwrap()));
        assert_eq!(addr("00000000000000000000000000000000"), Some("::".parse().unwrap()));
        assert_eq!(addr("0000000000000000FFFF00000100007F"), Some("127.0.0.1".parse().unwrap()));
        assert_eq!(addr("zz"), None);
    }
}
