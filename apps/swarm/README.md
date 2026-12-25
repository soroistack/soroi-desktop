# Swarm

A torrent client with the basic qBittorrent features and none of the clutter. Paste a magnet link,
search, and play a video while it still downloads.

![Swarm downloads](docs/downloads.png)

- **Add**: magnet links, info hashes, torrent URLs and `.torrent` files. Paste with Ctrl V, drop a
  file on the window, or click a magnet link in the browser: Swarm is the `magnet:` handler, and a
  running Swarm gets the link.
- **Downloads**: name, progress, speed, peers and time left. Pause, resume, remove with or without
  the files, open the folder. Pick the files of a torrent in the details panel.
- **Deleted files**: when you delete the files of a torrent, it stops and says so. It downloads again
  only when you click Download again. Files that come back, for example from the trash, are checked.
- **Stream**: Play downloads the file in order and serves it on `127.0.0.1` with seek support.
  It opens in the system default video player, or in any installed player or command you pick in
  Settings. The link stays the same after a restart, so players like [Matinee](../matinee) resume
  where you stopped.
- **Search**: results come in as you type. The sites qBittorrent ships plugins for that answer
  without a bot check are built in: The Pirate Bay, Torrents-CSV and SolidTorrents, plus the
  Internet Archive. Turn each one on or off, and add Jackett or Prowlarr as Torznab sources in
  Settings to search more places.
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

? or F1 shows all shortcuts in the app.

| Key                | Does                                              |
| ------------------ | ------------------------------------------------- |
| Ctrl 1, 2, 3       | Downloads, Search, Settings                       |
| Ctrl Tab           | Next page                                         |
| Ctrl F, /          | Search                                            |
| Ctrl L             | Focuses the link field                            |
| Ctrl V             | Adds a copied magnet link or URL                  |
| Up, Down, J, K     | Selects a torrent or a search result              |
| Home, End          | First, last                                       |
| Enter, P           | Downloads: plays. Search: Enter downloads, P plays |
| Space              | Pauses or resumes                                 |
| Shift Space        | Pauses all, or resumes all                        |
| O                  | Opens the folder                                  |
| C                  | Copies the magnet link                            |
| Delete             | Removes: Enter keeps the files, D deletes them    |
| F                  | Next filter: All, Downloading, Done               |
| Down in the search field | Moves to the results                        |
| Esc                | Clears the selection, or goes back to the search field |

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
  | `player`        | `system`       | `system`, a desktop file like `mpv.desktop`, or a command  |
  | `archive`       | `true`         | Searches the Internet Archive                              |
  | `piratebay`     | `true`         | Searches The Pirate Bay                                    |
  | `torrents_csv`  | `true`         | Searches Torrents-CSV                                      |
  | `solidtorrents` | `true`         | Searches SolidTorrents                                     |
  | `source`        |                | A Torznab source: `name|url|api key`, one line per source  |
  | `crash_reports` | `true`         | Sends a report to Soroi Errors after a crash               |

- `~/.local/share/swarm/`: the session (torrents and progress), torrents with deleted files, the DHT
  state and the stream token.

## Develop

```
cargo run -p swarm -- --demo          # made-up torrents and results, nothing downloads
cargo run -p swarm -- 'magnet:?xt=...'
cargo test -p swarm
```
