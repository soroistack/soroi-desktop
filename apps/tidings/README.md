# Tidings

A notification center for Linux, in a window. Every notification you got, do not disturb, and a
switch per app for popups. It works with [dunst](https://dunst-project.org): dunst still shows the
popups, and Tidings reads and controls it through `dunstctl`.

- **History that lasts**: dunst keeps about 20 notifications and forgets them when it restarts.
  Tidings saves each one to `~/.local/share/tidings/history.jsonl`, so the history stays. It
  keeps the newest 5000.
- **Live**: a new notification shows at once. Tidings listens to dunst's D-Bus signals.
- **Find**: filter by app, title or text. One click on an app shows only its notifications.
- **Show again**: opens a notification as a popup again, while dunst still has it.
- **Do not disturb**: popups wait until you turn it off. The top bar shows how many wait.
- **Per-app rules**: *Show*, *Silent* (no popup, but the history keeps it) or *Block* (dunst
  drops it). Tidings writes the rules to `~/.config/dunst/dunstrc.d/90-tidings.conf` and reloads
  dunst. Your own `dunstrc` stays untouched.
- **Clean up**: delete one notification, all from one app, or everything.
- **Themes**: the same as Lookout. *System* follows your GTK theme.

`tidings --list` prints the history in a terminal.

## Keep the history while Tidings is closed

Tidings saves notifications while its window is open. To save them all the time, start
`tidings --record` with your session. It has no window and waits for dunst's signals. In
Hyprland:

```
exec-once = tidings --record
```

## Install

Needs dunst 1.11 or newer and `busctl` (systemd).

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
cargo run -p tidings                 # your dunst
cargo run -p tidings -- --demo       # made-up notifications, for screenshots
cargo run -p tidings -- --list       # the history as text
cargo test -p tidings
```

`scripts/shot.sh <out.png> [args]` takes a screenshot on a hidden Hyprland headless output.

## Keys

| Key                   | Action                                   |
| --------------------- | ---------------------------------------- |
| `/` or `Ctrl F`       | Filter by app, title or text             |
| `↑` `↓` `PgUp` `PgDn` | Select a notification                    |
| `Enter`               | Show it again                            |
| `Delete`              | Delete it                                |
| `Ctrl C`              | Copy its title and text                  |
| `D`                   | Turn do not disturb on or off            |
| `R`                   | Read dunst again                         |
| `Esc`                 | Clear the filter, then the app filter    |
