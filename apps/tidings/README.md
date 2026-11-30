# Tidings

Notifications for Linux: the popups in the corner, and a window with everything you got. It is the
notification daemon itself, so it replaces [dunst](https://dunst-project.org) or mako on Hyprland,
Sway, niri and other Wayland compositors with layer shell.

![Tidings popups](docs/popups.png)

- **Popups**: app icon or image, action buttons, progress bars and critical ones in red. Timers
  stop while the pointer is on a popup. At most five show, the rest wait behind "+N more".
- **Click**: left opens the notification (its default action) or closes it, right closes it,
  middle closes all of them.
- **History that lasts**: each notification goes to `~/.local/share/tidings/history.jsonl`, which
  keeps the newest 5000. Transient ones and volume or brightness displays are not kept.
- **Find**: filter by app, title or text. One click on an app shows only its notifications.
- **Show again**: opens any notification from the history as a popup again.
- **Do not disturb**: popups wait until you turn it off, except critical ones. Then the newest five
  show and the rest stay in the history.
- **Per-app rules**: *Show*, *Silent* (no popup, but the history keeps it) or *Block* (neither).
  They are lines in `~/.config/tidings/rules`, like `Slack = silent`.
- **Clean up**: delete one notification, all from one app, or everything.
- **Themes**: the same as Lookout. *System* follows your GTK theme.

## Start it

Start the daemon with your session and stop the old one. In Hyprland:

```
exec-once = tidings daemon
```

The window opens with `tidings`. From a key bind or a script:

```
tidings dnd toggle    # or on, off; without an argument it prints the state
tidings close         # closes every popup
tidings --list        # prints the history
```

To move from dunst, remove it from your session start, then run:

```
pkill dunst; tidings daemon
```

Programs that read dunst keep working: Skyline and `dunstctl set-paused`, `count` and `close-all`
talk to Tidings too. With dunst still installed, D-Bus can start it when no daemon runs, so start
Tidings with your session or remove dunst.

## Install

```
yay -S soroi-tidings-bin    # prebuilt
yay -S soroi-tidings        # builds from source
```

From source (Rust 1.88 or newer), in the repository root:

```
scripts/install.sh tidings
```

## Develop

```
cargo run -p tidings                 # the window
cargo run -p tidings -- --demo       # made-up notifications, for screenshots
cargo run -p tidings -- --list       # the history as text
cargo test -p tidings
```

`scripts/shot.sh <out.png> [args]` takes a screenshot of the window on a hidden Hyprland headless
output. `scripts/popups.sh <out.png> [theme]` does it for the popups, with the daemon on a private
D-Bus, so your own daemon keeps running. `tidings popups <out.png> [theme] [scale]` draws sample
popups to a file.

## Keys

| Key                   | Action                                   |
| --------------------- | ---------------------------------------- |
| `/` or `Ctrl F`       | Filter by app, title or text             |
| `↑` `↓` `PgUp` `PgDn` | Select a notification                    |
| `Enter`               | Show it again                            |
| `Delete`              | Delete it                                |
| `Ctrl C`              | Copy its title and text                  |
| `D`                   | Turn do not disturb on or off            |
| `R`                   | Read the history again                   |
| `Esc`                 | Clear the filter, then the app filter    |
