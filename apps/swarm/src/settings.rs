use std::path::PathBuf;

use crate::theme::Choice;

/// A Torznab search source, like Jackett or Prowlarr.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub name: String,
    /// The Torznab endpoint, like http://localhost:9117/api/v2.0/indexers/all/results/torznab
    pub url: String,
    pub key: String,
}

/// A built-in search site. The person's own Torznab sources come on top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    Archive,
    PirateBay,
    TorrentsCsv,
    SolidTorrents,
}

impl Engine {
    pub const ALL: [Engine; 4] = [Engine::Archive, Engine::PirateBay, Engine::TorrentsCsv, Engine::SolidTorrents];

    pub fn key(self) -> &'static str {
        match self {
            Engine::Archive => "archive",
            Engine::PirateBay => "piratebay",
            Engine::TorrentsCsv => "torrents_csv",
            Engine::SolidTorrents => "solidtorrents",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Engine::Archive => "Internet Archive",
            Engine::PirateBay => "The Pirate Bay",
            Engine::TorrentsCsv => "Torrents-CSV",
            Engine::SolidTorrents => "SolidTorrents",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Engine::Archive => "Public domain films, music, software",
            Engine::PirateBay => "Large general index",
            Engine::TorrentsCsv => "Open database of torrents with seeders",
            Engine::SolidTorrents => "General index, also known as Bitsearch",
        }
    }

    fn from_key(s: &str) -> Option<Engine> {
        Engine::ALL.into_iter().find(|e| e.key() == s)
    }
}

/// Where Play opens a stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Player {
    /// The default app for the file's type.
    System,
    /// An installed app, by its desktop file name, like mpv.desktop.
    App(String),
    /// A command. Swarm adds the stream link at the end.
    Command(String),
}

impl Player {
    fn key(&self) -> &str {
        match self {
            Player::System => "system",
            Player::App(id) | Player::Command(id) => id,
        }
    }

    fn from_key(s: &str) -> Player {
        match s {
            "" | "system" | "auto" => Player::System,
            s if s.ends_with(".desktop") => Player::App(s.into()),
            s => Player::Command(s.into()),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: Choice,
    /// Sends a report to Soroi Errors after a crash. Bug reports are always sent by hand.
    pub crash_reports: bool,
    /// Where new torrents download to.
    pub folder: PathBuf,
    /// KiB per second. 0 means no limit.
    pub down_limit: u32,
    pub up_limit: u32,
    /// The port other peers connect to.
    pub port: u16,
    /// Stops seeding when uploaded / size reaches this. 0 seeds until you pause.
    pub seed_ratio: f32,
    pub player: Player,
    /// Built-in search sites that are turned off.
    pub engines_off: Vec<Engine>,
    pub sources: Vec<Source>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: Choice::System,
            crash_reports: true,
            folder: dirs::download_dir().or_else(|| dirs::home_dir().map(|h| h.join("Downloads"))).unwrap_or_default(),
            down_limit: 0,
            up_limit: 0,
            port: 6881,
            seed_ratio: 0.0,
            player: Player::System,
            engines_off: Vec::new(),
            sources: Vec::new(),
        }
    }
}

pub fn dir() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("swarm"))
}

fn path() -> Option<PathBuf> {
    Some(dir()?.join("settings"))
}

impl Settings {
    pub fn engine(&self, e: Engine) -> bool {
        !self.engines_off.contains(&e)
    }

    pub fn set_engine(&mut self, e: Engine, on: bool) {
        self.engines_off.retain(|x| *x != e);
        if !on {
            self.engines_off.push(e);
        }
    }

    pub fn engines(&self) -> Vec<Engine> {
        Engine::ALL.into_iter().filter(|e| self.engine(*e)).collect()
    }

    pub fn load() -> Settings {
        let text = path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        Settings::parse(&text)
    }

    /// Unknown keys are skipped, so settings files from other versions still load.
    fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let v = v.trim();
            match k.trim() {
                "theme" => s.theme = Choice::from_key(v).unwrap_or(s.theme),
                "crash_reports" => s.crash_reports = v != "false",
                "folder" if !v.is_empty() => s.folder = PathBuf::from(v),
                "down_limit" => s.down_limit = v.parse().unwrap_or(0),
                "up_limit" => s.up_limit = v.parse().unwrap_or(0),
                "port" => s.port = v.parse().unwrap_or(s.port),
                "seed_ratio" => s.seed_ratio = v.parse::<f32>().unwrap_or(0.0).max(0.0),
                "player" => s.player = Player::from_key(v),
                "archive" | "piratebay" | "torrents_csv" | "solidtorrents" => {
                    if let Some(e) = Engine::from_key(k.trim()) {
                        s.set_engine(e, v != "false");
                    }
                }
                "source" => {
                    let mut parts = v.splitn(3, '|').map(str::trim);
                    let (name, url, key) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next());
                    if !name.is_empty() && !url.is_empty() {
                        s.sources.push(Source { name: name.into(), url: url.into(), key: key.unwrap_or("").into() });
                    }
                }
                _ => {}
            }
        }
        s
    }

    fn serialize(&self) -> String {
        let mut out = format!(
            "theme={}\ncrash_reports={}\nfolder={}\ndown_limit={}\nup_limit={}\nport={}\nseed_ratio={}\nplayer={}\n",
            self.theme.key(),
            self.crash_reports,
            self.folder.display(),
            self.down_limit,
            self.up_limit,
            self.port,
            self.seed_ratio,
            self.player.key(),
        );
        for e in Engine::ALL {
            out.push_str(&format!("{}={}\n", e.key(), self.engine(e)));
        }
        for src in &self.sources {
            out.push_str(&format!("source={}|{}|{}\n", src.name, src.url, src.key));
        }
        out
    }

    pub fn save(&self) {
        let Some(p) = path() else { return };
        let write = || -> std::io::Result<()> {
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(&p, self.serialize())
        };
        if let Err(e) = write() {
            eprintln!("swarm: cannot save settings to {}: {e}", p.display());
            soroi_desktop_report::capture(&e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Palette;

    #[test]
    fn settings_round_trip() {
        let s = Settings {
            theme: Choice::Fixed(Palette::Nord),
            crash_reports: false,
            folder: PathBuf::from("/tmp/dl"),
            down_limit: 500,
            up_limit: 100,
            port: 51413,
            seed_ratio: 1.5,
            player: Player::Command("mpv --force-window".into()),
            engines_off: vec![Engine::Archive, Engine::SolidTorrents],
            sources: vec![Source { name: "Jackett".into(), url: "http://localhost:9117/x".into(), key: "abc".into() }],
        };
        assert_eq!(Settings::parse(&s.serialize()), s);
        assert_eq!(Settings::parse("theme=neon\nfoo=bar\nsource=|nope"), Settings::default());
        assert_eq!(Settings::parse("player=auto").player, Player::System);
        assert_eq!(Settings::parse("player=vlc.desktop").player, Player::App("vlc.desktop".into()));
    }
}
