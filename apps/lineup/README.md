# Lineup

A clean display manager in a window. See which screens are plugged in and which ports are empty,
drag screens into place, and set resolution, refresh rate, scale, rotation, mirroring and brightness.
Changes take effect at once, without a restart.

It works on Hyprland, GNOME, KDE Plasma, Sway, niri, other wlroots desktops and X11, and on macOS:

| Desktop                              | Talks to                        | Keep saves it                  |
| ------------------------------------ | ------------------------------- | ------------------------------ |
| Hyprland                             | `hyprctl`                       | `~/.config/hypr` (see below)   |
| GNOME (also Ubuntu, Pop, Pantheon)   | Mutter's D-Bus API via `busctl` | GNOME's `monitors.xml`         |
| KDE Plasma                           | `kscreen-doctor`                | KScreen saves it by itself     |
| Sway                                 | `swaymsg`                       | Until Sway reloads             |
| niri                                 | `niri msg`                      | Until niri reloads             |
| labwc, Wayfire, river and others     | `wlr-randr`                     | Until you log out              |
| Xfce, Cinnamon, MATE and other X11   | `xrandr`                        | Until you log out              |

Lineup picks the desktop from `XDG_CURRENT_DESKTOP` and the compositor's socket.
`LINEUP_BACKEND=gnome|kde|sway|niri|wlr|x11|hyprland` picks one by hand.

- **Arrangement**: every screen in its real shape and size. Drag one, and it snaps flush to its
  neighbours with edges and centers in line. `Ctrl ←` and `Ctrl →` swap it with the next one.
- **Picture**: resolution, refresh rate, scale (only the scales the desktop takes as they are),
  rotation, adaptive sync (VRR) and mirroring, where the desktop has them.
- **Brightness**: the laptop panel through GNOME or KDE, else logind, external screens over DDC/CI
  with `ddcutil`.
  The screen changes its own backlight, as with its buttons. DDC/CI needs the `i2c-dev` module
  and access to `/dev/i2c-*`; the `ddcutil` package on Debian, Ubuntu and Arch sets both up after
  a new login. Some screens turn DDC/CI off in their own menu.
- **What is plugged in**: each screen's maker, model, serial, size, pixel density and workspace,
  plus every port on the graphics card, empty ones too. Hotplug shows up at once.
- **Safe to try**: nothing changes until you apply. After Apply, the old layout comes back in 15
  seconds unless you press Keep, so a black screen fixes itself.
- **Saved per desk** (Hyprland): Keep writes `~/.config/hypr/displays-lineup.lua` and requires it from
  `hyprland.lua`. Screens that are not plugged in keep their rules, so each desk gets its own layout
  back. The file also turns the laptop panel on when it is the only screen, and off when the lid closes.
- **Themes**: the same as Lookout. *System* follows your GTK theme.

Lineup takes over from the Vicinae Hyprland Display Arranger: on the first Keep it replaces the
`require("displays-vicinae")` line in place and carries over the saved screens. The old file stays.
Lineup reloads Hyprland after saving and puts both files back if the reload turns a screen off.

Headless outputs (test screens made with `hyprctl output create`) are hidden and never saved.

## Install

On Hyprland, saving needs a `hyprland.lua` config. With `hyprland.conf`, changes work but last until
you log out. KDE needs `kscreen-doctor` (package `kscreen`), wlroots desktops need `wlr-randr`, X11
needs `xrandr`. Brightness of external screens needs `ddcutil`.

```
yay -S soroi-lineup-bin    # prebuilt
yay -S soroi-lineup        # builds from source
```

From source (Rust 1.88 or newer), in the repository root:

```
scripts/install.sh lineup
```

## Develop

```
cargo run                 # this machine
cargo run -- --demo       # made-up screens, for screenshots; Apply changes them in memory
cargo test
```

`scripts/shot.sh <out.png> [args]` takes a screenshot on a hidden Hyprland headless output.
Extra flags for screenshots: `--edit` turns an off screen on, `--modal confirm` opens the Keep
dialog, `--select <name>` and `--theme-menu`.

## Keys

| Key                 | Action                           |
| ------------------- | -------------------------------- |
| `←` `→` `↑` `↓`     | Select a screen                  |
| `Ctrl ←` `Ctrl →`   | Move the screen left or right    |
| `Ctrl D`            | Turn the screen on or off        |
| `Enter`             | Apply, or Keep after applying    |
| `Esc`               | Undo changes, or Revert          |
| `R` or `F5`         | Read the screens again           |

## License

MIT
