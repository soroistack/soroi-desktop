//! Search over the built-in sites (the ones qBittorrent ships plugins for, plus the Internet Archive)
//! and the person's Torznab sources (Jackett, Prowlarr).
//! Each source runs on its own thread and sends its hits when they are in.

use std::sync::mpsc::Sender;
use std::time::Duration;

use eframe::egui;
use quick_xml::Reader;
use quick_xml::events::Event as X;
use serde_json::Value;

use crate::fmt;
use crate::settings::{Engine, Source};

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub title: String,
    pub size: Option<u64>,
    pub seeds: Option<u32>,
    pub peers: Option<u32>,
    pub source: String,
    /// A magnet link or a .torrent URL.
    pub link: String,
    /// One short fact, like the year or the download count.
    pub note: String,
}

impl Hit {
    /// Tells hits apart. Two sources can send the same link.
    pub fn key(&self) -> String {
        format!("{}\n{}", self.source, self.link)
    }
}

pub enum Reply {
    Hits { search: u64, source: String, hits: Vec<Hit> },
    Failed { search: u64, source: String, error: String },
}

type Job = Box<dyn FnOnce() -> Result<Vec<Hit>, String> + Send>;

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent(concat!("Swarm/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

/// Starts one search. `search` tags the replies, so late replies of an old search are dropped.
pub fn spawn(
    ctx: &egui::Context,
    tx: &Sender<Reply>,
    search: u64,
    query: &str,
    engines: &[Engine],
    sources: &[Source],
) {
    let mut jobs: Vec<(String, Job)> = Vec::new();
    for e in engines {
        let q = query.to_string();
        let job: Job = match e {
            Engine::Archive => Box::new(move || internet_archive(&q)),
            Engine::PirateBay => Box::new(move || pirate_bay(&q)),
            Engine::TorrentsCsv => Box::new(move || torrents_csv(&q)),
            Engine::SolidTorrents => Box::new(move || solid_torrents(&q)),
        };
        jobs.push((e.label().into(), job));
    }
    for s in sources {
        let (q, s2) = (query.to_string(), s.clone());
        jobs.push((s.name.clone(), Box::new(move || torznab(&s2, &q))));
    }
    for (source, job) in jobs {
        let (ctx, tx) = (ctx.clone(), tx.clone());
        std::thread::spawn(move || {
            let reply = match job() {
                Ok(hits) => Reply::Hits { search, source, hits },
                Err(error) => Reply::Failed { search, source, error },
            };
            let _ = tx.send(reply);
            ctx.request_repaint();
        });
    }
}

fn get(url: &str) -> Result<String, String> {
    let mut res = agent().get(url).call().map_err(|e| e.to_string())?;
    res.body_mut().read_to_string().map_err(|e| e.to_string())
}

fn internet_archive(query: &str) -> Result<Vec<Hit>, String> {
    // Title matches only: a full-text match also finds crawl data and unrelated uploads.
    let q = format!(
        "title:({query}) AND mediatype:(movies OR audio OR etree OR software) AND -access-restricted-item:true"
    );
    let url = format!(
        "https://archive.org/advancedsearch.php?q={}&fl[]=identifier&fl[]=title&fl[]=item_size&fl[]=downloads&fl[]=year&fl[]=mediatype&sort[]=downloads+desc&rows=50&output=json",
        fmt::encode(&q)
    );
    parse_archive(&get(&url)?)
}

fn parse_archive(body: &str) -> Result<Vec<Hit>, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let docs = v["response"]["docs"].as_array().ok_or("the Internet Archive sent no results")?;
    let num = |d: &Value, k: &str| d[k].as_u64().or_else(|| d[k].as_str()?.parse().ok());
    Ok(docs
        .iter()
        .filter_map(|d| {
            let id = d["identifier"].as_str()?;
            let kind = d["mediatype"].as_str().unwrap_or("");
            let mut note = match kind {
                "movies" => "Video".to_string(),
                "audio" | "etree" => "Audio".into(),
                "texts" => "Text".into(),
                "software" => "Software".into(),
                "image" => "Images".into(),
                _ => String::new(),
            };
            if let Some(y) = num(d, "year") {
                note = if note.is_empty() { y.to_string() } else { format!("{note} · {y}") };
            }
            if let Some(n) = num(d, "downloads") {
                note = format!("{note} · {} downloads", fmt::count(n)).trim_start_matches(" · ").to_string();
            }
            Some(Hit {
                title: d["title"].as_str().unwrap_or(id).to_string(),
                size: num(d, "item_size"),
                seeds: None,
                peers: None,
                source: Engine::Archive.label().into(),
                link: format!("https://archive.org/download/{id}/{id}_archive.torrent"),
                note,
            })
        })
        .collect())
}

/// Public trackers for magnet links built from a bare info hash. The list qBittorrent's plugin uses.
const TRACKERS: &[&str] = &[
    "udp://tracker.opentrackr.org:1337/announce",
    "udp://open.stealth.si:80/announce",
    "udp://tracker.torrent.eu.org:451/announce",
    "udp://exodus.desync.com:6969/announce",
    "udp://tracker.openbittorrent.com:6969/announce",
];

fn magnet(hash: &str, name: &str) -> String {
    let mut m = format!("magnet:?xt=urn:btih:{hash}&dn={}", fmt::encode(name));
    for t in TRACKERS {
        m.push_str("&tr=");
        m.push_str(&fmt::encode(t));
    }
    m
}

/// "Nov 2025" from a unix time.
fn month(unix: u64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    // Civil from days, after Howard Hinnant.
    let z = (unix / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{} {y}", MONTHS[(m - 1) as usize])
}

fn pirate_bay(query: &str) -> Result<Vec<Hit>, String> {
    parse_pirate_bay(&get(&format!("https://apibay.org/q.php?q={}", fmt::encode(query)))?)
}

fn parse_pirate_bay(body: &str) -> Result<Vec<Hit>, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let rows = v.as_array().ok_or("The Pirate Bay sent no results")?;
    let num = |d: &Value, k: &str| d[k].as_str().and_then(|s| s.parse::<u64>().ok()).or_else(|| d[k].as_u64());
    Ok(rows
        .iter()
        .filter_map(|d| {
            let hash = d["info_hash"].as_str()?;
            // An empty search answers with one row of zeros.
            if hash.bytes().all(|b| b == b'0') {
                return None;
            }
            let name = d["name"].as_str()?;
            Some(Hit {
                title: name.into(),
                size: num(d, "size"),
                seeds: num(d, "seeders").map(|n| n as u32),
                peers: num(d, "leechers").map(|n| n as u32),
                source: Engine::PirateBay.label().into(),
                link: magnet(hash, name),
                note: num(d, "added").filter(|t| *t > 0).map(month).unwrap_or_default(),
            })
        })
        .collect())
}

fn torrents_csv(query: &str) -> Result<Vec<Hit>, String> {
    parse_torrents_csv(&get(&format!("https://torrents-csv.com/service/search?size=100&q={}", fmt::encode(query)))?)
}

fn parse_torrents_csv(body: &str) -> Result<Vec<Hit>, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let rows = v["torrents"].as_array().ok_or("Torrents-CSV sent no results")?;
    Ok(rows
        .iter()
        .filter_map(|d| {
            let (hash, name) = (d["infohash"].as_str()?, d["name"].as_str()?);
            Some(Hit {
                title: name.into(),
                size: d["size_bytes"].as_u64(),
                seeds: d["seeders"].as_u64().map(|n| n as u32),
                peers: d["leechers"].as_u64().map(|n| n as u32),
                source: Engine::TorrentsCsv.label().into(),
                link: magnet(hash, name),
                note: d["created_unix"].as_u64().filter(|t| *t > 0).map(month).unwrap_or_default(),
            })
        })
        .collect())
}

