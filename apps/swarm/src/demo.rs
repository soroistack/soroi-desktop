//! Made-up torrents and search hits for screenshots. Only public domain and free titles.

use std::path::PathBuf;

use crate::model::{File, Pending, Snapshot, State, Torrent};
use crate::search::Hit;
use crate::settings::Engine;

const GB: u64 = 1024 * 1024 * 1024;
const MB: u64 = 1024 * 1024;

fn file(idx: usize, path: &str, len: u64, frac: f64) -> File {
    File { idx, path: path.into(), len, done: (len as f64 * frac) as u64, selected: true, missing: false }
}

#[allow(clippy::too_many_arguments)]
fn torrent(
    id: usize,
    name: &str,
    state: State,
    frac: f64,
    down: f64,
    up: f64,
    peers: u32,
    files: Vec<File>,
) -> Torrent {
    let total: u64 = files.iter().filter(|f| f.selected).map(|f| f.len).sum();
    Torrent {
        id,
        hash: format!("{:040x}", id * 7919),
        name: name.into(),
        state,
        error: None,
        done: (total as f64 * frac) as u64,
        total,
        uploaded: (total as f64 * frac * 0.4) as u64,
        down,
        up,
        peers,
        seeds: peers * 2 / 3,
        folder: PathBuf::from("/home/you/Downloads"),
        files,
    }
}

pub fn snapshot() -> Snapshot {
    let mut series = vec![
        file(0, "The Twilight Zone Collection/S01E01 Where Is Everybody.mkv", 720 * MB, 1.0),
        file(1, "The Twilight Zone Collection/S01E02 One for the Angels.mkv", 690 * MB, 0.82),
        file(2, "The Twilight Zone Collection/S01E03 Mr. Denton on Doomsday.mkv", 705 * MB, 0.1),
        file(3, "The Twilight Zone Collection/S01E04 The Sixteen-Millimeter Shrine.mkv", 712 * MB, 0.0),
        file(4, "The Twilight Zone Collection/cover.jpg", 2 * MB, 1.0),
        file(5, "The Twilight Zone Collection/notes.txt", 4096, 1.0),
    ];
    series[3].selected = false;
    let torrents = vec![
        torrent(
            6,
            "Night of the Living Dead (1968)",
            State::Downloading,
            0.64,
            6.8 * MB as f64,
            410.0 * 1024.0,
            48,
            vec![file(
                0,
                "Night of the Living Dead (1968)/Night.of.the.Living.Dead.1968.1080p.mkv",
                4 * GB + 300 * MB,
                0.64,
            )],
        ),
        torrent(
            5,
            "The Twilight Zone Collection",
            State::Downloading,
            0.48,
            2.1 * MB as f64,
            96.0 * 1024.0,
            17,
            series,
        ),
        torrent(
            4,
            "Sintel 4K",
            State::Seeding,
            1.0,
            0.0,
            1.2 * MB as f64,
            9,
            vec![
                file(0, "Sintel 4K/sintel-2160p.mp4", 3 * GB + 600 * MB, 1.0),
                file(1, "Sintel 4K/sintel.srt", 40 * 1024, 1.0),
            ],
        ),
        torrent(
            3,
            "Ubuntu 26.04 Desktop amd64",
            State::Paused,
            0.31,
            0.0,
            0.0,
            0,
            vec![file(0, "ubuntu-26.04-desktop-amd64.iso", 6 * GB, 0.31)],
        ),
        torrent(
            2,
            "Big Buck Bunny",
            State::Done,
            1.0,
            0.0,
            0.0,
            0,
            vec![file(0, "Big Buck Bunny/bbb_sunflower_1080p_60fps.mp4", 355 * MB, 1.0)],
        ),
        torrent(
            1,
            "Charlie Chaplin - The Kid (1921)",
            State::Done,
            1.0,
            0.0,
            0.0,
            0,
            vec![file(0, "The Kid (1921).mp4", GB + 100 * MB, 1.0)],
        ),
    ];
    Snapshot {
        down: torrents.iter().map(|t| t.down).sum(),
        up: torrents.iter().map(|t| t.up).sum(),
        torrents,
        pending: vec![Pending { key: 1, name: "Debian 13 netinst".into() }],
        error: None,
        ready: true,
    }
}

pub fn hits() -> Vec<Hit> {
    let hit = |title: &str, size: u64, seeds: Option<u32>, source: &str, note: &str| Hit {
        title: title.into(),
        size: Some(size),
        seeds,
        peers: seeds.map(|s| s + 7),
        source: source.into(),
        link: format!("magnet:?xt=urn:btih:0000000000000000000000000000000000000000&dn={}", crate::fmt::encode(title)),
        note: note.into(),
    };
    vec![
        hit(
            "Night of the Living Dead (1968) 1080p Restored",
            4 * GB + 300 * MB,
            Some(412),
            "Jackett",
            "Public Domain Torrents",
        ),
        hit("Night of the Living Dead", GB + 700 * MB, None, Engine::Archive.label(), "Video · 1968 · 2.4M downloads"),
        hit(
            "Night of the Living Dead (1968) Colorized",
            2 * GB + 100 * MB,
            Some(57),
            "Jackett",
            "Public Domain Torrents",
        ),
        hit(
            "Night of the Living Dead - Original Radio Drama",
            210 * MB,
            None,
            Engine::Archive.label(),
            "Audio · 1968 · 38k downloads",
        ),
        hit("Night Tide (1961)", 980 * MB, None, Engine::Archive.label(), "Video · 1961 · 91k downloads"),
        hit("Night of the Living Dead Commentary Track", 140 * MB, Some(6), "Jackett", "Public Domain Torrents"),
    ]
}
