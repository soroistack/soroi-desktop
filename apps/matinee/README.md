# Matinee

A video and audio player. Matinee plays through libmpv, so it opens what mpv opens: every common
format and codec, local files, http and HLS links, and YouTube pages through yt-dlp. The window
shows only the video. The controls come up when the mouse moves and leave after two seconds.

![Matinee playing a video, with the seek bar preview](docs/player.png)

- **Resume**: every file starts where you stopped. The start screen lists the recent files with
  their position.
- **Playlists**: a file opens with the other videos of its folder in natural order (`ep2` before
  `ep10`). When one ends, the next starts. A folder starts at the first file you have not finished.
- **Subtitles and tracks**: embedded and external subtitles (srt, ass and the rest), loaded by
  name from the folder or dropped on the window. Pick the audio and subtitle track, and set the
  subtitle delay and size and the audio delay.
- **Seek bar previews**: hover the seek bar to see the frame at that point (ffmpeg makes them).
- **Speed, frame step, A-B loop, repeat**, volume up to 150 % and saving a frame to your Pictures
  folder, where Viewfinder saves screenshots.
- **GPU decoding** with VA-API when mpv trusts the driver, and HDR tone mapping to your screen.
- **MPRIS**: media keys, playerctl and status bars see and control what plays. The screen stays
  on while a video plays.

![The tracks panel](docs/tracks.png)

## Install

```
yay -S soroi-matinee-bin    # prebuilt
yay -S soroi-matinee        # builds from source
```

Matinee needs libmpv at run time: the `mpv` package on Arch and Homebrew, `libmpv2` on Debian
and Ubuntu. `yt-dlp` plays YouTube and other web pages; the Arch and Homebrew packages install it.
`ffmpeg` makes the seek bar previews, and `zenity` shows the open dialog on Linux.

From source (Rust 1.88 or newer), in the repository root:

```
scripts/install.sh matinee
```

To make it the default video player, pick it under Default apps in Tailor, or run:

```
xdg-mime default matinee.desktop video/mp4 video/x-matroska video/webm video/quicktime
```

## Use

```
matinee                      # the start screen with your recent files
matinee film.mkv             # the file, with the rest of its folder as the playlist
matinee ~/Videos/Series      # a folder, from the first unfinished file
matinee https://youtu.be/…   # a link
matinee film.mkv --start 90  # from 1:30 instead of the saved position
matinee --demo               # three short episodes made with ffmpeg
```

Drop files, folders or subtitle files on the window, or press Ctrl+V to play a copied link.

| Key                 | Does                                            |
| ------------------- | ----------------------------------------------- |
| Space, K            | Play or pause                                   |
| Left, Right         | Back or ahead 5 s. Shift: 1 s. Ctrl: 60 s       |
| Up, Down, wheel     | Volume                                          |
| M                   | Mute                                            |
| F, F11, double click| Fullscreen                                      |
| `[` `]`, Backspace  | Slower, faster, normal speed                    |
| `,` `.`             | One frame back or ahead                         |
| L, Shift+L          | Loop from A to B, repeat the file               |
| N, Shift+N          | Next and previous file                          |
| J, A, V             | Next subtitle, next audio track, subtitles off  |
| Z, X                | Subtitle delay                                  |
| Shift+F, Shift+G    | Subtitle size                                   |
| Ctrl+-, Ctrl+=      | Audio delay                                     |
| S                   | Save the frame to Pictures                      |
| T, P, I             | Tracks, playlist and info panels                |
| O                   | Open a file                                     |
| Ctrl+W              | Back to the start screen                        |
| Esc                 | Close the panel, leave fullscreen, then back    |
| Q                   | Quit                                            |

In a panel, Up and Down move, Enter picks and Left and Right change a value.

Settings live in `~/.config/matinee/settings`: the theme, the volume, the subtitle size and
whether the next file plays. Positions live in `~/.local/state/matinee/history`.

## Screenshots for this README

`scripts/shot.sh` renders the window on a hidden Hyprland output and saves a PNG:

```
cargo build --release -p matinee
apps/matinee/scripts/shot.sh apps/matinee/docs/player.png --demo --at 24 --hover 0.62
apps/matinee/scripts/shot.sh apps/matinee/docs/tracks.png --demo --at 24 --panel tracks
```

`--at` pauses at a second, `--hover` points at a fraction of the seek bar, `--panel` opens
`tracks`, `playlist` or `info`. `MATINEE_LIBMPV` names a libmpv file to load, and
`MATINEE_MPV_LOG` a file for mpv's log.