fn solid_torrents(query: &str) -> Result<Vec<Hit>, String> {
    parse_solid_torrents(&get(&format!("https://solidtorrents.to/search?q={}&sort=seeders", fmt::encode(query)))?)
}

/// Decodes the few entities the result pages use.
fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 1..];
        match tail.find(';').filter(|n| *n <= 8).and_then(|n| Some((entity(&tail[..n])?, n))) {
            Some((c, n)) => {
                out.push(c);
                rest = &tail[n + 1..];
            }
            None => {
                out.push('&');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The text between `start` and the next `end` after it.
fn between<'a>(s: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let i = s.find(start)? + start.len();
    Some(&s[i..i + s[i..].find(end)?])
}

/// "16.25 GB" to bytes.
fn parse_size(s: &str) -> Option<u64> {
    let (n, unit) = s.trim().split_once(' ')?;
    let n: f64 = n.replace(',', "").parse().ok()?;
    let mul = match unit.trim().to_ascii_uppercase().as_str() {
        "B" | "BYTES" => 1.0,
        "KB" | "KIB" => 1024.0,
        "MB" | "MIB" => 1024f64.powi(2),
        "GB" | "GIB" => 1024f64.powi(3),
        "TB" | "TIB" => 1024f64.powi(4),
        _ => return None,
    };
    Some((n * mul) as u64)
}

/// Reads the result cards of the SolidTorrents (Bitsearch) search page. The site has no API.
fn parse_solid_torrents(body: &str) -> Result<Vec<Hit>, String> {
    let mut hits = Vec::new();
    for card in body.split("torrent-result-card").skip(1) {
        let Some(title) = between(card, "data-listed-torrent=", "</a>").and_then(|s| s.split_once('>')) else {
            continue;
        };
        let Some(link) = between(card, "href=\"magnet:", "\"") else { continue };
        let num = |field: &str| {
            between(card, &format!("data-swarm-field=\"{field}\">"), "<").and_then(|s| s.trim().parse::<u32>().ok())
        };
        let size =
            between(card, "fa-download\"></i>", "</span>").and_then(|s| s.rsplit('>').next()).and_then(parse_size);
        let date = between(card, "fa-calendar\"></i>", "</span>").and_then(|s| s.rsplit('>').next()).unwrap_or("");
        hits.push(Hit {
            title: unescape(title.1.trim()),
            size,
            seeds: num("seeders"),
            peers: num("leechers"),
            source: Engine::SolidTorrents.label().into(),
            link: format!("magnet:{}", unescape(link)),
            note: date.trim().to_string(),
        });
    }
    if hits.is_empty() && !body.contains("torrent-results") && !body.contains("No results") {
        return Err("the page changed, Swarm cannot read it".into());
    }
    Ok(hits)
}

fn torznab(src: &Source, query: &str) -> Result<Vec<Hit>, String> {
    let base = src.url.trim_end_matches('/');
    let base =
        if base.ends_with("/api") || base.contains("torznab") { base.to_string() } else { format!("{base}/api") };
    let sep = if base.contains('?') { '&' } else { '?' };
    let url = format!("{base}{sep}t=search&apikey={}&q={}", fmt::encode(&src.key), fmt::encode(query));
    parse_torznab(&get(&url)?, &src.name)
}

fn entity(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => {
            let n = name.strip_prefix('#')?;
            let code = match n.strip_prefix('x') {
                Some(h) => u32::from_str_radix(h, 16).ok()?,
                None => n.parse().ok()?,
            };
            char::from_u32(code)
        }
    }
}

