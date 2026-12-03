//! Parsers for the macOS scanner. They build everywhere, so the tests also run on Linux.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::collections::HashMap;
use std::net::IpAddr;

use super::sockets::Socket;

/// `lsof -F pun` prints `p<pid>`, `u<uid>`, then `f<fd>` and `n<addr>:<port>` per socket.
pub fn parse_lsof(text: &str) -> (Vec<Socket>, HashMap<u64, Vec<i32>>) {
    let mut socks: Vec<Socket> = Vec::new();
    let mut owners: HashMap<u64, Vec<i32>> = HashMap::new();
    let (mut pid, mut uid) = (0i32, 0u32);
    for line in text.lines() {
        let (tag, val) = line.split_at(line.len().min(1));
        match tag {
            "p" => pid = val.parse().unwrap_or(0),
            "u" => uid = val.parse().unwrap_or(0),
            "n" => {
                let Some((ip, port)) = val.rsplit_once(':') else { continue };
                let Ok(port) = port.parse::<u16>() else { continue };
                let ip = ip.trim_start_matches('[').trim_end_matches(']');
                let ip: IpAddr = if ip == "*" {
                    IpAddr::from([0, 0, 0, 0])
                } else {
                    ip.parse().unwrap_or(IpAddr::from([0, 0, 0, 0]))
                };
                let inode = match socks.iter().find(|s| s.ip == ip && s.port == port) {
                    Some(s) => s.inode,
                    None => {
                        let inode = socks.len() as u64 + 1;
                        socks.push(Socket { ip, port, uid, inode });
                        inode
                    }
                };
                let v = owners.entry(inode).or_default();
                if !v.contains(&pid) {
                    v.push(pid);
                }
            }
            _ => {}
        }
    }
    (socks, owners)
}

pub fn parse_procargs(buf: &[u8]) -> Vec<String> {
    let Some(argc) = buf.get(..4).map(|b| i32::from_ne_bytes([b[0], b[1], b[2], b[3]])) else { return Vec::new() };
    let mut parts = buf[4..].split(|&b| b == 0).filter(|p| !p.is_empty());
    parts.next();
    parts.take(argc.max(0) as usize).map(|a| String::from_utf8_lossy(a).into_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_lsof() {
        let text = "p501\nu501\nf12\nn127.0.0.1:3000\nf13\nn[::1]:3000\np777\nu501\nf4\nn127.0.0.1:3000\nf5\nn*:5432\n";
        let (socks, owners) = parse_lsof(text);
        assert_eq!(socks.len(), 3);
        assert_eq!(socks[0].port, 3000);
        assert_eq!(socks[1].ip, "::1".parse::<IpAddr>().unwrap());
        assert_eq!(socks[2].port, 5432);
        assert_eq!(owners[&socks[0].inode], vec![501, 777]);
    }

    #[test]
    fn reads_procargs() {
        let mut buf = 2i32.to_ne_bytes().to_vec();
        buf.extend_from_slice(b"/usr/bin/node\0\0\0node\0server.js\0PATH=/bin\0");
        assert_eq!(parse_procargs(&buf), vec!["node", "server.js"]);
    }
}
