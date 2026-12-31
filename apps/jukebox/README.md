# Jukebox

A small player for Spotify that you can use without a mouse. It plays on this computer without the Spotify app,
or on your other Spotify devices.

![The home page with made-up music](docs/home.png)

- **Home**: what played lately, your top songs and artists, their latest records, and new albums on Spotify.
  Some playlists by Spotify's editors too. Spotify keeps Discover Weekly and Daily Mix for its own apps, but you can
  paste their link in Search and keep them in the sidebar.
- **Radio**: F on a song plays it, and then songs like it that Spotify picks. A mix has a radio too.
- **Now playing**: the cover, the controls, the volume, what comes next and what played. Enter skips to a song.
- **Search**: songs, albums, artists, playlists and podcasts, as you type. A pasted Spotify link opens too.
- **Artists**: their albums and singles, and their songs in your mixes.
- **Right click** on a song: radio, queue, save, artist, album and the link.
- **Playlists and liked songs**: play from any song, save or remove one.
- **Mixes**: your liked songs and playlists in groups that fit together, each song with a score. See below.
- **Your playlists can drop songs**: turn it on for a playlist, and a song you keep skipping leaves it. See below.
- **New for you**: songs you do not have yet, picked on this computer. See below.
- **Devices**: move the music to another computer, phone or speaker.
- **Without a sign-in**, or without Premium, it controls the Spotify client on this computer
  (over MPRIS, Linux only): play, pause, skip, seek, volume, shuffle and repeat.

Jukebox uses only official ways: Spotify's Web API and its Soloist player. It is not made or approved by Spotify. The music, the names and the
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

Commands go straight to Soloist and not over the internet, and it tells Jukebox at once when the song changes. Soloist
also makes the radio, so radio needs steps 4 and 5, and Autoplay turned on in the Spotify app.

Spotify hides the songs of some playlists from other apps, like the ones it makes itself. Jukebox still plays them
through Soloist, and the songs show in Up next. Settings has the loudness and an exclusive output.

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

**Radio** in a mix plays its best song and then new songs like it. L likes one and adds it to that mix.

Artists fit together when they share a playlist, yours or a public one, or a radio that you played. Jukebox remembers
that on this computer. A song that fits no mix waits, and may find one after more playlists and radios.

## Playlists that drop songs

Each of your own playlists has the switch "Drop the songs I skip". It is off until you turn it on, because it changes the
playlist on Spotify. The switch shows after Jukebox has sorted your songs once.

- A song leaves after 3 skips in the first 30 seconds. A full listen makes up for a part of that, and a later skip counts
  less. The score is the one from the mixes, but time does not lower it here, so an unplayed song stays.
- Only Next in Jukebox counts, while that playlist plays.
- The button "dropped" on the playlist lists the songs that left. X puts one back in its old place.
- The first time, Spotify asks in the browser if Jukebox may change your playlists.

## New for you

Up to 40 songs that you do not have yet. Jukebox picks them itself and asks only Spotify:

1. Your scores say which artists you like most.
2. Once a day it searches Spotify for public playlists with 10 of them, and reads up to 3 playlists for each. The radios
   that you played count too.
3. A song that stands in many of these lists, next to artists you like a lot, comes first. Each song says which artists
   it stands next to.

L keeps a song, and it goes to a mix. X takes it away for good, and its artist comes up less. A song also goes after 2
early skips, or 4 listens without a like. Ctrl R on the page looks at 10 more artists.

## Privacy

- Jukebox has no server of its own. It talks only to Spotify, with your key.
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
| F              | Radio: plays it, then songs like it              |
| G, H           | Goes to its artist, its album                    |
| X              | In a mix: takes the song out, or brings it back  |
|                | In New for you: not for me                       |
|                | In Dropped songs: puts the song back             |
| A              | In a search: songs, albums, artists and more     |
|                | On Now playing: up next, or played               |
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
  | `loudness`      | `auto`   | `auto`, `quiet`, `normal`, `loud` or `off`  |
  | `exclusive`     | `false`  | Soloist takes the sound card for itself       |
  | `volume`        | `40`     | Soloist's volume at the next start            |
  | `crash_reports` | `true`   | Sends a report to Soroi Errors after a crash  |

- `~/.local/share/jukebox/token`: the sign-in, readable only by you. Disconnect deletes it.
- `~/.local/share/jukebox/soloist`: Soloist with its key and sign-in, readable only by you. Its cache is
  `~/.cache/jukebox`, up to 1 GB.

- `~/.local/share/jukebox/mixes.json`: the mixes and scores. `together.json` next to it: which artists fit together.
  `new.json`: the songs of New for you. Disconnect deletes all three.
- `~/.local/share/jukebox/removed.json`: the playlists that drop songs, and the songs that left. Disconnect turns it off
  and keeps the songs, so that you can still put them back.
- `~/.local/share/jukebox/kept.json`: the playlists, albums and podcasts you put in the sidebar.

Everything else, like playlists and covers, stays in memory only.

The Spotify logo and icon in `assets/spotify` belong to Spotify and follow its
[design rules](https://developer.spotify.com/documentation/design). The MIT license does not cover them.

## Develop

```
cargo run -p jukebox -- --demo    # made-up songs, no network and no sound
cargo test -p jukebox
```
