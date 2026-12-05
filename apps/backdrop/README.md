# Backdrop

A wallpaper manager for Wayland. Pick one wallpaper and watch it grow over the old one, or let it
change with the time of day. It draws through [awww](https://codeberg.org/LGFae/awww) (formerly
swww), so it works on Hyprland, Sway, niri and other wlroots compositors.

- **Picture**, the default: one wallpaper that stays on. Click another one and the screen plays an
  effect: grow, wave, wipe or fade. The preview in the window plays it too.
- **Built-in wallpapers**: 8 pictures (Mist, Linen, Contours, Sunrise, Midday, Fjord, Night,
  Aurora) and 2 sets that change by the hour (Ridges, Fjord). Backdrop paints them on first use, so
  the package has no image files.
- **Your pictures**: the images right in the library folder show next to the built-in ones.
- **Changes with time**: a set follows the clock. Switch to it at the top of the window.
- **Sets by hour**: name the files by hour (`0.jpg` to `23.jpg`, or `07-sunrise.jpg`). Each image
  starts at its hour. A set can skip hours: with `6.jpg`, `12.jpg` and `20.jpg`, the evening image
  stays on until 6:00.
- **Cycling sets**: any other folder cycles through its images every 5 minutes to every day.
- **Day ribbon**: the whole day of a set in one strip, with a line at the current time.
- **Use as picture**: keep one image of a set on and stop the changes.
- **Lock screen link**: a symlink that always points at the shown image, for hyprlock and others.
- **Keeps your setup**: the first run reads the image awww shows now. A folder named by hour becomes
  the timed set and the folder above it the library. Any other image stays on as the picture. A
  `current.*` symlink in the library becomes the lock screen link.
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

The window sets the wallpaper when you change something. *Changes with time* starts the rotation
when it does not run yet. The rotation runs as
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

| Command             | What it does                                                    |
| ------------------- | --------------------------------------------------------------- |
| `backdrop`          | Opens the window                                                |
| `backdrop --apply`  | Sets the image for now, prints its path                         |
| `backdrop --daemon` | Keeps the image in step with the clock                          |
| `backdrop --status` | Prints the picture or set, the image for now and the next change |
| `--at 20:30`        | Pretends the clock shows 20:30 (status and window)              |

## Use

| Action                     | How                                          |
| -------------------------- | -------------------------------------------- |
| Change the wallpaper       | *Picture*, then click a picture              |
| Pick the effect            | *Effect* under the preview                   |
| Add your own pictures      | Put images in the library folder             |
| Change it with the time    | *Changes with time*                          |
| Look at a set              | Click it in the list                         |
| Make it the active set     | *Use this set*                               |
| Preview an image           | Click it in the grid or the day ribbon       |
| Step through the images    | `←` `→`                                      |
| Keep one image of a set on | *Use as picture*                             |
| Back to the image for now  | `Esc`                                        |
| Add a set                  | Add a folder of images to the library        |

## Settings

`~/.config/backdrop/settings`, one `key=value` per line:

```
mode=picture
picture=builtin:mist
effect=grow
library=~/Pictures/Wallpapers
set=lakeside
every=60
link=~/Pictures/Wallpapers/current.jpg
theme=system
```

`mode` is `picture` or `timed`. `picture` is a path, or `builtin:` and a built-in name. `effect` is
`grow`, `wave`, `wipe`, `fade` or `none`; the timed rotation always fades. `set` is a folder in the
library, or `Ridges` or `Fjord`. `every` is in minutes and applies to cycling sets only. An empty
`link` is off. Backdrop also writes `pin`, so a 0.2 rotation that still runs shows the picture.

The built-in wallpapers are painted at 3840x2160 into `~/.local/share/backdrop/`, about 12 MB.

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
