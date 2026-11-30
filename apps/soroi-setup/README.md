# soroi-setup

First-run setup for Soroi Desktop, in the terminal. One command takes a fresh Hyprland desktop to
the full Soroi stack:

1. **Install** the apps you pick: `soroi-<app>-bin` from the AUR with paru or yay, or a build
   from a soroi-desktop checkout with `--source`.
2. **Hyprland**: writes the autostart, binds and window rules to `~/.config/hypr/soroi.lua` and
   adds `require("soroi")` to `hyprland.lua` once. The first change saves the old file as
   `hyprland.lua.before-soroi-setup`.
3. **Theme**: sets one theme in every app's `~/.config/<app>/settings`.

It never doubles what your config has: a key you bind already, a daemon you start already or a
window rule with the same name is left out, and the plan says why. It shows the plan and asks
before it changes anything. Run it again at any time: it rewrites `soroi.lua` and skips what is
done.

## Use

```
soroi-setup                                   # asks for apps and theme, shows the plan
soroi-setup --all --theme rose-pine --yes     # no questions
soroi-setup --apps beacon,latch --dry-run     # the plan and soroi.lua, no changes
soroi-setup --all --source ~/Code/soroi-desktop
soroi-setup --list                            # apps, packages and Hyprland lines
soroi-setup --remove-hypr                     # delete soroi.lua and its require line
```

`--no-install`, `--no-hypr` and `--no-theme` skip a step. `--theme keep` leaves each app's theme.

## What it writes to Hyprland

| App        | Line                                              |
| ---------- | ------------------------------------------------- |
| Lookout    | Ctrl+Shift+Escape opens Lookout                   |
| Beacon     | Super+Space opens Beacon, and its window rule     |
| Burrow     | Super+E opens Burrow                              |
| Latch      | Super+L locks the screen                          |
| Viewfinder | Print opens Viewfinder                            |
| Backdrop   | Starts `awww-daemon` and `backdrop --daemon`      |
| Tidings    | Starts `tidings --record`, which keeps the history |
| Dayglass   | A window rule: the popover floats under the bar   |

Hyprland 0.55 or newer, with `hyprland.lua`. When Hyprland runs, setup also starts the new
daemons at once, so you need not log in again. Two steps stay by hand, and setup prints them:
the waybar module for Dayglass and `lock_cmd` in `hypridle.conf` for Latch.

## Develop

```
cargo run -p soroi-setup -- --all --dry-run
XDG_CONFIG_HOME=/tmp/cfg cargo run -p soroi-setup -- --all --no-install --theme nord --yes
Hyprland --verify-config -c /tmp/cfg/hypr/hyprland.lua
```

Unset `HYPRLAND_INSTANCE_SIGNATURE` for a test run, or setup starts the daemons in your session.
