//! Search over the Internet Archive and the person's Torznab sources (Jackett, Prowlarr).
//! Each source runs on its own thread and sends its hits when they are in.

use std::sync::mpsc::Sender;
use std::time::Duration;

use eframe::egui;
use quick_xml::Reader;
use quick_xml::events::Event as X;
use serde_json::Value;

use crate::fmt;
use crate::settings::Source;

pub const ARCHIVE: &str = "Internet Archive";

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
pub fn spawn(ctx: &egui::Context, tx: &Sender<Reply>, search: u64, query: &str, archive: bool, sources: &[Source]) {
    let mut jobs: Vec<(String, Job)> = Vec::new();
    if archive {
        let q = query.to_string();
        jobs.push((ARCHIVE.into(), Box::new(move || internet_archive(&q))));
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
                source: ARCHIVE.into(),
                link: format!("https://archive.org/download/{id}/{id}_archive.torrent"),
                note,
            })
        })
        .collect())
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
}
