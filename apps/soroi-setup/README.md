# soroi-setup

First-run setup for Soroi Desktop, in the terminal. One command takes a fresh Linux desktop to
the full Soroi stack:

1. **Desktop**: setup detects it (Hyprland, Sway, i3, niri, GNOME, KDE Plasma or another one)
   and asks you to confirm. Apps that cannot run there are left out, with the reason.
2. **Install** the apps you pick: `soroi-<app>-bin` from the AUR with paru or yay, or a build
   from a soroi-desktop checkout with `--source` on any distribution.
3. **Wire up** the autostart, shortcuts and window rules in the desktop's own config.
4. **Theme**: sets one theme in every app's `~/.config/<app>/settings`.

It never doubles what your config has: a key you bind already, a program your session starts
already or a window rule for the same window is left out, and the plan says why. It shows the
plan and asks before it changes anything. Run it again at any time: it rewrites its own config
and skips what is done.

## Use

```
soroi-setup                                   # asks for desktop, apps and theme, shows the plan
soroi-setup --all --theme rose-pine --yes     # no questions, detected desktop
soroi-setup --desktop sway --apps beacon,latch --dry-run
soroi-setup --all --source ~/Code/soroi-desktop
soroi-setup --list                            # apps, packages, where they run, what setup adds
soroi-setup --remove-config                   # take out what setup added to the desktop
```

`--no-install`, `--no-desktop` and `--no-theme` skip a step. `--theme keep` leaves each app's theme.

## Desktops

| Desktop    | What setup writes                                                                  |
| ---------- | ---------------------------------------------------------------------------------- |
| Hyprland   | `~/.config/hypr/soroi.lua`, and `require("soroi")` in `hyprland.lua` (0.55+)       |
| Sway, i3   | `~/.config/<sway or i3>/soroi.conf`, and an `include` line in `config` (i3 4.20+)  |
| niri       | `~/.config/niri/soroi.kdl`, and `include "soroi.kdl"` in `config.kdl` (25.11+)     |
| GNOME      | Shortcuts as custom keybindings in GNOME settings, autostart files                 |
| KDE Plasma | Autostart files. It lists the shortcuts for you to add in System Settings          |
| Other      | Autostart files in `~/.config/autostart`. It lists the shortcuts to add by hand    |

The first change to a main config saves the old file as `<file>.before-soroi-setup`. Inside a
running session of the same desktop, setup also starts the new programs at once, and Sway and i3
reload.

Where the apps run: Backdrop, Latch, Viewfinder, Skyline and the Beacon clipboard watcher need a
wlroots compositor (Hyprland, Sway, niri or another Wayland one). Tidings needs dunst, so not
GNOME or KDE. Lineup, Standby and Tailor need Hyprland. Upkeep needs pacman. The rest run anywhere.

## What it adds

| App        | Line                                                       |
| ---------- | ---------------------------------------------------------- |
| Lookout    | Ctrl+Shift+Escape opens Lookout                            |
| Beacon     | Super+Space opens Beacon, a window rule, and on Wayland the clipboard watcher with Super+V |
| Burrow     | Super+E opens Burrow                                       |
| Latch      | Super+L locks the screen                                   |
| Viewfinder | Print opens Viewfinder                                     |
| Backdrop   | Starts `awww-daemon` and `backdrop --daemon`               |
| Tidings    | Starts `tidings --record`, which keeps the history         |
| Skyline    | Starts `skyline`, unless another bar like waybar runs      |
| Dayglass   | A window rule: the popover floats under the bar            |

Setup prints the steps it cannot do, like the waybar module for Dayglass and the idle daemon's
lock command for Latch.

## Develop

```
cargo run -p soroi-setup -- --all --dry-run
XDG_CONFIG_HOME=/tmp/cfg XDG_CURRENT_DESKTOP=sway cargo run -p soroi-setup -- --all --no-install --yes
Hyprland --verify-config -c /tmp/cfg/hypr/hyprland.lua
```

For a test run, unset the session variables (`HYPRLAND_INSTANCE_SIGNATURE`, `SWAYSOCK`, `NIRI_SOCKET`,
`WAYLAND_DISPLAY`), or setup starts programs in your session. For GNOME, `GSETTINGS_BACKEND=keyfile`
keeps the test away from your real settings.
