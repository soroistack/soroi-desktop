# Jukebox

A small player for Spotify that you can use without a mouse. It plays on this computer without the Spotify app,
or on your other Spotify devices.

![The home page with made-up music](docs/home.png)

- **Home**: what played lately, your top songs and artists, their latest records, and new albums on Spotify.
  Spotify keeps Discover Weekly and Daily Mix for its own apps, so they are not here.
- **Now playing**: the cover, the controls, the volume and the queue. Enter skips to a song in the queue.
- **Search**: songs and albums, as you type.
- **Playlists and liked songs**: play from any song, save or remove one.
- **Mixes**: your liked songs and playlists in groups that fit together, each song with a score. See below.
- **Songs like this one**: F finds new songs that people play next to a song or a mix.
- **Devices**: move the music to another computer, phone or speaker.
- **Without a sign-in**, or without Premium, it controls the Spotify client on this computer
  (over MPRIS, Linux only): play, pause, skip, seek, volume, shuffle and repeat.

Jukebox uses only the official Spotify Web API. It is not made or approved by Spotify. The music, the names and the
covers come from Spotify, and [its terms](https://www.spotify.com/legal/end-user-agreement/) apply to them. A click on
the cover in Now playing opens the song in Spotify.

## Connect Spotify

Spotify wants each person to have their own free key (a client ID), and the owner needs Premium. The first
start opens a guide:

1. Make an app on the [Spotify dashboard](https://developer.spotify.com/dashboard). The guide has each value to copy,
   with the redirect URI `http://127.0.0.1:47615/callback`.
2. Paste the client ID.
3. Agree in the browser.
4. Make a [Soloist API key](https://developer.spotify.com/dashboard/soloist) and paste it.
5. Pick Jukebox once in a Spotify app on the same network.

Settings opens the guide again. The client secret is not needed.

## Sound on this computer

Steps 4 and 5 are for the sound. [Soloist](https://developer.spotify.com/documentation/soloist) is Spotify's own player
without a window. Jukebox downloads it from Spotify, starts it, and stops it when you close Jukebox. Builds work for
90 days, so Jukebox gets a new one after 30. It runs on Linux and on Macs with Apple silicon. Without it, the music plays
on another device that has Spotify open.

Commands go straight to Soloist and not over the internet, and it tells Jukebox at once when the song changes.

## Mixes

Jukebox sorts your liked songs and the songs of your own playlists into mixes. A playlist you only follow does not count.
At each start it looks for new songs and puts them in the right mix. A song starts with 50 points:

| What happens                                 | Points            |
| -------------------------------------------- | ----------------- |
| It plays to the end (80 % counts)            | +10               |
| You press Next in the first 30 seconds       | -15               |
| You press Next later                         | -5                |
| You do not hear it for 30 days               | -1 every 4 days   |

Below 20 points a song rests: the mix does not play it. It stays on Spotify, and X brings it back. High scores play
early, and so do songs that waited long. Mixes and scores stay on this computer, and nothing changes on Spotify.

**Find new songs** in a mix shows songs that you do not have yet and that fit it. L likes one and adds it to that mix.

What fits together comes from [ListenBrainz](https://listenbrainz.org), open data about what people play in one sitting.
It gets the names of your artists with up to 3 songs each, and the names of the songs you want similar ones for. It does
not get your name or your scores. Without a sort or F, Jukebox sends it nothing.
A song it does not know goes to the mix that most songs of the same playlist are in.

## Privacy

- Jukebox has no server of its own. It talks to Spotify with your key, and to ListenBrainz as written above.
- The sign-in, the mixes and the scores stay on this computer. Disconnect in Settings deletes them.
- After a crash it sends a report to Soroi. You can turn that off in Settings.

## Install

Arch Linux: `yay -S soroi-jukebox-bin`. Homebrew:

```
brew tap soroistack/soroi-desktop https://github.com/soroistack/soroi-desktop
brew install soroistack/soroi-desktop/jukebox
```

Debian and Ubuntu: see [desktop.soroi.dev/jukebox](https://desktop.soroi.dev/jukebox).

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
| Shift Enter    | On Home and Mixes: plays it at once              |
| Q              | Adds it to the queue                             |
| L              | Saves it to the liked songs, or removes it       |
| F              | Finds songs like it                              |
| X              | In a mix: takes the song out, or brings it back  |
| A              | In a search: songs or albums                     |
| Ctrl 1 to 3    | Home, Now playing, Search                        |
| Ctrl 4 to 6    | Liked songs, Mixes, Settings                     |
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
  | `sound`         | `false`  | Runs Soloist while Jukebox is open            |
  | `crash_reports` | `true`   | Sends a report to Soroi Errors after a crash  |

- `~/.local/share/jukebox/token`: the sign-in, readable only by you. Disconnect deletes it.
- `~/.local/share/jukebox/soloist`: Soloist with its key and sign-in, readable only by you. Its cache is
  `~/.cache/jukebox`, up to 1 GB.

- `~/.local/share/jukebox/mixes.json`: the mixes and scores. `near.json` next to it: which artists fit together.
  Disconnect deletes both.

Everything else, like playlists and covers, stays in memory only.

## Develop

```
cargo run -p jukebox -- --demo    # made-up songs, no network and no sound
cargo test -p jukebox
```