fn parse_torznab(body: &str, source: &str) -> Result<Vec<Hit>, String> {
    let mut r = Reader::from_str(body);
    let mut hits = Vec::new();
    let mut item: Option<Hit> = None;
    let mut field = String::new();
    let mut text = String::new();
    let mut error: Option<String> = None;
    loop {
        match r.read_event().map_err(|e| e.to_string())? {
            X::Eof => break,
            X::Start(e) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                if name == "item" {
                    item = Some(Hit {
                        title: String::new(),
                        size: None,
                        seeds: None,
                        peers: None,
                        source: source.into(),
                        link: String::new(),
                        note: String::new(),
                    });
                }
                field = name;
                text.clear();
            }
            X::Empty(e) => {
                let name = e.name();
                let attr = |k: &[u8]| {
                    e.attributes()
                        .flatten()
                        .find(|a| a.key.as_ref() == k)
                        .and_then(|a| Some(a.normalized_value(quick_xml::XmlVersion::Implicit1_0).ok()?.into_owned()))
                };
                if name.as_ref() == b"error" {
                    error = attr(b"description");
                }
                let Some(h) = item.as_mut() else { continue };
                match name.as_ref() {
                    b"torznab:attr" | b"newznab:attr" => {
                        let (k, v) = (attr(b"name").unwrap_or_default(), attr(b"value").unwrap_or_default());
                        match k.as_str() {
                            "seeders" => h.seeds = v.parse().ok(),
                            "peers" => h.peers = v.parse().ok(),
                            "size" if h.size.is_none() => h.size = v.parse().ok(),
                            "magneturl" if !v.is_empty() => h.link = v,
                            _ => {}
                        }
                    }
                    b"enclosure" if h.link.is_empty() => h.link = attr(b"url").unwrap_or_default(),
                    _ => {}
                }
            }
            X::Text(t) => text.push_str(&t.decode().map_err(|e| e.to_string())?),
            X::CData(t) => text.push_str(&t.decode().map_err(|e| e.to_string())?),
            X::GeneralRef(g) => {
                if let Some(c) = g.decode().ok().and_then(|n| entity(&n)) {
                    text.push(c);
                }
            }
            X::End(e) => {
                let name = e.name();
                if name.as_ref() == b"item" {
                    if let Some(h) = item.take().filter(|h| !h.link.is_empty() && !h.title.is_empty()) {
                        hits.push(h);
                    }
                } else if let Some(h) = item.as_mut() {
                    let v = text.trim().to_string();
                    match name.as_ref() {
                        b"title" => h.title = v,
                        b"size" => h.size = v.parse().ok(),
                        b"link" if h.link.is_empty() || !h.link.starts_with("magnet:") => {
                            if !v.is_empty() {
                                h.link = v;
                            }
                        }
                        b"jackettindexer" | b"prowlarrindexer" if !v.is_empty() => h.note = v,
                        b"pubDate" if h.note.is_empty() => {
                            h.note = v.split(' ').skip(1).take(3).collect::<Vec<_>>().join(" ")
                        }
                        _ => {}
                    }
                }
                text.clear();
                field.clear();
            }
            _ => {}
        }
    }
    match error {
        Some(e) if hits.is_empty() => Err(e),
        _ => Ok(hits),
    }
}

