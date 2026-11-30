//! Published ports of running Docker containers, from `docker ps`.

use std::process::{Command, Stdio};

use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct Container {
    pub id: String,
    pub name: String,
    pub image: String,
    /// The compose project, or empty.
    pub project: String,
    pub workdir: String,
    pub created: String,
    /// (host address, host port)
    pub ports: Vec<(String, u16)>,
}

/// `None` if docker is missing or does not answer.
pub fn read() -> Option<Vec<Container>> {
    if !std::path::Path::new("/var/run/docker.sock").exists() && std::env::var_os("DOCKER_HOST").is_none() {
        return None;
    }
    let out = Command::new("docker").args(["ps", "--format", "{{json .}}"]).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| parse(&String::from_utf8_lossy(&out.stdout)))
}

fn parse(text: &str) -> Vec<Container> {
    text.lines()
        .filter_map(|l| {
            let v: Value = serde_json::from_str(l).ok()?;
            let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
            let labels = s("Labels");
            let label = |k: &str| {
                labels.split(',').find_map(|p| p.strip_prefix(k)?.strip_prefix('=')).unwrap_or_default().to_string()
            };
            Some(Container {
                id: s("ID"),
                name: s("Names"),
                image: s("Image"),
                project: label("com.docker.compose.project"),
                workdir: label("com.docker.compose.project.working_dir"),
                created: s("RunningFor"),
                ports: ports(&s("Ports")),
            })
        })
        .collect()
}

/// "0.0.0.0:8080->80/tcp, [::]:8080->80/tcp, 5432/tcp" gives the published TCP host ports, each once.
fn ports(s: &str) -> Vec<(String, u16)> {
    let mut out: Vec<(String, u16)> = Vec::new();
    for part in s.split(", ") {
        let Some((host, inner)) = part.split_once("->") else { continue };
        if !inner.ends_with("/tcp") {
            continue;
        }
        let Some((addr, range)) = host.rsplit_once(':') else { continue };
        let (a, b) = range.split_once('-').unwrap_or((range, range));
        let (Ok(a), Ok(b)) = (a.parse::<u16>(), b.parse::<u16>()) else { continue };
        for p in a..=b {
            if !out.iter().any(|(_, q)| *q == p) {
                out.push((addr.trim_matches(['[', ']']).to_string(), p));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn published_ports_only() {
        let v = ports(
            "0.0.0.0:8080->80/tcp, [::]:8080->80/tcp, 5432/tcp, 127.0.0.1:9000-9001->9000-9001/tcp, 0.0.0.0:53->53/udp",
        );
        let v: Vec<_> = v.iter().map(|(a, p)| (a.as_str(), *p)).collect();
        assert_eq!(v, vec![("0.0.0.0", 8080), ("127.0.0.1", 9000), ("127.0.0.1", 9001)]);
    }

    #[test]
    fn compose_labels() {
        let l = r#"{"ID":"ab","Names":"shop-db-1","Image":"postgres:17","Labels":"a=b,com.docker.compose.project=shop,c=d","Ports":"127.0.0.1:5433->5432/tcp","RunningFor":"2 hours ago"}"#;
        let c = &parse(l)[0];
        assert_eq!((c.project.as_str(), c.ports[0].1), ("shop", 5433));
    }
}
