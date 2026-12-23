# Jukebox

A small player for Spotify that you can use without a mouse. It controls the music on your Spotify
Connect devices, or the Spotify client that runs on this computer. It does not play sound itself.

![The home page with made-up music](docs/home.png)

- **Home**: what played lately, your top songs and artists, their latest records, and new albums on Spotify.
  Spotify keeps Discover Weekly and Daily Mix for its own apps, so they are not here.
- **Now playing**: the cover, the controls, the volume and the queue. Enter skips to a song in the queue.
- **Search**: songs and albums, as you type.
- **Playlists and liked songs**: play from any song, save or remove one.
- **Devices**: move the music to another computer, phone or speaker.
- **Without a sign-in**, or without Premium, it controls the Spotify client on this computer
  (over MPRIS, Linux only): play, pause, skip, seek, volume, shuffle and repeat.

Jukebox uses only the official Spotify Web API. It is not made or approved by Spotify.

## Connect Spotify

Spotify wants each person to have their own free key (a client ID), and the owner needs Premium. The first
start opens a guide:

1. Make an app on the [Spotify dashboard](https://developer.spotify.com/dashboard). The guide has each value to copy,
   with the redirect URI `http://127.0.0.1:47615/callback`.
2. Paste the client ID.
3. Agree in the browser.

Settings opens the guide again. The client secret is not needed.

## Keys

? or F1 shows all shortcuts in the app.

| Key            | Does                                             |
| -------------- | ------------------------------------------------ |
| Space          | Play or pause                                    |
| N, B           | Next, previous                                   |
| Left, Right    | Back or forward 5 seconds, 30 with Shift         |
| -, +, M        | Volume down, up, mute                            |
| S, R           | Shuffle, repeat                                  |
| D              | Picks the device                                 |
| Up, Down, J, K | Selects a song                                   |
| Enter          | Plays it, or skips to it in the queue            |
| Shift Enter    | On Home: plays an album or a playlist at once    |
| Q              | Adds it to the queue                             |
| L              | Saves it to the liked songs, or removes it       |
| A              | In a search: songs or albums                     |
| Ctrl 1 to 5    | Home, Now playing, Search, Liked songs, Settings |
| /, Ctrl F      | Search                                           |
| P              | Picks a playlist                                 |
| Ctrl R         | Loads the page again                             |
| Esc            | Back                                             |

## Files

- `~/.config/jukebox/settings`: one `key=value` per line.

  | Key             | Default  | Meaning                                       |
  | --------------- | -------- | --------------------------------------------- |
  | `theme`         | `system` | Color theme                                   |
  | `client_id`     |          | Your client ID from the Spotify dashboard     |
  | `skip_guide`    | `false`  | `true` after Not now in the guide             |
  | `crash_reports` | `true`   | Sends a report to Soroi Errors after a crash  |

- `~/.local/share/jukebox/token`: the sign-in, readable only by you. Disconnect deletes it.

Songs, playlists and covers stay in memory only.

## Develop

```
cargo run -p jukebox -- --demo    # made-up songs, no network and no sound
cargo test -p jukebox
```
