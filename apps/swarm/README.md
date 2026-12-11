# Swarm

A torrent client with the basic qBittorrent features and none of the clutter. Paste a magnet link,
search, and play a video while it still downloads.

![Swarm downloads](docs/downloads.png)

- **Add**: magnet links, info hashes, torrent URLs and `.torrent` files. Paste with Ctrl V, drop a
  file on the window, or click a magnet link in the browser: Swarm is the `magnet:` handler, and a
  running Swarm gets the link.
- **Downloads**: name, progress, speed, peers and time left. Pause, resume, remove with or without
  the files, open the folder. Pick the files of a torrent in the details panel.
- **Stream**: Play downloads the file in order and serves it on `127.0.0.1` with seek support.
  [Matinee](../matinee) plays it when it is installed, else the default player. Matinee resumes the
  stream where you stopped, because the link stays the same after a restart.
- **Search**: the Internet Archive (public domain films, music, concerts, software) is built in.
  Add Jackett or Prowlarr as Torznab sources in Settings to search more places.
- **Settings**: download folder, speed limits, seed ratio limit, listen port, player, theme.
- Torrents and their progress stay after a restart. DHT, trackers, UPnP port forwarding and fast
  resume come from [librqbit](https://github.com/ikatson/rqbit).

## Install

```
yay -S soroi-swarm-bin
```

Debian and Ubuntu: `sudo apt install soroi-swarm` from the Soroi apt repository. macOS:
`brew install soroistack/soroi-desktop/swarm`.

## Keys

| Key            | Does                                 |
| -------------- | ------------------------------------ |
| Ctrl V         | Adds a copied magnet link or URL     |
| N              | Focuses the link field               |
| Space          | Pauses or resumes                    |
| Enter          | Plays the main video                 |
| O              | Opens the folder                     |
| Delete         | Removes, asks about the files        |
| Up, Down       | Selects                              |
| Ctrl F, /      | Search                               |
| Ctrl 1, 2, 3   | Downloads, Search, Settings          |

## Files

- `~/.config/swarm/settings`: one `key=value` per line.

  | Key             | Default        | Meaning                                                    |
  | --------------- | -------------- | ---------------------------------------------------------- |
  | `theme`         | `system`       | Color theme                                                |
  | `folder`        | `~/Downloads`  | Folder for new torrents                                    |
  | `down_limit`    | `0`            | Download limit in KB/s, 0 for none                         |
  | `up_limit`      | `0`            | Upload limit in KB/s, 0 for none                           |
  | `port`          | `6881`         | Port for incoming peers. A taken port falls back to a free one |
  | `seed_ratio`    | `0`            | Pauses a torrent when uploaded / size reaches it, 0 seeds on |
  | `player`        | `auto`         | `auto` (Matinee if installed), `matinee` or `system`       |
  | `archive`       | `true`         | Searches the Internet Archive                              |
  | `source`        |                | A Torznab source: `name|url|api key`, one line per source  |
  | `crash_reports` | `true`         | Sends a report to Soroi Errors after a crash               |

- `~/.local/share/swarm/`: the session (torrents and progress), the DHT state and the stream token.

## Develop

```
cargo run -p swarm -- --demo          # made-up torrents and results, nothing downloads
cargo run -p swarm -- 'magnet:?xt=...'
cargo test -p swarm
```
