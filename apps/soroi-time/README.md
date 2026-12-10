# Time

A timer for your hours. Start it when you start working, stop it when you stop. Time keeps the
hours on this computer, with no account. Connect Soroi in Settings to use the timer of your
[Soroi Time](https://time.soroi.dev) workspace instead: then the web app, the browser extension and
this app all start and stop the same timer.

![The timer](docs/timer.png)

- **A popover for a quick start**: on Linux, Time opens as a small popover under the bar, like the
  Dayglass calendar. Type what you work on and press Enter. Esc or a click elsewhere closes it.
- **One timer**: a description and a project. Starting a new one stops the running one.
- **Start again**: the last things you worked on, one click or `Ctrl 1` to `Ctrl 4` each.
- **Today and this week**: today's entries with their times, and the week's total.
- **Tray and menu bar**: `soroi-time --tray` puts a stopwatch in the tray (Linux, as a
  StatusNotifierItem) or the menu bar (macOS, with the running time next to it). Its menu stops the
  timer or starts recent work again. A left click opens or closes the popover, a middle click starts or
  stops.
- **Projects**: on this computer, add them from the project list. With Soroi, they come from your
  workspace; owners and admins make them on the web.

![Settings](docs/settings.png)

## Use

```
soroi-time              # the timer: a popover on Linux, a window on macOS
soroi-time --popover    # opens the popover, or closes it when it is open. For a key or a bar click
soroi-time --window     # the timer as a normal window that stays open
soroi-time --tray       # the tray item (Linux) or the menu bar item (macOS)
soroi-time --status     # prints "1:23:45 Code review · Website", or nothing. For status bars
soroi-time --toggle     # stops the running timer, or starts the last one again. For a shortcut
soroi-time --demo       # made-up hours in memory, for screenshots
soroi-time --hyprland   # prints the Hyprland window rule for the popover
```

| Key              | Does                             |
| ---------------- | -------------------------------- |
| `Enter`          | Starts what you typed            |
| `Ctrl 1` to `4`  | Starts that line of Start again  |
| `Ctrl S`         | Stops the timer                  |
| `Ctrl ,`         | Opens or closes Settings         |
| `Esc`            | Back, or closes the popover      |

## Popover setup (Hyprland)

`soroi-time --hyprland` prints the rule that floats the popover under the bar, at the top right. Put it
in `~/.config/hypr/hyprland.lua`:

```lua
hl.window_rule({
  name = "soroi-time-popover",
  match = { class = "^(soroi-time)$" },
  float = true,
  pin = true,
  size = "380 660",
  move = "(monitor_w-window_w-5) 43",
})
```

The `--window` window has the app ID `soroi-time-window`, so the rule leaves it alone.

Settings has "Show Time in the tray at login" (Linux: `~/.config/autostart/soroi-time-tray.desktop`).
On macOS, `brew services start soroi-time` keeps the menu bar item running.

## Files

| File                                      | Holds                                                    |
| ----------------------------------------- | -------------------------------------------------------- |
| `~/.local/share/soroi-time/time.json`     | Projects and entries on this computer                    |
| `~/.config/soroi-time/settings`           | `theme=` (system or a palette) and `server=` (Soroi Time) |
| `~/.config/soroi-time/account`            | The Soroi server, API token, workspace and e-mail (0600) |
| `$XDG_RUNTIME_DIR/soroi-time-window.pid`  | The open window, so the tray opens only one              |

## Soroi

"Connect to Soroi" opens `<server>/desktop` in the browser. You confirm there, and Soroi Time makes an
API token with the `time` scope for this computer, bound to your workspace. The app talks to
`/api/timer` with it. Hours made on this computer before you connect stay in `time.json`; Time does
not upload them. Disconnect forgets the token here. Revoke it in Soroi Account to end it everywhere.
