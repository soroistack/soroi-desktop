# Time

A timer for your hours. Start it when you start working, stop it when you stop. Time keeps the
hours on this computer, with no account. Connect Soroi in Settings to use the timer of your
[Soroi Time](https://time.soroi.dev) workspace instead: then the web app, the browser extension and
this app all start and stop the same timer.

![The timer](docs/timer.png)

- **One timer**: a description and a project. Starting a new one stops the running one.
- **Start again**: the last things you worked on, one click each.
- **Today and this week**: today's entries with their times, and the week's total.
- **Tray and menu bar**: `soroi-time --tray` puts a stopwatch in the tray (Linux, as a
  StatusNotifierItem) or the menu bar (macOS, with the running time next to it). Its menu stops the
  timer or starts recent work again. A left click opens the window, a middle click starts or stops.
- **Projects**: on this computer, add them from the project list. With Soroi, they come from your
  workspace; owners and admins make them on the web.

![Settings](docs/settings.png)

## Use

```
soroi-time              # the timer window
soroi-time --tray       # the tray item (Linux) or the menu bar item (macOS)
soroi-time --status     # prints "1:23:45 Code review · Website", or nothing. For status bars
soroi-time --toggle     # stops the running timer, or starts the last one again. For a shortcut
soroi-time --demo       # made-up hours in memory, for screenshots
```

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
