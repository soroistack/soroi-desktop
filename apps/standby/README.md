# Standby

Power and idle settings for Hyprland laptops, in a window. It gives hypridle, TLP and
systemd-logind one place to set them, so you no longer edit three config files by hand.

- **Battery**: charge, health (full charge against design), charge cycles and the firmware
  charging mode.
- **Charge limit**: stop charging at 60, 80 or 90 percent, or set your own stop and start. It goes
  through TLP's charge thresholds, so it works on every laptop TLP supports. On Dell it switches the
  firmware to its Custom mode. *Charge to 100% once* lifts the limit until the next boot.
- **Power profile**: switch between Performance, Balanced and Power saver now, and pick the profile
  TLP uses when you plug in and when you unplug.
- **CPU power in long work**: many Intel laptops start with a low firmware limit. Raise it to 28, 35 or
  45 W for faster long builds, with more heat and fan noise. The CPU still slows down when it gets
  too hot. It shows only when Linux can change the limit.
- **Memory**: how much memory is in use and how much zram has packed. *Pack earlier* sets the swap
  settings for zram instead of a disk. It shows only when zram is your swap.
- **When idle**: dim, lock, screen off and suspend timers, each for plugged in and on battery.
- **Keep awake**: one switch that pauses every idle timer, for a game or a film. It works at once and
  stays on after you close Standby, until you turn it off, log out or restart. Your timers do not
  change, and closing the lid still does what you set.
- **Closing the lid**: what logind does on battery, plugged in, and with a screen plugged in.
- **Themes**: the same as Lookout. *System* follows your GTK theme.

Timers, profiles for each source, the charge limit and lid actions change when you press Apply.
Keep awake holds a systemd idle inhibitor, so it needs no config change and no password.

## Where the settings go

| Setting                      | File                                         | Needs root |
| ---------------------------- | -------------------------------------------- | ---------- |
| Idle timers                  | `~/.config/hypr/hypridle.conf`               | no         |
| Profiles and charge limit    | `/etc/tlp.d/90-standby.conf`                 | yes        |
| CPU power limit              | `/etc/udev/rules.d/90-standby.rules`         | yes        |
| Swap settings for zram       | `/etc/sysctl.d/90-standby.conf`              | yes        |
| Lid actions                  | `/etc/systemd/logind.conf.d/90-standby.conf` | yes        |

**hypridle.conf**: Standby owns the dim, lock, screen-off and suspend listeners. It writes a
listener with a `systemd-ac-power` guard when plugged in and on battery differ. It keeps the
`general` block, each listener's commands (your `on-resume` script stays), and every listener it
does not know, such as a keyboard light. The first write keeps your file as
`hypridle.conf.before-standby`. hypridle reads its config only at start, so Standby restarts it.
`standby --print-idle` shows the file Standby would write, without writing it.

**Root**: Apply runs `pkexec standby --apply-system key=value...` once. It asks for your
password once per Apply. This part takes only known keys and values and writes only the files
above, plus the CPU limit in `/sys` and the swap settings
in `/proc/sys`. Then it runs `tlp start` and `systemctl reload systemd-logind`. `standby --print-system
key=value...` prints what it would write and run. Values in `/etc/tlp.conf` win over drop-ins, so
Standby warns when that file sets a profile or threshold.

## Install

Needs Hyprland, hypridle, TLP (`tlp.service` on) and polkit with an agent running.

```
yay -S soroi-standby-bin    # prebuilt
yay -S soroi-standby        # builds from source
```

The packages install a polkit policy, so the password is remembered for a few minutes. From source
(Rust 1.88 or newer), in the repository root:

```
scripts/install.sh standby
```

That install has no polkit policy, so each Apply asks for the password.

## Develop

```
cargo run                 # this machine
cargo run -- --demo       # a made-up laptop; Apply changes it in memory
cargo test
```

`scripts/shot.sh <out.png> [args]` takes a screenshot on a hidden Hyprland headless output.
`--edit` makes two draft changes so the apply bar shows. `--theme-menu` opens the theme menu.
`STANDBY_HYPR_DIR=<dir>` reads and writes `hypridle.conf` in another folder and never restarts
hypridle.

## Keys

| Key          | Action                  |
| ------------ | ----------------------- |
| `Enter`      | Apply                   |
| `Esc`        | Undo changes            |
| `R` or `F5`  | Read the settings again |

## License

MIT