/// Most seeds first. Hits without a seed count keep their place after the ones with one.
pub fn sort(hits: &mut [Hit]) {
    hits.sort_by_key(|h| std::cmp::Reverse(h.seeds.map_or(0, |s| s as u64 + 1)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_torznab() {
        let xml = r#"<?xml version="1.0"?><rss xmlns:torznab="http://torznab.com/schemas/2015/feed"><channel>
            <item><title>Night of the Living Dead &amp; More</title><link>http://x/dl/1.torrent</link>
            <size>734003200</size><pubDate>Thu, 01 Oct 1968 00:00:00 +0000</pubDate>
            <torznab:attr name="seeders" value="42"/><torznab:attr name="peers" value="50"/>
            <torznab:attr name="magneturl" value="magnet:?xt=urn:btih:abc"/></item>
            <item><title>No link</title></item>
            </channel></rss>"#;
        let hits = parse_torznab(xml, "Jackett").unwrap();
        assert_eq!(hits.len(), 1);
        let h = &hits[0];
        assert_eq!(h.title, "Night of the Living Dead & More");
        assert_eq!(h.size, Some(734_003_200));
        assert_eq!(h.seeds, Some(42));
        assert_eq!(h.link, "magnet:?xt=urn:btih:abc");
        assert_eq!(h.note, "01 Oct 1968");
        let err = parse_torznab(r#"<error code="100" description="Invalid API Key"/>"#, "J");
        assert_eq!(err, Err("Invalid API Key".into()));
    }

    #[test]
    fn reads_archive() {
        let body = r#"{"response":{"docs":[{"identifier":"night_of_the_living_dead","title":"Night of the Living Dead","item_size":"1234","downloads":250000,"year":"1968","mediatype":"movies"}]}}"#;
        let hits = parse_archive(body).unwrap();
        assert_eq!(hits[0].size, Some(1234));
        assert_eq!(hits[0].note, "Video · 1968 · 250k downloads");
        assert!(hits[0].link.ends_with("night_of_the_living_dead_archive.torrent"));
    }

    #[test]
    fn reads_pirate_bay() {
        let body = r#"[{"id":"1","name":"Ubuntu 22.04 LTS","info_hash":"2C6B6858D61DA9543D4231A71DB4B1C9264B0685","leechers":"11","seeders":"34","size":"3654957056","added":"1652877231"}]"#;
        let hits = parse_pirate_bay(body).unwrap();
        assert_eq!(hits[0].seeds, Some(34));
        assert_eq!(hits[0].size, Some(3_654_957_056));
        assert_eq!(hits[0].note, "May 2022");
        assert!(
            hits[0].link.starts_with("magnet:?xt=urn:btih:2C6B6858D61DA9543D4231A71DB4B1C9264B0685&dn=Ubuntu%2022.04")
        );
        let none =
            r#"[{"id":"0","name":"No results returned","info_hash":"0000000000000000000000000000000000000000"}]"#;
        assert!(parse_pirate_bay(none).unwrap().is_empty());
    }

    #[test]
    fn reads_torrents_csv() {
        let body = r#"{"torrents":[{"infohash":"232cd67eb3ffbd7c37bf9ec3ee887417e5ae1ee6","name":"Ubuntu Linux Bible","size_bytes":8554738,"created_unix":1784214068,"seeders":23,"leechers":0}]}"#;
        let hits = parse_torrents_csv(body).unwrap();
        assert_eq!((hits[0].seeds, hits[0].peers, hits[0].size), (Some(23), Some(0), Some(8_554_738)));
        assert_eq!(hits[0].source, "Torrents-CSV");
    }

    #[test]
    fn reads_solid_torrents() {
        let body = r#"<div class="torrent-results"><div class="torrent-result-card x">
            <a href="/torrent/65e" data-listed-torrent="65e" class="hover">
                ubuntu-budgie &amp; more
            </a></h3>
            <span><i class="fas fa-download"></i>
                <span>16.25 GB</span></span>
            <span><i class="fas fa-calendar"></i>
                <span>3/2/2024</span></span>
            <span data-swarm-id="65e" data-swarm-field="seeders">7</span>
            <span data-swarm-id="65e" data-swarm-field="leechers">2</span>
            <a href="magnet:?xt&#x3D;urn:btih:2E5D&amp;dn&#x3D;x">Magnet</a></div></div>"#;
        let hits = parse_solid_torrents(body).unwrap();
        let h = &hits[0];
        assert_eq!(h.title, "ubuntu-budgie & more");
        assert_eq!(h.link, "magnet:?xt=urn:btih:2E5D&dn=x");
        assert_eq!((h.seeds, h.peers), (Some(7), Some(2)));
        assert_eq!(h.size, Some(17_448_304_640));
        assert_eq!(h.note, "3/2/2024");
        assert!(parse_solid_torrents("<html>blocked</html>").is_err());
    }
}
