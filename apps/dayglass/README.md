# Dayglass

A calendar popover for your bar, in the style of [Lookout](../lookout).
Click the clock in waybar, or the item in the macOS menu bar, and a month grid with your day's agenda
drops down. It works at once, with no account: add your own events, and add Google Calendar or any
other iCal feed with one pasted link if you want.

![Month and agenda](assets/screenshots/month.png)

- **Month and agenda**: a month grid with a dot per calendar on each day, week numbers, and the
  selected day's events with times, places and a "Now" mark. Hover an event for its notes.
- **Your own events**: the built-in Personal calendar keeps events on this computer, in
  `~/.local/share/dayglass/local.ics`. Press `N` or the `+` next to the day, or run `dayglass --new-event`.
  Click one of your events to change or delete it.
- **Notes**: pages with a date in [Notes](../soroi-notes) show in a built-in calendar. Click one to open it in Notes,
  and check a task off in the agenda. Dayglass only reads the pages.
- **Reminders**: turn on `Remind me` on an event, or on a page in Notes, and a desktop notification shows at the
  start, or 10 minutes, an hour or a day before. A whole day reminds at 09:00. The notification can open the event,
  snooze it for 10 minutes, or mark a task done. One that came due while the computer slept shows after.
  `dayglass --remind` sends them. The bar, the calendar and Notes start it when there is something to remind of.
- **Soroi Calendar**: press `Connect to Soroi` in Calendars and confirm in the browser. Your calendars from
  [calendar.soroi.dev](https://calendar.soroi.dev) show next to the others, and new events can go to them. Changes
  are saved on Soroi, so they show on the web too. Tasks and other dated pages from Soroi Notes show in the Notes
  calendar: tick a task off in the agenda, or click it to make it an event. Open tasks past their day show on today. An event's form has `Make it a task`. Repeating events keep their time across daylight saving. The token
  stays in `~/.config/dayglass/account`, readable only by you. `Disconnect` removes the Soroi calendars from this computer.
- **Google Calendar and any iCal feed**: paste a calendar's secret iCal link. Outlook, iCloud,
  Fastmail, Proton and sports schedules work the same way. Recurring events, exceptions, time
  zones and all-day events are handled.
- **Full window**: `dayglass --window` opens a large month with the events in the day cells and the
  selected day beside it. Double click a day to add an event. Click one of your events to change it.
- **Made for the bar**: `dayglass --toggle` opens or closes the popover, and it closes when you
  click elsewhere. `dayglass --waybar` puts the next event in the bar, with today and tomorrow in
  the tooltip.
- **Works offline**: every feed is cached, so the popover opens at once with the last data and
  syncs in the background every 10 minutes.
- **Themes**: the same palettes as Lookout. *System* follows your GTK theme.

## Add Google Calendar

1. Open <https://calendar.google.com>, then **Settings**.
2. Under **Settings for my calendars**, pick a calendar.
3. In **Integrate calendar**, copy **Secret address in iCal format**.
4. In Dayglass, press the gear (or `,`), paste the link and press **Add calendar**.

Do it once for each calendar. The link is a password to that calendar: Dayglass keeps it in
`~/.config/dayglass/settings` with mode 600. A public calendar also works from its ID, for example
`et.ee#holiday@group.v.calendar.google.com`.

Dayglass reads feeds and never changes them. Events you add go in Personal, on this computer.

## Bar setup (Hyprland and waybar)

`dayglass --hyprland` prints this.

`~/.config/hypr/hyprland.lua`, to float the popover under the bar:

```lua
hl.window_rule({
  name = "dayglass-popover",
  match = { class = "^(dayglass)$" },
  float = true,
  pin = true,
  size = "400 700",
  move = "5 43",
})
```

`~/.config/waybar/config.jsonc`:

```jsonc
"clock": { "on-click": "dayglass --toggle" /* , ... */ },
"custom/dayglass": {
  "exec": "dayglass --waybar",
  "return-type": "json",
  "interval": 60,
  "on-click": "dayglass --toggle",
  "format": "󰃭  {}",
},
```

The module text is empty when nothing is coming up, so waybar hides it. Its `class` is `now`,
`soon` (within an hour), `later` or `free`, for styling.

## Install

```
yay -S soroi-dayglass-bin    # prebuilt
yay -S soroi-dayglass        # builds from source
```

macOS, with Homebrew:

```
brew tap soroistack/soroi-desktop https://github.com/soroistack/soroi-desktop
brew install dayglass
brew services start dayglass    # in the menu bar now and at every login
```

From source (Rust 1.88 or newer), in the repository root:

```
scripts/install.sh dayglass
```

## macOS menu bar

`dayglass` with no options puts the event that runs now, or the next one today, in the menu bar.
A click opens the calendar under it, and a click or Esc closes it again. It has no Dock icon.
`dayglass --window` opens the full calendar in a normal window.

## Keys

| Key                     | Action                     |
| ----------------------- | -------------------------- |
| `←` `→` or `h` `l`      | Previous or next day       |
| `↑` `↓` or `k` `j`      | Previous or next week      |
| `PgUp` `PgDn`, scroll   | Previous or next month     |
| `T` or `Home`           | Today                      |
| `R`                     | Sync now                   |
| `,`                     | Calendars and settings     |
| `Esc`                   | Back, or close the popover |

![The full window](assets/screenshots/window.png)

![Calendars in Rosé Pine Dawn](assets/screenshots/calendars.png)

## Develop

```
cargo run -- --demo       # made-up calendars, nothing is saved
cargo test
dayglass --sync           # fetch every calendar and print the result
```

## License

MIT
