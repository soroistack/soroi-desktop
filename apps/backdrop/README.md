# Backdrop

A wallpaper manager for Wayland. Keep your wallpapers in sets, one folder per set, and Backdrop
changes the image with the time of day. It draws through [awww](https://codeberg.org/LGFae/awww)
(formerly swww), so it works on Hyprland, Sway, niri and other wlroots compositors.

- **Sets by hour**: name the files by hour (`0.jpg` to `23.jpg`, or `07-sunrise.jpg`). Each image
  starts at its hour. A set can skip hours: with `6.jpg`, `12.jpg` and `20.jpg`, the evening image
  stays on until 6:00.
- **Cycling sets**: any other folder cycles through its images every 5 minutes to every day.
- **Day ribbon**: the whole day of a set in one strip, with a line at the current time.
- **Pin**: keep one image on and pause the rotation. *Resume rotation* undoes it.
- **Lock screen link**: a symlink that always points at the shown image, for hyprlock and others.
- **Imports your setup**: the first run reads the image awww shows now. Its folder becomes the
  active set, the folder above it the library, and a `current.*` symlink there the lock screen link.
- **Themes**: Rosé Pine (main, moon, dawn), Catppuccin Mocha and Latte, Tokyo Night,
  Gruvbox Dark, Nord and Dracula. *System*, the default, follows your GTK theme.

## Install

```
yay -S soroi-backdrop-bin    # prebuilt
yay -S soroi-backdrop        # builds from source
```

From source (Rust 1.88 or newer), in the repository root:

```
scripts/install.sh backdrop
```

## Keep it on time

The window sets the wallpaper when you change something. The rotation itself runs as
`backdrop --daemon`: it checks every 30 seconds and at each change, so it also catches suspend
and resume. Only one runs at a time. Start it with your session, for example in Hyprland:

```lua
hl.on("hyprland.start", function()
  hl.exec_cmd("awww-daemon")
  hl.exec_cmd("backdrop --daemon")
end)
```

`backdrop --apply` sets the image for this time once and exits. Use it where a one-shot fits
better, for example in hypridle's `on-resume` or from cron.

| Command             | What it does                                              |
| ------------------- | --------------------------------------------------------- |
| `backdrop`          | Opens the window                                          |
| `backdrop --apply`  | Sets the image for now, prints its path                   |
| `backdrop --daemon` | Keeps the image in step with the clock                    |
| `backdrop --status` | Prints the set, the image for now and the next change     |
| `--at 20:30`        | Pretends the clock shows 20:30 (status and window)        |

## Use

| Action                     | How                                      |
| -------------------------- | ---------------------------------------- |
| Look at a set              | Click it in the list                     |
| Make it the active set     | *Use this set*                           |
| Preview an image           | Click it in the grid or the day ribbon   |
| Step through the images    | `←` `→`                                  |
| Pin an image               | *Pin this image*, or double-click it     |
| Back to the image for now  | `Esc`                                    |
| Add a set                  | Add a folder of images to the library    |

## Settings

`~/.config/backdrop/settings`, one `key=value` per line:

```
library=~/Pictures/Wallpapers
set=lakeside
every=60
pin=
link=~/Pictures/Wallpapers/current.jpg
theme=system
```

`every` is in minutes and applies to cycling sets only. An empty `pin` or `link` is off.

## Develop

```
cargo run -p backdrop
cargo run -p backdrop -- --status --at 06:30
cargo test -p backdrop
```

`scripts/shot.sh <out.png> [args]` takes a screenshot on a hidden Hyprland output. Add `--at HH:MM`,
`--view <set>` or `--menu theme`. Set `SHOT_ENV="XDG_CONFIG_HOME=/some/dir"` to use other settings.

## License

MIT
