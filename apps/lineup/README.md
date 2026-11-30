# Lineup

A clean display manager for Hyprland, in a window. See which screens are plugged in and which ports
are empty, drag screens into place, and set resolution, refresh rate, scale, rotation and mirroring.
It talks to Hyprland through `hyprctl`, so changes take effect at once, without a restart.

- **Arrangement**: every screen in its real shape and size. Drag one, and it snaps flush to its
  neighbours with edges and centers in line. `Ctrl ←` and `Ctrl →` swap it with the next one.
- **Picture**: resolution, refresh rate, scale (only the scales Hyprland takes as they are),
  rotation, adaptive sync (VRR) and mirroring.
- **What is plugged in**: each screen's maker, model, serial, size, pixel density and workspace,
  plus every port on the graphics card, empty ones too. Hotplug shows up at once.
- **Safe to try**: nothing changes until you apply. After Apply, the old layout comes back in 15
  seconds unless you press Keep, so a black screen fixes itself.
- **Saved per desk**: Keep writes `~/.config/hypr/displays-lineup.lua` and requires it from
  `hyprland.lua`. Screens that are not plugged in keep their rules, so each desk gets its own layout
  back. The file also turns the laptop panel on when it is the only screen, and off when the lid closes.
- **Themes**: the same as Lookout. *System* follows your GTK theme.

Lineup takes over from the Vicinae Hyprland Display Arranger: on the first Keep it replaces the
`require("displays-vicinae")` line in place and carries over the saved screens. The old file stays.
Lineup reloads Hyprland after saving and puts both files back if the reload turns a screen off.

Headless outputs (test screens made with `hyprctl output create`) are hidden and never saved.

## Install

Needs Hyprland with `hyprctl`. Saving needs a `hyprland.lua` config. With `hyprland.conf`, changes
work but last until you log out.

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
