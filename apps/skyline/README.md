# Skyline

A status bar for Hyprland, in the Soroi look. It shows the same things as a typical waybar setup,
with no CSS and no scripts to write: the clock, your next calendar event, workspaces, the window
title, the tray, network, battery, brightness, notifications, volume and package updates.

![Skyline](docs/skyline.png)

- **Workspaces**: the workspaces of each screen, the active one marked and urgent ones in red.
  Click one to go there; scroll to step through them. Every screen gets its own bar.
- **Window title**: the window you last used on that screen's workspace, cut to fit.
- **Tray**: icons from apps like Slack, Discord, Steam or Nextcloud. Left click opens the app,
  right click opens its menu. When no other bar runs, Skyline is the tray watcher itself; when
  waybar still runs, it waits and takes over when waybar exits.
- **Network**: Wi-Fi name and signal, or wired. Click to see the download and upload speed.
- **Battery**: charge, charging, and time left (click to switch) with the level drawn in the icon.
- **Brightness and volume**: scroll to change. Click the volume to mute.
- **Notifications**: click for do not disturb, with Tidings or dunst; the count of waiting notifications shows while paused.
- **Updates**: pending pacman and AUR updates, checked every hour. Click opens Upkeep, right click its
  packages page, middle click checks again.
- **Calendar**: the next event from [Dayglass](../dayglass), gold when it is soon. Hover for the
  day's agenda, click the clock or the event to open the calendar.
- **Tooltips**: hover any module for details: addresses, time left, the agenda, update counts.
- **Fits any width**: on a narrow screen, less important modules give up their place first.

Clicks open the other Soroi Desktop apps by default: [Uplink](../uplink) for networks,
[Earshot](../earshot) for sound, [Upkeep](../upkeep) for updates, [Tidings](../tidings) for
notifications. Every click can run your own command instead.

## Install

Needs a Wayland compositor with wlr-layer-shell. Workspaces and the window title need Hyprland.
The other modules use `wpctl` (WirePlumber), `nmcli` (NetworkManager), Tidings or dunst, `brightnessctl`,
`checkupdates` (pacman-contrib) and `yay`. A module whose tool is missing stays hidden, and
without `nmcli` the network shows the interface name.

```
yay -S soroi-skyline-bin    # prebuilt
yay -S soroi-skyline        # builds from source
```

From source (Rust 1.88 or newer), in the repository root:

```
scripts/install.sh skyline
```

Then start it from `hyprland.lua` instead of waybar:

```lua
hl.on("hyprland.start", function()
  hl.exec_cmd("skyline")
end)
```

## Settings

`~/.config/skyline/settings`, one `key = value` per line. Every key is optional.

```
theme = rose-pine             # rose-pine-moon, rose-pine-dawn, catppuccin-mocha, tokyo-night, nord, system, ...
output = DP-1, eDP-1          # empty: every screen
position = top                # or bottom
left = clock | calendar | workspaces
center = window
right = tray | network battery | backlight | notifications volume updates
clock_format = %A   %d. %B %Y   %H:%M:%S

# <module>.<click|middle_click|right_click> = a shell command. Empty turns a default off.
volume.right_click = pavucontrol
network.right_click = kitty nmtui
```

`|` starts a new pill. Modules without `|` between them share one pill.

## Develop

```
cargo run -- --demo                     # sample data instead of this machine
cargo run -- --preview out.png --menu   # draw to a PNG, no Wayland; also --tooltip <module>, --hover <module>
cargo run -- --tray                     # list the tray items and their menus
SKYLINE_DEBUG=1 cargo run               # log outputs and updates
cargo test
```

`scripts/shot.sh <out.png> [args]` runs the bar on a hidden Hyprland headless output and takes a
screenshot with grim.

## License

MIT
